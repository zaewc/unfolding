//! Production `Locator` (#607) with the real database. GitHub is a local synthetic
//! fixture and the token port is fake; no live calls.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::github_integrations::*;
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_adapters::repository_location::RepositoryLocator;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::analysis_initial::Locator;
use unfolding_domain::github_integration::*;
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

const TOKEN: &str = "ghs_synthetic_secret";
const REPO: i64 = 2;

fn sha() -> String {
    "a".repeat(40)
}

/// (installation id, repository ids) of one token request.
type Asked = (u64, Vec<u64>);

/// Records what each token was limited to; `Err` answers without a token.
#[derive(Clone)]
struct Tokens {
    asked: Arc<Mutex<Vec<Asked>>>,
    fails: Option<TokenError>,
}

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, id: u64, repos: &[u64]) -> Result<IssuedToken, TokenError> {
        self.asked.lock().unwrap().push((id, repos.to_vec()));
        match self.fails {
            Some(e) => Err(e),
            None => Ok(IssuedToken {
                token: InstallationToken::new(TOKEN),
                expires_at: SystemTime::now() + Duration::from_secs(600),
            }),
        }
    }
}

type Reply = (StatusCode, &'static str, Value);

async fn github(
    State((status, remaining, body)): State<Reply>,
    headers: HeaderMap,
) -> (
    StatusCode,
    [(&'static str, &'static str); 1],
    axum::Json<Value>,
) {
    assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
    (
        status,
        [("x-ratelimit-remaining", remaining)],
        axum::Json(body),
    )
}

fn repos(id: i64, name: &str) -> Value {
    json!({"total_count": 1, "repositories": [
        {"id": id, "name": name, "owner": {"login": "synthetic-owner"}}]})
}

async fn locator(
    pool: &PgPool,
    reply: Reply,
    fails: Option<TokenError>,
) -> (RepositoryLocator<Tokens>, Tokens) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new()
        .route("/installation/repositories", axum::routing::get(github))
        .with_state(reply);
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    let tokens = Tokens {
        asked: Arc::default(),
        fails,
    };
    let locator = RepositoryLocator {
        pool: pool.clone(),
        tokens: tokens.clone(),
        http: unfolding_adapters::github_oauth::http_client().unwrap(),
        api_base,
    };
    (locator, tokens)
}

fn ok() -> Reply {
    (StatusCode::OK, "9", repos(REPO, "synthetic-repo"))
}

/// An active Project on repository 2 of installation 20.
async fn project(pool: &PgPool) -> Uuid {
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
    assert!(verify_installation(pool, installation).await.unwrap());
    let user_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let link = UserIntegration {
        user_id,
        installation_id: installation,
        github_user_id: 40,
    };
    let integration_id = record_integration(pool, &link).await.unwrap();
    let session = sessions::issue(pool, user_id, Policy::default())
        .await
        .unwrap()
        .session_id;
    let live = SystemTime::now() + Duration::from_secs(60);
    assert!(
        verify_integration(pool, session, user_id, integration_id, live, &[1, REPO])
            .await
            .unwrap()
    );
    create_project(
        pool,
        &NewProject {
            owner_id: user_id,
            integration_id,
            repository_id: REPO,
            selected_branch: "main".into(),
        },
    )
    .await
    .unwrap()
    .unwrap()
}

