//! Owner-scoped persistence; current GitHub access must be checked by the caller.
use sqlx::{PgPool, Postgres, Transaction, types::Uuid};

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

pub enum Ensured {
    Created(Project),
    /// Same owner, repository, branch and integration, still active.
    Existing(Project),
    /// Same owner, repository, branch and integration, brought back from `suspended` or
    /// `disconnected` through `transition_connection` (#378). The generation moved on,
    /// so nothing derived under an earlier generation counts; it needs re-analysis.
    Reactivated(Project),
}

/// Idempotent `create_project` for the HTTP route (#286). Requires independently verified
/// current repository access. None means the Integration/installation/repository is not
/// available, or the owner already has a Project for this repository and branch that
/// belongs to another Integration, is `deleting`, or could not be reactivated
/// (indistinguishable to the caller). A `deleted` tombstone no longer holds the key.
/// Concurrent identical calls serialize on the unique key: one creates, the others wait
/// for its commit and return the same Project, never a unique violation.
pub async fn ensure_project(
    pool: &PgPool,
    record: &NewProject,
) -> Result<Option<Ensured>, sqlx::Error> {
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
    let created: Option<Project> = sqlx::query_as(
        "INSERT INTO projects (owner_id, integration_id, repository_id, selected_branch)
         VALUES ($1,$2,$3,$4)
         ON CONFLICT (owner_id, repository_id, selected_branch)
             WHERE connection_state <> 'deleted' DO NOTHING RETURNING *",
    )
    .bind(record.owner_id)
    .bind(record.integration_id)
    .bind(record.repository_id)
    .bind(&record.selected_branch)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(project) = created {
        sqlx::query("INSERT INTO project_members (project_id, user_id) VALUES ($1,$2)")
            .bind(project.id)
            .bind(record.owner_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(Some(Ensured::Created(project)));
    }
    // The conflicting row is committed (DO NOTHING waited for any concurrent insert).
    let existing = live_project(&mut tx, record).await?;
    tx.commit().await?;
    let Some(existing) = existing else {
        return Ok(None);
    };
    match existing.connection_state {
        ConnectionState::Active => return Ok(Some(Ensured::Existing(existing))),
        ConnectionState::Suspended | ConnectionState::Disconnected => {}
        ConnectionState::Deleting | ConnectionState::Deleted => return Ok(None),
    }
    // Reactivation (#378) goes through the same rules, installation lock and stored
    // access checks as every other transition, in its own transaction, so a denial that
    // commits meanwhile wins. A concurrent identical request may win the generation race;
    // the re-read then returns its result as `Existing`.
    let reactivated = transition_connection(
        pool,
        &ConnectionTransition {
            project_id: existing.id,
            owner_id: record.owner_id,
            generation: existing.generation,
            target: ConnectionState::Active,
        },
    )
    .await?;
    let mut tx = pool.begin().await?;
    let current = live_project(&mut tx, record).await?;
    tx.commit().await?;
    Ok(current
        .filter(|p| p.id == existing.id && p.connection_state == ConnectionState::Active)
        .map(|p| {
            if reactivated {
                Ensured::Reactivated(p)
            } else {
                Ensured::Existing(p)
            }
        }))
}

/// The owner's non-deleted Project for this repository, branch and Integration.
async fn live_project(
    tx: &mut Transaction<'_, Postgres>,
    record: &NewProject,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.* FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         WHERE p.owner_id = $1 AND p.repository_id = $2 AND p.selected_branch = $3
           AND p.integration_id = $4 AND p.connection_state <> 'deleted' AND m.role = 'owner'",
    )
    .bind(record.owner_id)
    .bind(record.repository_id)
    .bind(&record.selected_branch)
    .bind(record.integration_id)
    .fetch_optional(&mut **tx)
    .await
}

/// Why an owner's read of one Project is or is not allowed (#287).
pub enum Access {
    Granted(Project),
    /// The owner's Project exists but is suspended, disconnected or no longer passes the
    /// stored installation/integration/denial checks. Metadata-only status, no content.
    Revoked,
    /// Cleanup is running (`deleting`); retry later.
    DeletionPending,
    /// Unknown, another user's, or already `deleted` (indistinguishable).
    NotFound,
}

