//! Analysis Review 읽기(#301): 현재 게시 snapshot의 후보와 프로젝트의 override.
//! 호출자가 고정한 generation으로 `guard_project`를 거친다(차단되면 `None`). override 쓰기는
//! 후속 PR이다. 이름·메모 원문은 어디에도 기록하지 않는다.

use sqlx::types::{Json, Uuid};
use sqlx::{PgPool, Postgres, Transaction};
use unfolding_domain::analysis::review::{
    Candidate, CandidateKind, Decision, EvidenceLevel, Override,
};

use crate::learning_paths::guarded;

/// 읽기 결과. 게시가 아직 없으면 `snapshot`은 `None`이고 후보는 비어 있다. override는
/// 후보와 상관없이 항상 돌려준다(사라진 대상도 지우지 않는다).
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewData {
    pub snapshot: Option<(Uuid, String)>,
    pub candidates: Vec<Candidate>,
    pub overrides: Vec<Override>,
}

pub(crate) fn kind_text(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Feature => "feature",
        CandidateKind::Technology => "technology",
    }
}

pub(crate) fn evidence_text(level: EvidenceLevel) -> &'static str {
    match level {
        EvidenceLevel::Direct => "direct",
        EvidenceLevel::Partial => "partial",
        EvidenceLevel::Insufficient => "insufficient",
    }
}

type CandidateRow = (String, String, String, String, i32);

async fn candidates(
    tx: &mut Transaction<'static, Postgres>,
    project_id: Uuid,
) -> Result<Option<(Uuid, String, Vec<Candidate>)>, sqlx::Error> {
    let head: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT s.id, s.target_sha FROM analysis_publications a
         JOIN analysis_snapshots s ON s.id = a.snapshot_id WHERE a.project_id = $1",
    )
    .bind(project_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((snapshot_id, sha)) = head else {
        return Ok(None);
    };
    // Byte order of the id, independent of the database collation.
    let rows: Vec<CandidateRow> = sqlx::query_as(
        "SELECT candidate_id, kind, name, evidence, \"references\" FROM analysis_candidates
         WHERE snapshot_id = $1 ORDER BY candidate_id COLLATE \"C\"",
    )
    .bind(snapshot_id)
    .fetch_all(&mut **tx)
    .await?;
    let bad = || sqlx::Error::Protocol("invalid analysis_candidates row".into());
    let list = rows
        .into_iter()
        .map(|(id, kind, name, evidence, references)| {
            let kind = serde_json::from_value(kind.into()).map_err(|_| bad())?;
            let evidence = serde_json::from_value(evidence.into()).map_err(|_| bad())?;
            let references = u32::try_from(references).map_err(|_| bad())?;
            Ok(Candidate {
                id,
                kind,
                name,
                evidence,
                references,
            })
        })
        .collect::<Result<_, sqlx::Error>>()?;
    Ok(Some((snapshot_id, sha, list)))
}

async fn overrides(
    tx: &mut Transaction<'static, Postgres>,
    project_id: Uuid,
) -> Result<Vec<Override>, sqlx::Error> {
    let rows: Vec<(String, String, Json<Decision>)> = sqlx::query_as(
        "SELECT target, seen_name, decision FROM review_overrides
         WHERE project_id = $1 ORDER BY id",
    )
    .bind(project_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(target, seen_name, Json(decision))| Override {
            target,
            seen_name,
            decision,
        })
        .collect())
}

/// 현재 게시 snapshot의 후보와 프로젝트의 override(기록 순서). 가드에 막히면 `None`이다.
pub async fn read(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
) -> Result<Option<ReviewData>, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(None);
    };
    let head = candidates(&mut tx, project_id).await?;
    let overrides = overrides(&mut tx, project_id).await?;
    tx.commit().await?;
    let (snapshot, candidates) = match head {
        Some((id, sha, list)) => (Some((id, sha)), list),
        None => (None, Vec::new()),
    };
    Ok(Some(ReviewData {
        snapshot,
        candidates,
        overrides,
    }))
}
