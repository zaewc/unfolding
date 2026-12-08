use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Uuid};
use std::time::{Duration, SystemTime};
use unfolding_adapters::{
    github_integrations::*, github_oauth::http_client, github_user_access::*,
};
use unfolding_domain::github_integration::*;

async fn provider(
    State(mode): State<&'static str>,
    uri: axum::http::Uri,
    Query(query): Query<std::collections::HashMap<String, usize>>,
) -> (StatusCode, Json<Value>) {
    if mode == "rate" {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"token":"secret"})),
        );
    }
    if mode == "expired" {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    if mode == "revoked" {
        return (StatusCode::FORBIDDEN, Json(json!({})));
    }
    if mode == "failure" {
        return (StatusCode::BAD_GATEWAY, Json(json!({})));
    }
    let page = query.get("page").copied().unwrap_or(1);
    let value = match uri.path() {
        "/user" => json!({"id": if mode == "identity" { 41 } else { 40 }}),
        "/user/installations" => {
            let entries = if mode == "limit" || page == 1 {
                vec![json!({"id": 9, "app_id":10, "suspended_at":null}); 100]
            } else {
                vec![json!({"id": if mode == "forged" { 21 } else { 20 },
                "app_id": if mode == "app" { 11 } else { 10 }, "account":{"id":30},
                "suspended_at": if mode == "suspended" { Some("now") } else { None }})]
            };
            let mut reply = json!({"installations":entries});
            if mode == "unstated" {
                reply["installations"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("suspended_at");
            }
            reply
        }
        "/user/installations/20/repositories" => {
            if mode == "malformed" {
                json!({"repositories":[{"id":"secret"}]})
            } else if mode == "repo_limit" || page == 1 {
                json!({"repositories":vec![json!({"id":100});100]})
            } else {
                json!({"repositories":[{"id":101}]})
            }
        }
        "/installation/repositories" => json!({"repositories":[{"id":999}]}),
        _ => return (StatusCode::NOT_FOUND, Json(json!({}))),
    };
    (StatusCode::OK, Json(value))
}

async fn fixture(pool: &PgPool) -> (Uuid, Uuid) {
    let user = unfolding_adapters::identities::user_for_github(pool, 40, "synthetic")
        .await
        .unwrap();
    let installation = record_installation(
        pool,
        &Installation {
            app_id: 10,
            environment: Environment::Development,
            installation_id: 20,
            account_id: 30,
            account_type: AccountType::Organization,
            repository_selection: RepositorySelection::Selected,
            contents_read: true,
            metadata_read: true,
        },
    )
    .await
    .unwrap();
    verify_installation(pool, installation).await.unwrap();
    let integration = record_integration(
        pool,
        &UserIntegration {
            user_id: user,
            installation_id: installation,
            github_user_id: 40,
        },
    )
    .await
    .unwrap();
    (user, integration)
}

async fn verifier(mode: &'static str) -> (Verifier, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(get(provider)).with_state(mode);
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Verifier::new(http_client().unwrap(), base), task)
}

async fn session(pool: &PgPool, user: Uuid) -> Uuid {
    unfolding_adapters::sessions::issue(pool, user, Default::default())
        .await
        .unwrap()
        .session_id
}

fn authorization() -> Authorization {
    Authorization::new("secret".into(), SystemTime::now() + Duration::from_secs(60))
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn paginated_organization_access_activates_only_the_verified_user(pool: PgPool) {
    let link = fixture(&pool).await;
    let (client, server) = verifier("good").await;
    let before = SystemTime::now();
    let access = client
        .verify(&pool, session(&pool, link.0).await, link, authorization())
        .await
        .unwrap();
    assert_eq!(access.repository_ids, vec![100, 101]);
    assert!(access.verified_at >= before);
    assert!(
        verified_installation(&pool, link.0, link.1)
            .await
            .unwrap()
            .is_some()
    );
    server.abort();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn denied_and_incomplete_checks_never_activate_integration(pool: PgPool) {
    let link = fixture(&pool).await;
    for (mode, expected) in [
        ("identity", Error::Forbidden),
        ("forged", Error::Forbidden),
        ("app", Error::Forbidden),
        ("suspended", Error::Forbidden),
        ("unstated", Error::ProviderUnavailable),
        ("expired", Error::Unauthorized),
        ("revoked", Error::Forbidden),
        ("rate", Error::ProviderUnavailable),
        ("failure", Error::ProviderUnavailable),
        ("limit", Error::ProviderUnavailable),
        ("repo_limit", Error::ProviderUnavailable),
        ("malformed", Error::ProviderUnavailable),
    ] {
        let (client, server) = verifier(mode).await;
        let result = client
            .verify(&pool, session(&pool, link.0).await, link, authorization())
            .await;
        assert!(!format!("{result:?}").contains("secret"));
        assert_eq!(result.unwrap_err(), expected, "{mode}");
        assert!(
            verified_installation(&pool, link.0, link.1)
                .await
                .unwrap()
                .is_none(),
            "{mode}"
        );
        server.abort();
    }
    let (client, server) = verifier("good").await;
    assert_eq!(
        client
            .verify(
                &pool,
                session(&pool, link.0).await,
                link,
                Authorization::new("secret".into(), SystemTime::UNIX_EPOCH)
            )
            .await
            .unwrap_err(),
        Error::Unauthorized
    );
    assert_eq!(
        client
            .verify(
                &pool,
                session(&pool, link.0).await,
                (Uuid::from_u128(1), link.1),
                authorization(),
            )
            .await
            .unwrap_err(),
        Error::Forbidden
    );
    server.abort();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn active_refresh_ignores_repository_denials_but_not_installation_denials(pool: PgPool) {
    let link = fixture(&pool).await;
    let (client, server) = verifier("good").await;
    client
        .verify(&pool, session(&pool, link.0).await, link, authorization())
        .await
        .unwrap();
    let deny = "INSERT INTO github_installation_denials VALUES (10, 'development', 20, $1)";
    sqlx::query(deny)
        .bind(101_i64)
        .execute(&pool)
        .await
        .unwrap();
    let access = client
        .verify(&pool, session(&pool, link.0).await, link, authorization())
        .await
        .unwrap();
    assert_eq!(access.repository_ids, vec![100, 101]); // the listing drops 101
    sqlx::query(deny).bind(0_i64).execute(&pool).await.unwrap();
    let refused = client
        .verify(&pool, session(&pool, link.0).await, link, authorization())
        .await;
    assert_eq!(refused.unwrap_err(), Error::Forbidden);
    server.abort();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn denied_installation_is_rejected_before_provider_calls(pool: PgPool) {
    let link = fixture(&pool).await;
    sqlx::query("INSERT INTO github_installation_denials VALUES (10, 'development', 20, 0)")
        .execute(&pool)
        .await
        .unwrap();
    // "failure" would surface ProviderUnavailable if any provider call were made.
    let (client, server) = verifier("failure").await;
    assert_eq!(
        client
            .verify(&pool, session(&pool, link.0).await, link, authorization())
            .await
            .unwrap_err(),
        Error::Forbidden
    );
    let status: String = sqlx::query_scalar("SELECT status FROM github_integrations WHERE id = $1")
        .bind(link.1)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "pending");
    server.abort();
}