/// (code, retryable) of a failure; no name or token reaches its debug output.
async fn failure(locator: &RepositoryLocator<Tokens>, project: Uuid) -> (&'static str, bool) {
    let error = Locator::locate(locator, project, &sha())
        .await
        .expect_err("must fail");
    let text = format!("{error:?}");
    assert!(!text.contains(TOKEN) && !text.contains("synthetic"));
    (error.code, error.retryable)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_active_project_gets_its_current_name_and_a_token_for_that_repository_only(
    pool: PgPool,
) {
    let project = project(&pool).await;
    // A long queue wait: the access snapshot is older than every request window.
    sqlx::query("UPDATE github_integrations SET verified_at = now() - interval '2 hours'")
        .execute(&pool)
        .await
        .unwrap();
    let (locator, tokens) = locator(&pool, ok(), None).await;
    let (commit, token) = Locator::locate(&locator, project, &sha()).await.unwrap();
    assert_eq!(
        (commit.owner(), commit.repo(), commit.sha()),
        ("synthetic-owner", "synthetic-repo", sha().as_str())
    );
    assert_eq!(token.expose(), TOKEN);
    assert_eq!(*tokens.asked.lock().unwrap(), [(20, vec![REPO as u64])]);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn blocked_projects_never_reach_the_provider(pool: PgPool) {
    let project = project(&pool).await;
    let (locator, tokens) = locator(&pool, ok(), None).await;
    let denied = ("source_access_denied", false);
    assert_eq!(failure(&locator, Uuid::new_v4()).await, denied);
    for (block, restore) in [
        (
            "UPDATE projects SET connection_state = 'suspended'",
            "UPDATE projects SET connection_state = 'active'",
        ),
        (
            "UPDATE projects SET connection_state = 'disconnected'",
            "UPDATE projects SET connection_state = 'active'",
        ),
        (
            "UPDATE projects SET connection_state = 'deleting'",
            "UPDATE projects SET connection_state = 'active'",
        ),
        (
            "UPDATE projects SET connection_state = 'deleted'",
            "UPDATE projects SET connection_state = 'active'",
        ),
        (
            "UPDATE github_installations SET status = 'suspended'",
            "UPDATE github_installations SET status = 'active'",
        ),
        (
            "UPDATE github_installations SET status = 'pending', contents_read = false",
            "UPDATE github_installations SET status = 'active', contents_read = true",
        ),
        (
            "UPDATE github_integrations SET status = 'disconnected'",
            "UPDATE github_integrations SET status = 'active'",
        ),
        (
            "UPDATE github_integrations SET accessible_repository_ids = '{1}'",
            "UPDATE github_integrations SET accessible_repository_ids = '{1,2}'",
        ),
        (
            "INSERT INTO github_installation_denials (app_id, environment, installation_id, repository_id)
             VALUES (10, 'development', 20, 2)",
            "DELETE FROM github_installation_denials",
        ),
        (
            "INSERT INTO github_installation_denials (app_id, environment, installation_id, repository_id)
             VALUES (10, 'development', 20, 0)",
            "DELETE FROM github_installation_denials",
        ),
    ] {
        sqlx::query(block).execute(&pool).await.unwrap();
        assert_eq!(failure(&locator, project).await, denied, "{block}");
        sqlx::query(restore).execute(&pool).await.unwrap();
    }
    assert!(tokens.asked.lock().unwrap().is_empty());
    // Every restore worked, so each denial above came from its own block.
    Locator::locate(&locator, project, &sha()).await.unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn lost_access_is_final_and_provider_trouble_is_retried(pool: PgPool) {
    let project = project(&pool).await;
    let denied = ("source_access_denied", false);
    let limited = ("source_rate_limited", true);
    let unavailable = ("source_provider_unavailable", true);
    let empty = json!({"total_count": 0, "repositories": []});
    for (reply, expected) in [
        ((StatusCode::OK, "9", empty.clone()), denied),
        // Another repository's name is never used.
        ((StatusCode::OK, "9", repos(3, "synthetic-other")), denied),
        ((StatusCode::NOT_FOUND, "9", json!({})), denied),
        ((StatusCode::FORBIDDEN, "9", json!({})), denied),
        ((StatusCode::FORBIDDEN, "0", json!({})), limited),
        ((StatusCode::TOO_MANY_REQUESTS, "9", json!({})), limited),
        ((StatusCode::BAD_GATEWAY, "9", json!({})), unavailable),
        ((StatusCode::OK, "9", json!({})), unavailable),
        // A name that is unsafe in a URL path.
        (
            (StatusCode::OK, "9", repos(REPO, "../synthetic")),
            unavailable,
        ),
    ] {
        let label = format!("{reply:?}");
        let (locator, _) = locator(&pool, reply, None).await;
        assert_eq!(failure(&locator, project).await, expected, "{label}");
    }
    // `retry-after` alone marks a 403 as a rate limit.
    let (mut limited_by_header, _) = locator(&pool, ok(), None).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    limited_by_header.api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new()
        .fallback(|| async { (StatusCode::FORBIDDEN, [("retry-after", "60")], "") });
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    assert_eq!(failure(&limited_by_header, project).await, limited);
    for (error, expected) in [
        (TokenError::Forbidden, denied),
        (TokenError::InstallationNotFound, denied),
        (TokenError::InvalidRequest, denied),
        (TokenError::RateLimited, limited),
        (TokenError::Unavailable, unavailable),
        (TokenError::AppUnauthorized, unavailable),
    ] {
        let (locator, _) = locator(&pool, ok(), Some(error)).await;
        assert_eq!(failure(&locator, project).await, expected, "{error}");
    }
}

/// The listing may hold more than the one repository the token is limited to.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_repository_is_found_beyond_the_first_page(pool: PgPool) {
    async fn pages(uri: axum::http::Uri) -> axum::Json<Value> {
        if uri.query().unwrap().ends_with("&page=2") {
            return axum::Json(repos(REPO, "synthetic-repo"));
        }
        let full: Vec<Value> = (100..200)
            .map(|id| json!({"id": id, "name": "synthetic-other", "owner": {"login": "o"}}))
            .collect();
        axum::Json(json!({"total_count": 101, "repositories": full}))
    }
    let project = project(&pool).await;
    let (mut locator, _) = locator(&pool, ok(), None).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    locator.api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture =
        axum::Router::new().route("/installation/repositories", axum::routing::get(pages));
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    let (commit, _) = Locator::locate(&locator, project, &sha()).await.unwrap();
    assert_eq!(commit.repo(), "synthetic-repo");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_database_failure_is_retried_without_calling_the_provider(pool: PgPool) {
    let project = project(&pool).await;
    let (locator, tokens) = locator(&pool, ok(), None).await;
    pool.close().await;
    assert_eq!(
        failure(&locator, project).await,
        ("source_lookup_unavailable", true)
    );
    assert!(tokens.asked.lock().unwrap().is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_block_during_the_provider_calls_withholds_the_token(pool: PgPool) {
    async fn blocking(State(pool): State<PgPool>) -> axum::Json<Value> {
        sqlx::query("UPDATE projects SET connection_state = 'suspended'")
            .execute(&pool)
            .await
            .unwrap();
        axum::Json(repos(REPO, "synthetic-repo"))
    }
    let project = project(&pool).await;
    let (mut locator, tokens) = locator(&pool, ok(), None).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    locator.api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new()
        .route("/installation/repositories", axum::routing::get(blocking))
        .with_state(pool.clone());
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    assert_eq!(
        failure(&locator, project).await,
        ("source_access_denied", false)
    );
    assert_eq!(tokens.asked.lock().unwrap().len(), 1);
}
