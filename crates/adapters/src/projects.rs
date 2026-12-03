//! Owner-scoped persistence; current GitHub access must be checked by the caller.
use sqlx::{PgPool, types::Uuid};

/// No denial for installation `i` as a whole (repository_id 0) or for `$repo`.
macro_rules! not_denied {
    ($repo:literal) => {
        concat!(
            " AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
             WHERE d.app_id = i.app_id AND d.environment = i.environment
               AND d.installation_id = i.installation_id AND d.repository_id IN (0, ",
            $repo,
            "))"
        )
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum ConnectionState {
    Active,
    Suspended,
    Disconnected,
    Deleting,
    Deleted,
}

pub struct NewProject {
    pub owner_id: Uuid,
    pub integration_id: Uuid,
    pub repository_id: i64,
    pub selected_branch: String,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Project {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub integration_id: Uuid,
    pub repository_id: i64,
    pub selected_branch: String,
    pub connection_state: ConnectionState,
    pub generation: i64,
}

/// Requires independently verified current repository access. None means the
/// owner's stored Integration/installation is unavailable or denied for the
/// installation or repository; duplicates are errors.
pub async fn create_project(
    pool: &PgPool,
    record: &NewProject,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let available: Option<Uuid> = sqlx::query_scalar(concat!(
        "SELECT g.id FROM github_integrations g
         JOIN github_installations i ON i.id = g.installation_id
         WHERE g.id = $1 AND g.user_id = $2 AND g.status = 'active'
           AND g.verified_at IS NOT NULL AND i.status = 'active'
           AND i.verified_at IS NOT NULL AND i.contents_read AND i.metadata_read",
        not_denied!("$3"),
        " FOR SHARE OF g, i"
    ))
    .bind(record.integration_id)
    .bind(record.owner_id)
    .bind(record.repository_id)
    .fetch_optional(&mut *tx)
    .await?;
    if available.is_none() {
        return Ok(None);
    }
    let id = sqlx::query_scalar(
        "INSERT INTO projects (owner_id, integration_id, repository_id, selected_branch)
         VALUES ($1,$2,$3,$4) RETURNING id",
    )
    .bind(record.owner_id)
    .bind(record.integration_id)
    .bind(record.repository_id)
    .bind(&record.selected_branch)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO project_members (project_id, user_id) VALUES ($1,$2)")
        .bind(id)
        .bind(record.owner_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(id))
}

/// Active metadata only. ID alone, blocked connections, installation or repository
/// denials and absent membership fail closed.
pub async fn read_project(
    pool: &PgPool,
    owner_id: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT p.* FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         JOIN github_integrations g ON g.id = p.integration_id AND g.user_id = p.owner_id
         JOIN github_installations i ON i.id = g.installation_id
         WHERE p.id = $1 AND m.user_id = $2 AND m.role = 'owner'
           AND p.connection_state = 'active' AND g.status = 'active'
           AND g.verified_at IS NOT NULL AND i.status = 'active'
           AND i.verified_at IS NOT NULL AND i.contents_read AND i.metadata_read",
        not_denied!("p.repository_id")
    ))
    .bind(id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
}

pub struct ConnectionTransition {
    pub project_id: Uuid,
    pub owner_id: Uuid,
    pub generation: i64,
    pub target: ConnectionState,
}

/// Internal lifecycle primitive for #287; reactivation requires fresh access verification
/// and is refused while the installation or repository has a denial.
pub async fn transition_connection(
    pool: &PgPool,
    change: &ConnectionTransition,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(concat!(
        "UPDATE projects p SET connection_state = $1, generation = generation + 1,
             updated_at = now()
         WHERE p.id = $2 AND p.owner_id = $3 AND p.generation = $4
           AND EXISTS (SELECT 1 FROM project_members m
                       WHERE m.project_id = p.id AND m.user_id = $3 AND m.role = 'owner')
           AND ((p.connection_state = 'active' AND $1 IN ('suspended','disconnected','deleting'))
             OR (p.connection_state = 'suspended' AND $1 IN ('active','disconnected','deleting'))
             OR (p.connection_state = 'disconnected' AND $1 = 'deleting')
             OR (p.connection_state = 'deleting' AND $1 = 'deleted'))
           AND ($1 <> 'active' OR EXISTS (SELECT 1 FROM github_integrations g
             JOIN github_installations i ON i.id = g.installation_id
             WHERE g.id = p.integration_id",
        not_denied!("p.repository_id"),
        "))"
    ))
    .bind(change.target)
    .bind(change.project_id)
    .bind(change.owner_id)
    .bind(change.generation)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}
