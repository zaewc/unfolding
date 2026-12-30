//! Overview read (#54, contracts/project-overview.md): the current published snapshot's
//! candidates and learning paths, read in one guarded transaction so both come from the
//! same publication, plus the stored display name (#651). No override, progress or lesson text is read here.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::analysis::review::Candidate;
use unfolding_domain::learning::path::{FeaturePath, TechnologyPath};

use crate::analysis_review::candidates;
use crate::learning_paths::{guarded, paths_in};

/// What the overview is projected from. `snapshot` is `None` before the first
/// publication; the lists are empty then.
#[derive(Debug, Clone, PartialEq)]
pub struct OverviewData {
    /// GitHub `owner/name`; `None` until one was stored.
    pub display_name: Option<String>,
    pub snapshot: Option<(Uuid, String)>,
    pub candidates: Vec<Candidate>,
    pub features: Vec<FeaturePath>,
    pub technologies: Vec<TechnologyPath>,
}

/// Reads under `guard_project` with the generation the caller pinned; `None` when the
/// Project was blocked, changed or is not the owner's.
pub async fn read(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
) -> Result<Option<OverviewData>, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(None);
    };
    let display_name =
        sqlx::query_scalar("SELECT display_name FROM project_display_names WHERE project_id = $1")
            .bind(project_id)
            .fetch_optional(&mut *tx)
            .await?;
    let head = candidates(&mut tx, project_id).await?;
    let data = match head {
        Some((id, sha, candidates)) => {
            let (features, technologies) = paths_in(&mut tx, id).await?;
            OverviewData {
                display_name,
                snapshot: Some((id, sha)),
                candidates,
                features,
                technologies,
            }
        }
        None => OverviewData {
            display_name,
            snapshot: None,
            candidates: Vec::new(),
            features: Vec::new(),
            technologies: Vec::new(),
        },
    };
    tx.commit().await?;
    Ok(Some(data))
}