/// Owner-only read through `guard_project` in one transaction. The generation read here
/// is the one the guard then pins under a share lock, so a denial committed in between
/// makes the guard refuse (`Revoked`) rather than return stale metadata. Stored state
/// only: current user access is not rechecked (#287 follow-up).
pub async fn access_project(
    pool: &PgPool,
    owner_id: Uuid,
    id: Uuid,
) -> Result<Access, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let found: Option<Project> = sqlx::query_as(
        "SELECT p.* FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         WHERE p.id = $1 AND p.owner_id = $2 AND m.role = 'owner'",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_optional(&mut *tx)
    .await?;
    let access = match found {
        None => Access::NotFound,
        Some(p) => match p.connection_state {
            ConnectionState::Deleted => Access::NotFound,
            ConnectionState::Deleting => Access::DeletionPending,
            ConnectionState::Suspended | ConnectionState::Disconnected => Access::Revoked,
            ConnectionState::Active => {
                match guard_project(&mut tx, owner_id, id, p.generation).await? {
                    Some(project) => Access::Granted(project),
                    None => Access::Revoked,
                }
            }
        },
    };
    tx.commit().await?;
    Ok(access)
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

/// GitHub ids an analysis job needs to fetch a Project's source (#607).
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct SourceRepository {
    pub installation_id: i64,
    pub repository_id: i64,
}

/// Same stored conditions as `read_project`, plus the repository in the user's last access
/// snapshot (any age). None means the source must not be requested. For jobs, which already
/// passed the owner and generation guard; never expose the result to a client.
pub async fn source_repository(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<SourceRepository>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT i.installation_id, p.repository_id FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         JOIN github_integrations g ON g.id = p.integration_id AND g.user_id = p.owner_id
         JOIN github_installations i ON i.id = g.installation_id
         WHERE p.id = $1 AND m.role = 'owner'
           AND p.connection_state = 'active' AND g.status = 'active'
           AND g.verified_at IS NOT NULL AND i.status = 'active'
           AND i.verified_at IS NOT NULL AND i.contents_read AND i.metadata_read
           AND p.repository_id = ANY(g.accessible_repository_ids)",
        not_denied!("p.repository_id")
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// How one listed Project may be opened (#59). Stored state only: the live recheck of
/// current GitHub access stays with the single read (`access_project` plus `Lister`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    /// Stored checks pass and the owner's access snapshot is fresh and holds the repository.
    Available,
    /// Suspended, disconnected, denied, unusable Integration or a stale access snapshot.
    Blocked,
    /// Cleanup is running (`deleting`).
    DeletionPending,
}

#[derive(sqlx::FromRow)]
struct ListedRow {
    #[sqlx(flatten)]
    project: Project,
    available: bool,
}

/// The owner's Projects except `deleted`, newest first, at most `limit` rows. A Project is
/// `Available` only under the same stored conditions as `read_project`, with a user access
/// snapshot at most `max_age_secs` old that holds the repository.
pub async fn list_projects(
    pool: &PgPool,
    owner_id: Uuid,
    max_age_secs: f64,
    limit: i64,
) -> Result<Vec<(Project, Listed)>, sqlx::Error> {
    let rows: Vec<ListedRow> = sqlx::query_as(concat!(
        "SELECT p.*, COALESCE(p.connection_state = 'active' AND g.status = 'active'
           AND g.verified_at IS NOT NULL AND i.status = 'active'
           AND i.verified_at IS NOT NULL AND i.contents_read AND i.metadata_read
           AND g.verified_at >= now() - make_interval(secs => $2)
           AND p.repository_id = ANY(g.accessible_repository_ids)",
        not_denied!("p.repository_id"),
        ", false) AS available
         FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         LEFT JOIN github_integrations g ON g.id = p.integration_id AND g.user_id = p.owner_id
         LEFT JOIN github_installations i ON i.id = g.installation_id
         WHERE p.owner_id = $1 AND m.role = 'owner' AND p.connection_state <> 'deleted'
         ORDER BY p.created_at DESC, p.id
         LIMIT $3"
    ))
    .bind(owner_id)
    .bind(max_age_secs)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let listed = match (row.project.connection_state, row.available) {
                (ConnectionState::Deleting, _) => Listed::DeletionPending,
                (_, true) => Listed::Available,
                (_, false) => Listed::Blocked,
            };
            (row.project, listed)
        })
        .collect())
}

pub struct ConnectionTransition {
    pub project_id: Uuid,
    pub owner_id: Uuid,
    pub generation: i64,
    pub target: ConnectionState,
}

