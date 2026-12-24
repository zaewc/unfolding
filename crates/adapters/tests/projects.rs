use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::projects::*;

async fn fixture(pool: &PgPool) -> NewProject {
    let owner_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status, verified_at)
         VALUES ($1,$2,40,'active',now()) RETURNING id",
    ).bind(owner_id).bind(installation_id).fetch_one(pool).await.unwrap();
    NewProject {
        owner_id,
        integration_id,
        repository_id: 50,
        selected_branch: "main".into(),
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn atomic_membership_and_owner_isolation(pool: PgPool) {
    let record = fixture(&pool).await;
    sqlx::raw_sql(
        "CREATE FUNCTION reject_member() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'injected member failure'; END $$;
         CREATE TRIGGER reject_member BEFORE INSERT ON project_members
         FOR EACH ROW EXECUTE FUNCTION reject_member()",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(create_project(&pool, &record).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query("DROP TRIGGER reject_member ON project_members")
        .execute(&pool)
        .await
        .unwrap();
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let project = read_project(&pool, record.owner_id, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(project.repository_id, 50);
    assert_eq!(project.selected_branch, "main");
    assert_eq!(project.generation, 1);
    assert_eq!(project.connection_state, ConnectionState::Active);
    let mut other = fixture(&pool).await;
    assert!(
        read_project(&pool, other.owner_id, id)
            .await
            .unwrap()
            .is_none()
    );
    other.integration_id = record.integration_id;
    assert!(create_project(&pool, &other).await.unwrap().is_none());
    sqlx::query("DELETE FROM project_members WHERE project_id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        read_project(&pool, record.owner_id, id)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn concurrent_duplicates_reserve_owner_repo_branch(pool: PgPool) {
    let mut record = fixture(&pool).await;
    let (a, b) = tokio::join!(
        create_project(&pool, &record),
        create_project(&pool, &record)
    );
    let error = match (a, b) {
        (Ok(Some(_)), Err(error)) | (Err(error), Ok(Some(_))) => error,
        other => panic!("expected one winner: {other:?}"),
    };
    assert!(error.as_database_error().unwrap().is_unique_violation());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM project_members")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    record.selected_branch = "release".into();
    assert!(create_project(&pool, &record).await.unwrap().is_some());
    assert!(
        create_project(&pool, &fixture(&pool).await)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn lifecycle_fences_stale_changes_and_blocks_reads(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let mut change = ConnectionTransition {
        project_id: id,
        owner_id: fixture(&pool).await.owner_id,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(!transition_connection(&pool, &change).await.unwrap());
    change.owner_id = record.owner_id;
    for state in [
        ConnectionState::Suspended,
        ConnectionState::Active,
        ConnectionState::Disconnected,
        ConnectionState::Deleting,
        ConnectionState::Deleted,
    ] {
        change.target = state;
        assert!(transition_connection(&pool, &change).await.unwrap());
        change.target = ConnectionState::Deleting;
        assert!(!transition_connection(&pool, &change).await.unwrap());
        change.generation += 1;
        assert_eq!(
            read_project(&pool, record.owner_id, id)
                .await
                .unwrap()
                .is_some(),
            state == ConnectionState::Active
        );
    }
    change.target = ConnectionState::Active;
    assert!(!transition_connection(&pool, &change).await.unwrap());
    // A finished deletion releases the key (#378); a live Project still holds it.
    let renewed = create_project(&pool, &record).await.unwrap().unwrap();
    assert_ne!(renewed, id);
    assert!(
        create_project(&pool, &record)
            .await
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
    sqlx::query("UPDATE github_integrations SET status = 'disconnected' WHERE id = $1")
        .bind(record.integration_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(create_project(&pool, &record).await.unwrap().is_none());
}

#[sqlx::test(migrations = false)]
async fn migration_refuses_legacy_orphans_and_enforces_job_fk(pool: PgPool) {
    let migrations = &unfolding_adapters::db::MIGRATOR;
    for migration in migrations.iter().filter(|m| m.version < 20261201170000) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO jobs (kind, project_id) VALUES ('synthetic',gen_random_uuid())")
        .execute(&pool)
        .await
        .unwrap();
    let migration = include_str!("../migrations/20261201170000_create_projects.sql");
    let error = sqlx::raw_sql(migration).execute(&pool).await.unwrap_err();
    let code = error.as_database_error().unwrap().code();
    assert_eq!(code.as_deref(), Some("P0001"));
    sqlx::query("DELETE FROM jobs")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO jobs (kind) VALUES ('synthetic')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(migration).execute(&pool).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE project_id IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let error =
        sqlx::query("INSERT INTO jobs (kind, project_id) VALUES ('synthetic',gen_random_uuid())")
            .execute(&pool)
            .await
            .unwrap_err();
    assert!(
        error
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    // create_project now reads github_installation_denials from a later migration.
    for migration in migrations.iter().filter(|m| m.version > 20261201170000) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
    }
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    sqlx::query("INSERT INTO jobs (kind, project_id) VALUES ('synthetic',$1)")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn installation_and_repository_denials_hide_projects(pool: PgPool) {
    let mut record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    for (repository_id, hidden) in [(51_i64, false), (50, true), (0, true)] {
        sqlx::query("DELETE FROM github_installation_denials")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO github_installation_denials VALUES (10,'development',20,$1)")
            .bind(repository_id)
            .execute(&pool)
            .await
            .unwrap();
        let read = read_project(&pool, record.owner_id, id).await.unwrap();
        assert_eq!(read.is_none(), hidden, "denial {repository_id}");
        record.selected_branch = format!("branch-{repository_id}");
        let created = create_project(&pool, &record).await.unwrap();
        assert_eq!(created.is_none(), hidden, "denial {repository_id}");
    }
    let mut change = ConnectionTransition {
        project_id: id,
        owner_id: record.owner_id,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(transition_connection(&pool, &change).await.unwrap());
    change.generation = 2;
    change.target = ConnectionState::Active;
    assert!(!transition_connection(&pool, &change).await.unwrap());
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(&pool)
        .await
        .unwrap();
    assert!(transition_connection(&pool, &change).await.unwrap());
}

async fn job(pool: &PgPool, project: Uuid, state: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO jobs (kind, project_id, state, lease_until)
         VALUES ('x', $1, $2, CASE WHEN $2 = 'running' THEN now() + interval '1 hour' END)
         RETURNING id",
    )
    .bind(project)
    .bind(state)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn state_of(pool: &PgPool, id: Uuid) -> (String, i64) {
    sqlx::query_as("SELECT connection_state, generation FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn job_of(pool: &PgPool, id: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT state, cancel_requested FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A second project of the same user on another repository, plus a project of another
/// installation, to show what a denial must not touch.
async fn siblings(pool: &PgPool, record: &NewProject) -> (Uuid, Uuid) {
    let other_repo = NewProject {
        repository_id: 51,
        selected_branch: "main".into(),
        ..*record
    };
    let same_installation = create_project(pool, &other_repo).await.unwrap().unwrap();
    let installation: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',21,31,'User','all',true,true,'active',now()) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status, verified_at)
         VALUES ($1,$2,40,'active',now()) RETURNING id",
    )
    .bind(record.owner_id)
    .bind(installation)
    .fetch_one(pool)
    .await
    .unwrap();
    let unrelated = create_project(
        pool,
        &NewProject {
            integration_id: integration,
            repository_id: 60,
            selected_branch: "main".into(),
            ..*record
        },
    )
    .await
    .unwrap()
    .unwrap();
    (same_installation, unrelated)
}

async fn fence(pool: &PgPool, installation: i64, repositories: &[i64]) {
    let mut tx = pool.begin().await.unwrap();
    fence_denials(&mut tx, (10, "development"), installation, repositories)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn installation_denial_suspends_projects_and_cancels_their_jobs_only(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let (sibling, unrelated) = siblings(&pool, &record).await;
    let (queued, running, finished) = (
        job(&pool, id, "queued").await,
        job(&pool, id, "running").await,
        job(&pool, id, "succeeded").await,
    );
    let other_job = job(&pool, unrelated, "queued").await;
    let deleting = {
        let extra = NewProject {
            repository_id: 52,
            selected_branch: "main".into(),
            ..record
        };
        let deleting = create_project(&pool, &extra).await.unwrap().unwrap();
        let change = ConnectionTransition {
            project_id: deleting,
            owner_id: record.owner_id,
            generation: 1,
            target: ConnectionState::Deleting,
        };
        assert!(transition_connection(&pool, &change).await.unwrap());
        deleting
    };

    fence(&pool, 20, &[0]).await;
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
    assert_eq!(state_of(&pool, sibling).await, ("suspended".into(), 2));
    assert_eq!(state_of(&pool, unrelated).await, ("active".into(), 1));
    assert_eq!(state_of(&pool, deleting).await, ("deleting".into(), 2));
    assert_eq!(job_of(&pool, queued).await, ("cancelled".into(), true));
    assert_eq!(job_of(&pool, running).await, ("running".into(), true));
    assert_eq!(job_of(&pool, finished).await, ("succeeded".into(), false));
    assert_eq!(job_of(&pool, other_job).await, ("queued".into(), false));

    // Repeating the installation denial changes nothing; a later repository denial only
    // tightens suspended to disconnected, and repeating that changes nothing either.
    fence(&pool, 20, &[0]).await;
    fence(&pool, 20, &[50]).await;
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 3));
    fence(&pool, 20, &[50]).await;
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 3));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn repository_denial_disconnects_only_that_repository(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let (sibling, unrelated) = siblings(&pool, &record).await;
    let queued = job(&pool, id, "queued").await;
    fence(&pool, 20, &[50]).await;
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 2));
    assert_eq!(state_of(&pool, sibling).await, ("active".into(), 1));
    assert_eq!(state_of(&pool, unrelated).await, ("active".into(), 1));
    assert_eq!(job_of(&pool, queued).await, ("cancelled".into(), true));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn restriction_rolls_back_with_the_transaction(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let queued = job(&pool, id, "queued").await;
    let mut tx = pool.begin().await.unwrap();
    fence_denials(&mut tx, (10, "development"), 20, &[0])
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(state_of(&pool, id).await, ("active".into(), 1));
    assert_eq!(job_of(&pool, queued).await, ("queued".into(), false));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn clearing_denials_never_resurrects_and_reactivation_needs_verified_access(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    fence(&pool, 20, &[50]).await;
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 2));
    assert!(
        read_project(&pool, record.owner_id, id)
            .await
            .unwrap()
            .is_none()
    );

    let suspended = {
        let other = NewProject {
            repository_id: 51,
            selected_branch: "main".into(),
            ..record
        };
        let id = create_project(&pool, &other).await.unwrap().unwrap();
        fence(&pool, 20, &[0]).await;
        id
    };
    let change = ConnectionTransition {
        project_id: suspended,
        owner_id: record.owner_id,
        generation: 2,
        target: ConnectionState::Active,
    };
    for broken in [
        "UPDATE github_installations SET status = 'pending', verified_at = NULL",
        "UPDATE github_installations SET status = 'pending', verified_at = NULL,
             contents_read = false",
        "UPDATE github_integrations SET status = 'pending', verified_at = NULL",
    ] {
        sqlx::raw_sql(broken).execute(&pool).await.unwrap();
        assert!(
            !transition_connection(&pool, &change).await.unwrap(),
            "{broken}"
        );
        sqlx::raw_sql(
            "UPDATE github_installations SET status = 'active', verified_at = now(),
                 contents_read = true, metadata_read = true;
             UPDATE github_integrations SET status = 'active', verified_at = now()",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    assert!(transition_connection(&pool, &change).await.unwrap());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn guard_accepts_only_the_current_generation_owner_and_stored_access(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let stranger: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(
        guard_project(&mut tx, record.owner_id, id, 1)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        guard_project(&mut tx, record.owner_id, id, 2)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        guard_project(&mut tx, stranger, id, 1)
            .await
            .unwrap()
            .is_none()
    );
    tx.rollback().await.unwrap();

    // A held guard keeps a concurrent denial waiting until the protected work commits.
    let mut work = pool.begin().await.unwrap();
    assert!(
        guard_project(&mut work, record.owner_id, id, 1)
            .await
            .unwrap()
            .is_some()
    );
    let denial_pool = pool.clone();
    let denial = tokio::spawn(async move { fence(&denial_pool, 20, &[0]).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!denial.is_finished());
    work.commit().await.unwrap();
    denial.await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(
        guard_project(&mut tx, record.owner_id, id, 1)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        guard_project(&mut tx, record.owner_id, id, 2)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_signed_webhook_denial_restricts_the_project_in_the_same_commit(pool: PgPool) {
    use serde_json::json;
    use unfolding_adapters::installation_events::InstallationEvent;
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let queued = job(&pool, id, "queued").await;
    let body = json!({"action": "suspend", "installation": {"id": 20, "app_id": 10,
        "account": {"id": 30, "type": "Organization"}, "repository_selection": "selected",
        "permissions": {"contents": "read", "metadata": "read"}}});
    let event = InstallationEvent::parse("installation", &body, (10, "development")).unwrap();
    assert!(
        event
            .record(&pool, "delivery-1", "installation")
            .await
            .unwrap()
    );
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
    assert_eq!(job_of(&pool, queued).await, ("cancelled".into(), true));
    // A replayed delivery is not fresh and does not restrict again.
    assert!(
        !event
            .record(&pool, "delivery-1", "installation")
            .await
            .unwrap()
    );
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_racing_reactivation_cannot_undo_a_denial(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let suspend = ConnectionTransition {
        project_id: id,
        owner_id: record.owner_id,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(transition_connection(&pool, &suspend).await.unwrap());

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10,'development',20,50)")
        .execute(&mut *tx)
        .await
        .unwrap();
    fence_denials(&mut tx, (10, "development"), 20, &[50])
        .await
        .unwrap();
    let racing = pool.clone();
    let reactivate = tokio::spawn(async move {
        let change = ConnectionTransition {
            generation: 2,
            target: ConnectionState::Active,
            ..suspend
        };
        transition_connection(&racing, &change).await.unwrap()
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!reactivate.is_finished());
    tx.commit().await.unwrap();
    assert!(!reactivate.await.unwrap());
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 3));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_racing_reactivation_cannot_outlive_an_installation_denial(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let suspend = ConnectionTransition {
        project_id: id,
        owner_id: record.owner_id,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(transition_connection(&pool, &suspend).await.unwrap());

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10,'development',20,0)")
        .execute(&mut *tx)
        .await
        .unwrap();
    fence_denials(&mut tx, (10, "development"), 20, &[0])
        .await
        .unwrap();
    let racing = pool.clone();
    let reactivate = tokio::spawn(async move {
        let change = ConnectionTransition {
            generation: 2,
            target: ConnectionState::Active,
            ..suspend
        };
        transition_connection(&racing, &change).await.unwrap()
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!reactivate.is_finished());
    tx.commit().await.unwrap();
    assert!(!reactivate.await.unwrap());
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
}

async fn ensured(pool: &PgPool, record: &NewProject) -> Option<(&'static str, Uuid, i64)> {
    ensure_project(pool, record)
        .await
        .unwrap()
        .map(|e| match e {
            Ensured::Created(p) => ("created", p.id, p.generation),
            Ensured::Existing(p) => ("existing", p.id, p.generation),
            Ensured::Reactivated(p) => ("reactivated", p.id, p.generation),
        })
}

async fn deny(pool: &PgPool, repository: i64) {
    sqlx::query("INSERT INTO github_installation_denials VALUES (10,'development',20,$1)")
        .bind(repository)
        .execute(pool)
        .await
        .unwrap();
}

async fn lift_denials(pool: &PgPool) {
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn ensuring_a_suspended_project_reactivates_it_once_the_installation_is_usable(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    deny(&pool, 0).await;
    fence(&pool, 20, &[0]).await;
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
    assert_eq!(ensured(&pool, &record).await, None);
    lift_denials(&pool).await;
    sqlx::query("UPDATE github_installations SET status = 'pending', verified_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(ensured(&pool, &record).await, None);
    sqlx::query("UPDATE github_installations SET status = 'active', verified_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(ensured(&pool, &record).await, Some(("reactivated", id, 3)));
    assert_eq!(ensured(&pool, &record).await, Some(("existing", id, 3)));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn ensuring_a_disconnected_project_reactivates_it_once_the_repository_is_back(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    deny(&pool, 50).await;
    fence(&pool, 20, &[50]).await;
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 2));
    assert_eq!(ensured(&pool, &record).await, None);
    lift_denials(&pool).await;
    // Another owner's request for the same repository never touches it.
    let mut stranger = fixture(&pool).await;
    stranger.repository_id = record.repository_id;
    assert_eq!(ensured(&pool, &stranger).await.unwrap().0, "created");
    assert_eq!(state_of(&pool, id).await, ("disconnected".into(), 2));
    assert_eq!(ensured(&pool, &record).await, Some(("reactivated", id, 3)));
    assert!(
        read_project(&pool, record.owner_id, id)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_deleting_project_is_never_revived_and_a_deleted_one_frees_the_key(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    let mut change = ConnectionTransition {
        project_id: id,
        owner_id: record.owner_id,
        generation: 1,
        target: ConnectionState::Deleting,
    };
    assert!(transition_connection(&pool, &change).await.unwrap());
    assert_eq!(ensured(&pool, &record).await, None);
    assert_eq!(state_of(&pool, id).await, ("deleting".into(), 2));
    change.generation = 2;
    change.target = ConnectionState::Deleted;
    assert!(transition_connection(&pool, &change).await.unwrap());
    let (kind, renewed, generation) = ensured(&pool, &record).await.unwrap();
    assert_eq!((kind, generation), ("created", 1));
    assert_ne!(renewed, id);
    assert_eq!(state_of(&pool, id).await, ("deleted".into(), 3));
}

/// A denial that commits while a reactivation waits for the installation lock wins.
async fn racing_denial(pool: &PgPool, start: ConnectionState, denied: i64, end: (&str, i64)) {
    let record = fixture(pool).await;
    let id = create_project(pool, &record).await.unwrap().unwrap();
    let change = ConnectionTransition {
        project_id: id,
        owner_id: record.owner_id,
        generation: 1,
        target: start,
    };
    assert!(transition_connection(pool, &change).await.unwrap());

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10,'development',20,$1)")
        .bind(denied)
        .execute(&mut *tx)
        .await
        .unwrap();
    fence_denials(&mut tx, (10, "development"), 20, &[denied])
        .await
        .unwrap();
    let racing = pool.clone();
    let reactivate = tokio::spawn(async move { ensured(&racing, &record).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!reactivate.is_finished());
    tx.commit().await.unwrap();
    assert_eq!(reactivate.await.unwrap(), None);
    assert_eq!(state_of(pool, id).await, (end.0.into(), end.1));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_repository_removal_during_reactivation_of_a_suspended_project_wins(pool: PgPool) {
    racing_denial(&pool, ConnectionState::Suspended, 50, ("disconnected", 3)).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_installation_suspension_during_reactivation_of_a_disconnected_project_wins(
    pool: PgPool,
) {
    racing_denial(&pool, ConnectionState::Disconnected, 0, ("disconnected", 2)).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_denial_cancels_a_job_added_while_it_waited_for_the_project(pool: PgPool) {
    let record = fixture(&pool).await;
    let id = create_project(&pool, &record).await.unwrap().unwrap();
    // A start in flight: it holds the project and has not added its job yet (#608).
    let mut holder = pool.begin().await.unwrap();
    guard_project(&mut holder, record.owner_id, id, 1)
        .await
        .unwrap()
        .unwrap();
    let racing = tokio::spawn({
        let pool = pool.clone();
        async move { fence(&pool, 20, &[0]).await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!racing.is_finished());
    let added: Uuid =
        sqlx::query_scalar("INSERT INTO jobs (kind, project_id) VALUES ('x', $1) RETURNING id")
            .bind(id)
            .fetch_one(&mut *holder)
            .await
            .unwrap();
    holder.commit().await.unwrap();
    racing.await.unwrap();
    assert_eq!(state_of(&pool, id).await, ("suspended".into(), 2));
    assert_eq!(job_of(&pool, added).await, ("cancelled".into(), true));
}
