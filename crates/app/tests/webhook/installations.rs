use super::*;

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn installation_observations_are_scoped_replay_safe_and_never_clear_denials(pool: PgPool) {
    use unfolding_adapters::github_integrations::{verified_installation, verify_installation};
    let app = app(&pool);
    let ids: Vec<sqlx::types::Uuid> = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id,environment,installation_id,account_id,
         account_type,repository_selection,contents_read,metadata_read)
         SELECT a,e,20,30,'Organization','selected',true,true
         FROM (VALUES (10,'development'),(10,'production'),(11,'development')) s(a,e) RETURNING id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for id in &ids {
        assert!(verify_installation(&pool, *id).await.unwrap());
    }
    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    let integration = sqlx::query_scalar("INSERT INTO github_integrations
        (user_id,installation_id,github_user_id,status,verified_at) VALUES ($1,$2,40,'active',now()) RETURNING id")
        .bind(user).bind(ids[0]).fetch_one(&pool).await.unwrap();
    for action in [
        "created",
        "new_permissions_accepted",
        "added",
        "removed",
        "suspend",
        "unsuspend",
        "deleted",
    ] {
        let request = Hook::installation(action, action).request();
        assert_eq!(send(&app, request).await.status(), StatusCode::ACCEPTED);
        if action == "removed" {
            assert_eq!(
                verified_installation(&pool, user, integration)
                    .await
                    .unwrap(),
                None
            );
        }
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM github_installation_denials").await,
        2
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM github_installation_denials WHERE app_id <> 10 OR environment <> 'development' OR installation_id <> 20").await, 0);
    sqlx::query("UPDATE github_installations SET status='pending',verified_at=NULL")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!verify_installation(&pool, ids[0]).await.unwrap());
    for id in &ids[1..] {
        assert!(verify_installation(&pool, *id).await.unwrap());
    }
    sqlx::query("DELETE FROM jobs")
        .execute(&pool)
        .await
        .unwrap();
    let request = Hook::installation("deleted", "deleted").request();
    assert_eq!(send(&app, request).await.status(), StatusCode::OK);
    assert_eq!(queued(&pool).await, 1);
    let request = Hook::installation("late-add", "added").request();
    assert_eq!(send(&app, request).await.status(), StatusCode::ACCEPTED);
    assert!(!verify_installation(&pool, ids[0]).await.unwrap());
    let normalized: String = sqlx::query_scalar(
        "SELECT observation::text FROM github_installation_events WHERE delivery_id='removed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(normalized.contains("78"));
    assert!(!normalized.contains("private name") && !normalized.contains("raw secret"));
    assert_eq!(rows(&pool).await, 8);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn installation_validation_and_enqueue_failure_leave_no_partial_state(pool: PgPool) {
    let app = app(&pool);
    for (path, value) in [
        ("/action", json!("unknown")),
        ("/installation/app_id", json!(11)),
        ("/installation/id", json!(-1)),
        ("/installation/account/type", json!("Bot")),
        ("/repositories_removed/0/id", json!("78")),
        ("/installation/permissions/contents", json!("admin")),
        (
            "/repositories_removed",
            json!(vec![json!({"id": 78}); 1001]),
        ),
    ] {
        let mut hook = Hook::installation("invalid", "removed");
        let mut body: serde_json::Value = serde_json::from_slice(&hook.body).unwrap();
        *body.pointer_mut(path).unwrap() = value;
        hook.body = serde_json::to_vec(&body).unwrap();
        assert_eq!(
            send(&app, hook.request()).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    let mut forged = Hook::installation("forged", "deleted");
    forged.secret = b"wrong";
    assert_eq!(
        send(&app, forged.request()).await.status(),
        StatusCode::UNAUTHORIZED
    );
    sqlx::query(
        "ALTER TABLE jobs ADD CONSTRAINT reject_hook CHECK (kind <> 'development_event.process')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let request = Hook::installation("retry", "deleted").request();
    assert_eq!(
        send(&app, request).await.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(rows(&pool).await, 0);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM github_installation_events").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM github_installation_denials").await,
        0
    );
    sqlx::query("ALTER TABLE jobs DROP CONSTRAINT reject_hook")
        .execute(&pool)
        .await
        .unwrap();
    let request = Hook::installation("retry", "deleted").request();
    assert_eq!(send(&app, request).await.status(), StatusCode::ACCEPTED);
    assert_eq!(queued(&pool).await, 1);
    let installation = sqlx::query_scalar("INSERT INTO github_installations
        (app_id,environment,installation_id,account_id,account_type,repository_selection,contents_read,metadata_read)
        VALUES (10,'development',20,30,'Organization','selected',true,true) RETURNING id")
        .fetch_one(&pool).await.unwrap();
    assert!(
        !unfolding_adapters::github_integrations::verify_installation(&pool, installation)
            .await
            .unwrap()
    );
}