/// Internal lifecycle primitive for #287; reactivation (from `suspended` or, since #378,
/// `disconnected`) requires fresh access verification by the caller and is refused while
/// the installation or repository has a denial or the stored access is not usable.
pub async fn transition_connection(
    pool: &PgPool,
    change: &ConnectionTransition,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if change.target == ConnectionState::Active {
        // Same lock as `fence_denials`, taken before the statement that reads denials.
        let scope: Option<(i64, String, i64)> = sqlx::query_as(
            "SELECT i.app_id, i.environment, i.installation_id FROM projects p
             JOIN github_integrations g ON g.id = p.integration_id
             JOIN github_installations i ON i.id = g.installation_id
             WHERE p.id = $1 AND p.owner_id = $2",
        )
        .bind(change.project_id)
        .bind(change.owner_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((app_id, environment, installation_id)) = scope {
            lock_installation(&mut tx, (app_id, &environment), installation_id).await?;
        }
    }
    let done = sqlx::query(concat!(
        "UPDATE projects p SET connection_state = $1, generation = generation + 1,
             updated_at = now()
         WHERE p.id = $2 AND p.owner_id = $3 AND p.generation = $4
           AND EXISTS (SELECT 1 FROM project_members m
                       WHERE m.project_id = p.id AND m.user_id = $3 AND m.role = 'owner')
           AND ((p.connection_state = 'active' AND $1 IN ('suspended','disconnected','deleting'))
             OR (p.connection_state = 'suspended' AND $1 IN ('active','disconnected','deleting'))
             OR (p.connection_state = 'disconnected' AND $1 IN ('active','deleting'))
             OR (p.connection_state = 'deleting' AND $1 = 'deleted'))
           AND ($1 <> 'active' OR EXISTS (SELECT 1 FROM github_integrations g
             JOIN github_installations i ON i.id = g.installation_id
             WHERE g.id = p.integration_id AND g.user_id = p.owner_id
               AND g.status = 'active' AND g.verified_at IS NOT NULL
               AND i.status = 'active' AND i.verified_at IS NOT NULL
               AND i.contents_read AND i.metadata_read",
        not_denied!("p.repository_id"),
        "))"
    ))
    .bind(change.target)
    .bind(change.project_id)
    .bind(change.owner_id)
    .bind(change.generation)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(done.rows_affected() == 1)
}

/// What a deletion request did (#559).
#[derive(Debug, PartialEq, Eq)]
pub enum DeletionRequest {
    /// The Project moved to `deleting` (generation + 1) and its jobs were stopped.
    Started,
    /// It was already `deleting`; nothing changed.
    AlreadyDeleting,
    /// Not the owner's, missing, or already `deleted`: indistinguishable on purpose.
    NotFound,
}

/// The owner asks to delete a Project. One transaction locks the row, moves any live state
/// (`active`, `suspended`, `disconnected`) to `deleting`, bumps the generation so stale
/// guarded work is refused, and cancels queued jobs and asks running ones to stop, like a
/// restriction does. Access is blocked at once because every read refuses `deleting`;
/// removing the owned data and moving on to `deleted` is the worker's sweep (#67). No GitHub
/// check: an owner who lost repository access must still be able to delete. The provider
/// deletion request for code already sent is recorded in the same transaction (#587).
pub async fn request_deletion(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
) -> Result<DeletionRequest, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let state: Option<String> = sqlx::query_scalar(
        "SELECT p.connection_state FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id AND m.role = 'owner'
         WHERE p.id = $1 AND p.owner_id = $2
         FOR UPDATE OF p",
    )
    .bind(project_id)
    .bind(owner_id)
    .fetch_optional(&mut *tx)
    .await?;
    match state.as_deref() {
        None | Some("deleted") => return Ok(DeletionRequest::NotFound),
        Some("deleting") => return Ok(DeletionRequest::AlreadyDeleting),
        Some(_) => {}
    }
    sqlx::query(
        "UPDATE projects SET connection_state = 'deleting', generation = generation + 1,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(project_id)
    .execute(&mut *tx)
    .await?;
    cancel_jobs(&mut tx, &[project_id]).await?;
    crate::ai_provider_deletion::record(
        &mut tx,
        owner_id,
        Some(project_id),
        crate::ai_provider_deletion::Trigger::ProjectDeleted,
    )
    .await?;
    tx.commit().await?;
    Ok(DeletionRequest::Started)
}

/// Applies stored denials to existing projects inside the caller's transaction, so the
/// denial rows, the project restriction and the job cancellation commit or roll back
/// together. Repository 0 suspends every active project of the installation; a positive
/// ID disconnects that repository's active or suspended projects. Each restriction
/// increments the generation. Terminal (`deleting`, `deleted`) and already
/// `disconnected` projects are untouched, repeated or out-of-order calls change nothing
/// further, and nothing here reactivates a project. Queued jobs of a restricted project
/// are cancelled; running ones are asked to stop. `guard_project` is not wired into a
/// worker write path yet, so a running job can still publish until that follow-up lands.
pub async fn fence_denials(
    tx: &mut Transaction<'_, Postgres>,
    scope: (i64, &str),
    installation_id: i64,
    repository_ids: &[i64],
) -> Result<(), sqlx::Error> {
    lock_installation(tx, scope, installation_id).await?;
    if repository_ids.contains(&0) {
        restrict(tx, scope, installation_id, "suspended", &[]).await?;
    }
    let repositories: Vec<i64> = repository_ids
        .iter()
        .copied()
        .filter(|id| *id > 0)
        .collect();
    if !repositories.is_empty() {
        restrict(tx, scope, installation_id, "disconnected", &repositories).await?;
    }
    Ok(())
}

/// Serializes denial application with reactivation for one installation. Under READ
/// COMMITTED a row lock alone would let a reactivation that started earlier miss a denial
/// committed meanwhile; holding this lock until commit makes the later statement see it.
async fn lock_installation(
    tx: &mut Transaction<'_, Postgres>,
    scope: (i64, &str),
    installation_id: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "github_installation_fence:{}:{}:{installation_id}",
            scope.0, scope.1
        ))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn restrict(
    tx: &mut Transaction<'_, Postgres>,
    scope: (i64, &str),
    installation_id: i64,
    target: &str,
    repositories: &[i64],
) -> Result<(), sqlx::Error> {
    let restricted: Vec<Uuid> = sqlx::query_scalar(
        // Rows are locked in id order first, so concurrent fences cannot deadlock.
        "WITH locked AS (
           SELECT p.id FROM projects p
           JOIN github_integrations g ON g.id = p.integration_id
           JOIN github_installations i ON i.id = g.installation_id
           WHERE i.app_id = $1 AND i.environment = $2 AND i.installation_id = $3
             AND (($4 = 'suspended' AND p.connection_state = 'active')
               OR ($4 = 'disconnected' AND p.connection_state IN ('active', 'suspended')
                   AND p.repository_id = ANY($5)))
           ORDER BY p.id FOR UPDATE OF p)
         UPDATE projects p SET connection_state = $4, generation = p.generation + 1,
             updated_at = now()
         FROM locked WHERE p.id = locked.id
         RETURNING p.id",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .bind(target)
    .bind(repositories)
    .fetch_all(&mut **tx)
    .await?;
    cancel_jobs(tx, &restricted).await
}

/// Cancels the queued jobs of these Projects and asks running ones to stop. Must be its own
/// statement after the one that locked the Projects: that one may have waited for a
/// transaction that added a job, and under READ COMMITTED only a later statement sees it.
pub(crate) async fn cancel_jobs(
    tx: &mut Transaction<'_, Postgres>,
    projects: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE jobs SET
           state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
           finished_at = CASE WHEN state = 'queued' THEN now() ELSE finished_at END,
           cancel_requested = true, updated_at = now()
         WHERE project_id = ANY($1) AND state IN ('queued', 'running')",
    )
    .bind(projects)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Stored-state guard for future source and publication callers. Holds a share lock on
/// the project for the caller's transaction, so a denial cannot be applied between the
/// check and the work it protects. The owner, membership, `generation`, active state and
/// stored installation/integration access must all hold; a stale generation, another
/// user or a stored denial returns `None`. Stored metadata is not current GitHub
/// authorization.
pub async fn guard_project(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    id: Uuid,
    generation: i64,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT p.* FROM projects p
         JOIN project_members m ON m.project_id = p.id AND m.user_id = p.owner_id
         JOIN github_integrations g ON g.id = p.integration_id AND g.user_id = p.owner_id
         JOIN github_installations i ON i.id = g.installation_id
         WHERE p.id = $1 AND m.user_id = $2 AND m.role = 'owner' AND p.generation = $3
           AND p.connection_state = 'active' AND g.status = 'active'
           AND g.verified_at IS NOT NULL AND i.status = 'active'
           AND i.verified_at IS NOT NULL AND i.contents_read AND i.metadata_read",
        not_denied!("p.repository_id"),
        " FOR SHARE OF p"
    ))
    .bind(id)
    .bind(owner_id)
    .bind(generation)
    .fetch_optional(&mut **tx)
    .await
}
