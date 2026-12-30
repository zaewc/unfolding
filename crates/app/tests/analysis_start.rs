//! `POST /projects/{id}/analysis` (#608) with the real router and database. GitHub is a
//! local synthetic fixture and the token port is fake; no live calls.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, Uri, header};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Uuid};
use tower::ServiceExt;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::github_integrations::*;
use unfolding_adapters::github_repositories::Lister;
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::http::router_with;
use unfolding_app::projects::{ProjectState, routes, routes_with_analysis};
use unfolding_app::rate_limit::Limiter;
use unfolding_domain::consent::{Attestations, ConsentItem, ConsentStore};
use unfolding_domain::github_integration::*;
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

const TOKEN: &str = "ghs_synthetic_secret";
const ORIGIN: &str = "https://web.example";
const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Tokens;

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, _: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        Ok(IssuedToken {
            token: InstallationToken::new(TOKEN),
            expires_at: SystemTime::now() + Duration::from_secs(600),
        })
    }
}

/// What the branch request answers; the listing always holds repository 1.
#[derive(Clone)]
enum Head {
    Commit(&'static str),
    Status(StatusCode, &'static str),
    /// Moves every Project to this state before answering.
    Block(PgPool, &'static str),
}

type Shared = Arc<Mutex<Head>>;

async fn github(
    State(head): State<Shared>,
    uri: Uri,
) -> (
    StatusCode,
    [(&'static str, &'static str); 1],
    axum::Json<Value>,
) {
    let ok = |remaining, body| {
        (
            StatusCode::OK,
            [("x-ratelimit-remaining", remaining)],
            axum::Json(body),
        )
    };
    if !uri.path().contains("/branches/") {
        let repo = json!({"id": 1, "name": "synthetic", "private": true, "default_branch": "main"});
        return ok("9", json!({"total_count": 1, "repositories": [repo]}));
    }
    assert_eq!(uri.path(), "/repositories/1/branches/feature/x");
    let head = head.lock().unwrap().clone();
    let sha = match head {
        Head::Commit(sha) => sha,
        Head::Status(status, remaining) => {
            return (
                status,
                [("x-ratelimit-remaining", remaining)],
                axum::Json(json!({})),
            );
        }
        Head::Block(pool, state) => {
            sqlx::query("UPDATE projects SET connection_state = $1, generation = generation + 1")
                .bind(state)
                .execute(&pool)
                .await
                .unwrap();
            SHA_A
        }
    };
    ok("9", json!({"name": "feature/x", "commit": {"sha": sha}}))
}

struct Fixture {
    app: axum::Router,
    head: Shared,
    owner: Uuid,
    cookies: [String; 2],
    project: Uuid,
}

async fn state(pool: &PgPool, head: &Shared, limit: Arc<Limiter<Uuid>>) -> ProjectState<Tokens> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new()
        .fallback(github)
        .with_state(head.clone());
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    ProjectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: ORIGIN.into(),
        lister: Lister {
            pool: pool.clone(),
            tokens: Tokens,
            http: unfolding_adapters::github_oauth::http_client().unwrap(),
            api_base,
        },
        limit,
        gate: unfolding_app::consent::Gate {
            external_ai_enabled: true,
            external_image_enabled: false,
        },
    }
}

/// Two verified users; the first owns a Project on repository 1, branch `feature/x`.
async fn fixture(pool: &PgPool) -> Fixture {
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
    let mut users = Vec::new();
    for n in 0..2 {
        let user_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
        let link = UserIntegration {
            user_id,
            installation_id: installation,
            github_user_id: 40 + n,
        };
        let integration = record_integration(pool, &link).await.unwrap();
        let session = sessions::issue(pool, user_id, Policy::default())
            .await
            .unwrap();
        let live = SystemTime::now() + Duration::from_secs(60);
        assert!(
            verify_integration(pool, session.session_id, user_id, integration, live, &[1])
                .await
                .unwrap()
        );
        let cookie = sessions::issue(pool, user_id, Policy::default())
            .await
            .unwrap()
            .token;
        users.push((user_id, integration, format!("unfolding_session={cookie}")));
    }
    let (owner, integration_id, _) = users[0];
    let project = create_project(
        pool,
        &NewProject {
            owner_id: owner,
            integration_id,
            repository_id: 1,
            selected_branch: "feature/x".into(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    let head = Arc::new(Mutex::new(Head::Commit(SHA_A)));
    let state = state(pool, &head, Limiter::unlimited()).await;
    Fixture {
        app: router_with(routes_with_analysis(state)),
        head,
        owner,
        cookies: [users[0].2.clone(), users[1].2.clone()],
        project,
    }
}

async fn start(
    app: &axum::Router,
    cookie: Option<&str>,
    origin: Option<&str>,
    project: &str,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/projects/{project}/analysis"));
    for (name, value) in [(header::COOKIE, cookie), (header::ORIGIN, origin)] {
        if let Some(value) = value {
            request = request.header(name, value);
        }
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let retry = response
        .headers()
        .get(header::RETRY_AFTER)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains("synthetic") && !text.contains("feature/x"));
    (
        status,
        retry,
        serde_json::from_str(&text).unwrap_or(Value::Null),
    )
}

impl Fixture {
    async fn start(&self) -> (StatusCode, Option<String>, Value) {
        let id = self.project.to_string();
        start(&self.app, Some(&self.cookies[0]), Some(ORIGIN), &id).await
    }
}

/// (payload, project, owner) of every job, oldest first.
async fn queued(pool: &PgPool) -> Vec<(Value, Option<Uuid>, Option<Uuid>)> {
    sqlx::query_as(
        "SELECT payload, project_id, owner_id FROM jobs
         WHERE kind = 'analysis_initial' ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_owner_starts_one_analysis_of_the_current_branch_head(pool: PgPool) {
    let f = fixture(&pool).await;
    let (status, _, body) = f.start().await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        body,
        json!({"target_sha": SHA_A, "ai": false, "started": true})
    );
    let jobs = queued(&pool).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].0["sha"], SHA_A);
    assert_eq!(jobs[0].0["without_ai"], true);
    assert_eq!((jobs[0].1, jobs[0].2), (Some(f.project), Some(f.owner)));

    // Repeated and concurrent requests add nothing.
    let id = f.project.to_string();
    let calls: Vec<_> = (0..6)
        .map(|_| {
            let (app, cookie, id) = (f.app.clone(), f.cookies[0].clone(), id.clone());
            tokio::spawn(async move { start(&app, Some(&cookie), Some(ORIGIN), &id).await })
        })
        .collect();
    for call in calls {
        let (status, _, body) = call.await.unwrap();
        assert_eq!(
            (status, &body["started"]),
            (StatusCode::ACCEPTED, &json!(false))
        );
    }
    assert_eq!(queued(&pool).await.len(), 1);

    // The branch moved: the new commit is another analysis.
    *f.head.lock().unwrap() = Head::Commit(SHA_B);
    let (_, _, body) = f.start().await;
    assert_eq!(body["target_sha"], SHA_B);
    assert_eq!(body["started"], true);
    assert_eq!(queued(&pool).await.len(), 2);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn concurrent_first_requests_add_one_job(pool: PgPool) {
    let f = fixture(&pool).await;
    let id = f.project.to_string();
    let calls: Vec<_> = (0..6)
        .map(|_| {
            let (app, cookie, id) = (f.app.clone(), f.cookies[0].clone(), id.clone());
            tokio::spawn(async move { start(&app, Some(&cookie), Some(ORIGIN), &id).await })
        })
        .collect();
    let mut started = 0;
    for call in calls {
        let (status, _, body) = call.await.unwrap();
        assert_eq!(status, StatusCode::ACCEPTED);
        started += i32::from(body["started"] == true);
    }
    assert_eq!((started, queued(&pool).await.len()), (1, 1));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn consent_decides_whether_the_job_may_use_ai(pool: PgPool) {
    let f = fixture(&pool).await;
    assert_eq!(f.start().await.2["ai"], false);
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(f.owner, ConsentItem::AiCode, "p", 1, Attestations::BOTH)
        .await
        .unwrap();
    let record = |granted: bool| {
        sqlx::query(
            "INSERT INTO project_code_transfer_consents
             (project_id, user_id, granted, notice_version, user_ai_code_revision)
             VALUES ($1, $2, $3, 1, CASE WHEN $3 THEN 1 END)",
        )
        .bind(f.project)
        .bind(f.owner)
        .bind(granted)
        .execute(&pool)
    };
    // The user's own consent alone is not enough.
    assert_eq!(f.start().await.2["ai"], false);
    record(true).await.unwrap();
    // The earlier analysis without AI does not stand in for this one.
    assert_eq!(
        f.start().await.2,
        json!({"target_sha": SHA_A, "ai": true, "started": true})
    );
    record(false).await.unwrap();
    assert_eq!(f.start().await.2["ai"], false);
    let without: Vec<_> = queued(&pool)
        .await
        .iter()
        .map(|j| j.0["without_ai"].clone())
        .collect();
    assert_eq!(without, [json!(true), json!(false)]);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn refused_requests_add_no_job(pool: PgPool) {
    let f = fixture(&pool).await;
    let id = f.project.to_string();
    let [owner, other] = [f.cookies[0].as_str(), f.cookies[1].as_str()];
    let missing = Uuid::new_v4().to_string();
    for (cookie, origin, project, expected) in [
        (Some(owner), None, &id, StatusCode::FORBIDDEN),
        (
            Some(owner),
            Some("https://evil.example"),
            &id,
            StatusCode::FORBIDDEN,
        ),
        (None, Some(ORIGIN), &id, StatusCode::UNAUTHORIZED),
        (Some(other), Some(ORIGIN), &id, StatusCode::NOT_FOUND),
        (Some(owner), Some(ORIGIN), &missing, StatusCode::NOT_FOUND),
        (
            Some(owner),
            Some(ORIGIN),
            &"x".to_owned(),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(start(&f.app, cookie, origin, project).await.0, expected);
    }
    for (block, restore, expected) in [
        (
            "UPDATE projects SET connection_state = 'suspended'",
            "UPDATE projects SET connection_state = 'active'",
            StatusCode::FORBIDDEN,
        ),
        (
            "UPDATE projects SET connection_state = 'disconnected'",
            "UPDATE projects SET connection_state = 'active'",
            StatusCode::FORBIDDEN,
        ),
        (
            "UPDATE projects SET connection_state = 'deleting'",
            "UPDATE projects SET connection_state = 'active'",
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        // The access snapshot is too old: re-authorize first (#607 leaves this to the start).
        (
            "UPDATE github_integrations SET verified_at = now() - interval '16 minutes'",
            "UPDATE github_integrations SET verified_at = now()",
            StatusCode::FORBIDDEN,
        ),
        (
            "UPDATE github_integrations SET accessible_repository_ids = '{2}'",
            "UPDATE github_integrations SET accessible_repository_ids = '{1}'",
            StatusCode::FORBIDDEN,
        ),
    ] {
        sqlx::query(block).execute(&pool).await.unwrap();
        assert_eq!(f.start().await.0, expected, "{block}");
        sqlx::query(restore).execute(&pool).await.unwrap();
    }
    assert!(queued(&pool).await.is_empty());
    assert_eq!(f.start().await.0, StatusCode::ACCEPTED, "restores worked");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn provider_trouble_is_retryable_and_adds_no_job(pool: PgPool) {
    let f = fixture(&pool).await;
    let retry = Some("60".to_owned());
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    for (head, status, retry) in [
        (
            Head::Status(StatusCode::BAD_GATEWAY, "9"),
            unavailable,
            None,
        ),
        (
            Head::Status(StatusCode::TOO_MANY_REQUESTS, "9"),
            unavailable,
            retry.clone(),
        ),
        (Head::Status(StatusCode::FORBIDDEN, "0"), unavailable, retry),
        // The branch was deleted.
        (
            Head::Status(StatusCode::NOT_FOUND, "9"),
            StatusCode::NOT_FOUND,
            None,
        ),
        // Not a full commit id.
        (Head::Commit("abc"), unavailable, None),
    ] {
        *f.head.lock().unwrap() = head;
        let (got, after, body) = f.start().await;
        assert_eq!((got, after), (status, retry));
        assert_eq!(body["error"]["retryable"], status == unavailable);
    }
    assert!(queued(&pool).await.is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_block_during_the_github_calls_adds_no_job(pool: PgPool) {
    let f = fixture(&pool).await;
    for (state, expected) in [
        ("suspended", StatusCode::FORBIDDEN),
        ("deleting", StatusCode::SERVICE_UNAVAILABLE),
        ("deleted", StatusCode::NOT_FOUND),
    ] {
        *f.head.lock().unwrap() = Head::Block(pool.clone(), state);
        assert_eq!(f.start().await.0, expected, "{state}");
        sqlx::query("UPDATE projects SET connection_state = 'active'")
            .execute(&pool)
            .await
            .unwrap();
    }
    assert!(queued(&pool).await.is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_route_is_limited_per_user_and_absent_unless_enabled(pool: PgPool) {
    let f = fixture(&pool).await;
    let id = f.project.to_string();
    let rule = unfolding_app::rate_limit::Rule {
        burst: 1,
        window: Duration::from_secs(60),
    };
    let limited = router_with(routes_with_analysis(
        state(&pool, &f.head, Arc::new(Limiter::new(rule))).await,
    ));
    let call = |app: axum::Router| {
        let (cookie, id) = (f.cookies[0].clone(), id.clone());
        async move { start(&app, Some(&cookie), Some(ORIGIN), &id).await }
    };
    assert_eq!(call(limited.clone()).await.0, StatusCode::ACCEPTED);
    let (status, retry, _) = call(limited).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(retry.is_some());

    let off = router_with(routes(state(&pool, &f.head, Limiter::unlimited()).await));
    assert_eq!(call(off).await.0, StatusCode::NOT_FOUND);
    assert_eq!(queued(&pool).await.len(), 1);
}

/// Publishes `sha` without AI as the current publication, as a finished analysis would.
async fn publish_now(pool: &PgPool, f: &Fixture, sha: &str) {
    use unfolding_adapters::analysis_snapshots::{NewSnapshot, Publish, current, publish};
    use unfolding_app::analysis_initial::{ANALYZER_VERSION, EMPTY_CONFIG_HASH};
    let expected = current(pool, f.owner, f.project)
        .await
        .unwrap()
        .map(|c| c.snapshot_id);
    let snapshot = NewSnapshot {
        project_id: f.project,
        generation: 1,
        target_sha: sha.into(),
        analyzer_version: ANALYZER_VERSION.into(),
        config_hash: EMPTY_CONFIG_HASH.into(),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![],
    };
    let published = publish(pool, f.owner, &snapshot, expected).await.unwrap();
    assert!(matches!(published, Publish::Published(_)));
}

/// #606: a commit that is already the current publication is not started again, and a branch
/// rewound to an analysed commit starts it again.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_rewound_branch_starts_again_and_a_published_commit_does_not(pool: PgPool) {
    let f = fixture(&pool).await;
    assert_eq!(f.start().await.2["started"], true);
    sqlx::query("UPDATE jobs SET state = 'succeeded', finished_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    publish_now(&pool, &f, SHA_A).await;
    assert_eq!(f.start().await.2["started"], false);

    *f.head.lock().unwrap() = Head::Commit(SHA_B);
    assert_eq!(f.start().await.2["started"], true);
    sqlx::query("UPDATE jobs SET state = 'succeeded', finished_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    publish_now(&pool, &f, SHA_B).await;

    // The branch is rewound to A: the earlier A job succeeded, yet A starts again.
    *f.head.lock().unwrap() = Head::Commit(SHA_A);
    let (_, _, body) = f.start().await;
    assert_eq!(
        body,
        json!({"target_sha": SHA_A, "ai": false, "started": true})
    );
    assert_eq!(queued(&pool).await.len(), 3);
}
