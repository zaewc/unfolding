use std::time::{Duration, SystemTime};

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde_json::{Value, json};
use sqlx::PgPool;
use unfolding_adapters::github_integrations::verify_installation;
use unfolding_adapters::github_oauth::http_client;
use unfolding_adapters::installation_events::InstallationEvent;
use unfolding_adapters::installation_reconcile::{Failure, JOB_KIND, Reconciler};
use unfolding_adapters::jobs::{self, Claimed};
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

/// Synthetic token port: `Ok` mints a fake token, `Err` is the live verdict.
struct Tokens(Result<(), TokenError>);

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, id: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        assert_eq!(id, 20, "only the event's installation is checked");
        self.0.map(|()| IssuedToken {
            token: InstallationToken::new("synthetic"),
            expires_at: SystemTime::now() + Duration::from_secs(600),
        })
    }
}

async fn repositories(
    State((mode, pool)): State<(&'static str, PgPool)>,
) -> (StatusCode, [(&'static str, &'static str); 1], Json<Value>) {
    if mode == "race" {
        // A suspend webhook commits while the live check is in flight.
        intake(&pool, "racing-suspend", "suspend").await;
    }
    let limited = [(
        "x-ratelimit-remaining",
        if mode == "rate" { "0" } else { "1" },
    )];
    match mode {
        "rate" | "gone" => (StatusCode::FORBIDDEN, limited, Json(json!({}))),
        "revoked" => (StatusCode::UNAUTHORIZED, limited, Json(json!({}))),
        _ => (
            StatusCode::OK,
            limited,
            Json(json!({"repositories": [{"id": 77}, {"id": 78}]})),
        ),
    }
}

async fn reconciler(
    pool: &PgPool,
    tokens: Result<(), TokenError>,
    mode: &'static str,
) -> Reconciler<Tokens> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .fallback(get(repositories))
        .with_state((mode, pool.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Reconciler {
        pool: pool.clone(),
        tokens: Tokens(tokens),
        http: http_client().unwrap(),
        api_base,
        scope: (10, "development"),
    }
}

/// Signed-intake fixture: the same normalized path the webhook receiver uses.
async fn intake(pool: &PgPool, delivery: &str, action: &str) {
    let event = if matches!(action, "added" | "removed") {
        "installation_repositories"
    } else {
        "installation"
    };
    let body = json!({"action": action, "installation": {"id": 20, "app_id": 10,
        "account": {"id": 30, "type": "Organization"}, "repository_selection": "selected",
        "permissions": {"contents": "read", "metadata": "read"}},
        "repositories_added": [{"id": 77}], "repositories_removed": [{"id": 78}]});
    let parsed = InstallationEvent::parse(event, &body, (10, "development")).unwrap();
    parsed.record(pool, delivery, event).await.unwrap();
}

async fn claim(pool: &PgPool) -> Claimed {
    jobs::claim(pool, &[JOB_KIND.into()], Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap()
}

async fn denials(pool: &PgPool) -> Vec<(i64, String, i64, i64)> {
    sqlx::query_as(
        "SELECT app_id, environment, installation_id, repository_id
        FROM github_installation_denials ORDER BY 1, 2, 3, 4",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn mine(repository_id: i64) -> (i64, String, i64, i64) {
    (10, "development".into(), 20, repository_id)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn live_state_clears_only_the_event_scope_and_never_undoes_newer_denials(pool: PgPool) {
    // Callback before webhook: the installation exists before any event.
    let installation: sqlx::types::Uuid = sqlx::query_scalar("INSERT INTO github_installations
        (app_id,environment,installation_id,account_id,account_type,repository_selection,contents_read,metadata_read)
        VALUES (10,'development',20,30,'Organization','selected',true,true) RETURNING id")
        .fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10,'production',20,0),(11,'development',20,78),(10,'development',21,0)")
        .execute(&pool).await.unwrap();
    intake(&pool, "removed", "removed").await;
    intake(&pool, "suspend", "suspend").await;
    let other_scopes = denials(&pool)
        .await
        .into_iter()
        .filter(|d| d.0 != 10 || d.1 != "development" || d.2 != 20)
        .collect::<Vec<_>>();
    assert_eq!(other_scopes.len(), 3);

    // A delivery committed during the live check: its denial is not cleared.
    sqlx::query("DELETE FROM github_installation_denials WHERE repository_id = 0 AND app_id = 10 AND environment = 'development' AND installation_id = 20")
        .execute(&pool).await.unwrap();
    let racing = reconciler(&pool, Ok(()), "race").await;
    let job = claim(&pool).await;
    assert_eq!(racing.run(&job).await, Ok(()));
    assert!(denials(&pool).await.contains(&mine(0)));
    assert!(denials(&pool).await.contains(&mine(78)));
    assert!(jobs::complete(&pool, job.id, job.fence).await.unwrap());

    // Unsuspended and re-added live: only this installation's denials go.
    let active = reconciler(&pool, Ok(()), "active").await;
    let job = claim(&pool).await;
    assert_eq!(active.run(&job).await, Ok(()));
    assert_eq!(denials(&pool).await, other_scopes);
    assert!(verify_installation(&pool, installation).await.unwrap());

    // Late add after deletion: the live check denies, the denial stays.
    intake(&pool, "deleted", "deleted").await;
    intake(&pool, "late-add", "added").await;
    let gone = reconciler(&pool, Err(TokenError::InstallationNotFound), "active").await;
    for _ in 0..2 {
        let job = claim(&pool).await;
        assert_eq!(gone.run(&job).await, Ok(()));
        assert!(jobs::complete(&pool, job.id, job.fence).await.unwrap());
    }
    assert!(denials(&pool).await.contains(&mine(0)));

    // A missed suspend webhook: the live 403 alone records the denial.
    sqlx::query("DELETE FROM github_installation_denials WHERE app_id=10 AND environment='development' AND installation_id=20")
        .execute(&pool).await.unwrap();
    intake(&pool, "added-again", "added").await;
    let forbidden = reconciler(&pool, Ok(()), "gone").await;
    let job = claim(&pool).await;
    assert_eq!(forbidden.run(&job).await, Ok(()));
    assert!(denials(&pool).await.contains(&mine(0)));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn stale_fences_and_provider_failures_publish_nothing(pool: PgPool) {
    intake(&pool, "suspend", "suspend").await;
    let active = reconciler(&pool, Ok(()), "active").await;

    // Crash retry: the first holder lost its lease to a second claim.
    let stale = claim(&pool).await;
    sqlx::query("UPDATE jobs SET lease_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let current = claim(&pool).await;
    assert_eq!(active.run(&stale).await, Ok(()));
    assert_eq!(denials(&pool).await, vec![mine(0)]);
    assert!(!jobs::complete(&pool, stale.id, stale.fence).await.unwrap());

    for (tokens, mode, code) in [
        (Ok(()), "rate", "reconcile_provider_unavailable"),
        (Ok(()), "revoked", "reconcile_token_rejected"),
        (
            Err(TokenError::Unavailable),
            "active",
            "token_provider_unavailable",
        ),
    ] {
        let failing = reconciler(&pool, tokens, mode).await;
        assert_eq!(
            failing.run(&current).await,
            Err(Failure {
                code,
                retryable: true
            })
        );
        assert_eq!(denials(&pool).await, vec![mine(0)]);
    }
    let mut unknown = current.clone();
    unknown.payload = json!({"delivery_id": "push-or-forged"});
    assert_eq!(
        active.run(&unknown).await,
        Err(Failure {
            code: "installation_event_missing",
            retryable: false
        })
    );
    let mut other = reconciler(&pool, Ok(()), "active").await;
    other.scope = (10, "production");
    assert_eq!(
        other.run(&current).await,
        Err(Failure {
            code: "installation_scope_mismatch",
            retryable: false
        })
    );
    let logged: Option<String> = sqlx::query_scalar("SELECT payload::text FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logged.as_deref(), Some(r#"{"delivery_id": "suspend"}"#));
}
