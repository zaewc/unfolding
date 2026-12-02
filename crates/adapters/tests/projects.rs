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
