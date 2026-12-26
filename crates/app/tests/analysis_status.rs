//! `GET /projects/{id}/analysis` (#69) with the real router and database. GitHub is a local
//! synthetic fixture and the token port is fake; no live calls.

use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Uuid};
use tower::ServiceExt;
use unfolding_adapters::github_integrations::*;
use unfolding_adapters::github_repositories::Lister;
use unfolding_adapters::jobs;
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::analysis_initial::{JOB_KIND, new_job, new_job_without_ai};
use unfolding_app::http::router_with;
use unfolding_app::projects::{ProjectState, routes_with_analysis};
use unfolding_app::rate_limit::Limiter;
use unfolding_domain::github_integration::*;
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LEASE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

struct Tokens;

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, _: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        Ok(IssuedToken {
            token: InstallationToken::new("ghs_synthetic_secret"),
            expires_at: SystemTime::now() + Duration::from_secs(600),
        })
    }
}

struct Fixture {
    pool: PgPool,
    app: axum::Router,
    owner: Uuid,
    /// The owner's session, then another user's.
    cookies: [String; 2],
    project: Uuid,
}

async fn fixture(pool: PgPool) -> Fixture {
    let installation = record_installation(
        &pool,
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
    assert!(verify_installation(&pool, installation).await.unwrap());
    let mut users = Vec::new();
    for n in 0..2 {
        let user_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
        let link = UserIntegration {
            user_id,
            installation_id: installation,
            github_user_id: 40 + n,
        };
        let integration = record_integration(&pool, &link).await.unwrap();
        let session = sessions::issue(&pool, user_id, Policy::default())
            .await
            .unwrap();
        let live = SystemTime::now() + LEASE;
        assert!(
            verify_integration(&pool, session.session_id, user_id, integration, live, &[1])
                .await
                .unwrap()
        );
        users.push((
            user_id,
            integration,
            format!("unfolding_session={}", session.token),
        ));
    }
    let project = create_project(
        &pool,
        &NewProject {
            owner_id: users[0].0,
            integration_id: users[0].1,
            repository_id: 1,
            selected_branch: "feature/x".into(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let github = axum::Router::new().fallback(|| async {
        let repo = json!({"id": 1, "name": "synthetic", "private": true, "default_branch": "main"});
        axum::Json(json!({"total_count": 1, "repositories": [repo]}))
    });
    tokio::spawn(async move { axum::serve(listener, github).await.unwrap() });
    let state = ProjectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: "https://web.example".into(),
        lister: Lister {
            pool: pool.clone(),
            tokens: Tokens,
            http: unfolding_adapters::github_oauth::http_client().unwrap(),
            api_base,
        },
        limit: Limiter::unlimited(),
        gate: unfolding_app::consent::Gate {
            external_ai_enabled: false,
            external_image_enabled: false,
        },
    };
    Fixture {
        app: router_with(routes_with_analysis(state)),
        owner: users[0].0,
        cookies: [users[0].2.clone(), users[1].2.clone()],
        project,
        pool,
    }
}

impl Fixture {
    async fn read_as(&self, cookie: Option<&str>) -> (StatusCode, Value) {
        let mut request = Request::builder().uri(format!("/projects/{}/analysis", self.project));
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let response = (self.app.clone())
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        if status == StatusCode::OK {
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        for hidden in ["synthetic", "feature/x", "ai_", "source_", "owner"] {
            assert!(!text.contains(hidden), "{hidden} in {text}");
        }
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn run(&self) -> Value {
        let (status, body) = self.read_as(Some(&self.cookies[0])).await;
        assert_eq!(status, StatusCode::OK);
        body["run"].clone()
    }

    async fn claim(&self) -> jobs::Claimed {
        jobs::claim(&self.pool, &[JOB_KIND.to_owned()], LEASE)
            .await
            .unwrap()
            .expect("a due job")
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_limit_wait_shows_its_reason_and_when_it_resumes(pool: PgPool) {
    let f = fixture(pool).await;
    assert_eq!(f.run().await, Value::Null, "never analyzed");

    let job = new_job(f.owner, f.project, 1, SHA_A, None);
    jobs::enqueue(&f.pool, &job).await.unwrap().unwrap();
    let queued = json!({"target_sha": SHA_A, "ai": true, "state": "queued", "wait": "queue"});
    assert_eq!(f.run().await, queued);

    for (code, wait) in [
        ("ai_budget_wait", "budget"),
        ("ai_quota_exhausted", "daily_limit"),
        ("ai_user_cap_reached", "user_limit"),
    ] {
        let claimed = f.claim().await;
        let running = json!({"target_sha": SHA_A, "ai": true, "state": "running"});
        assert_eq!(f.run().await, running, "an earlier wait is not shown");
        jobs::defer(&f.pool, claimed.id, claimed.fence, code, HOUR, 72 * HOUR)
            .await
            .unwrap();
        let run = f.run().await;
        assert_eq!(
            (&run["state"], &run["wait"]),
            (&json!("queued"), &json!(wait))
        );
        // The database agrees that this is the resume time, to the second.
        let exact: bool = sqlx::query_scalar(
            "SELECT date_trunc('second', run_at) = $1::text::timestamptz FROM jobs",
        )
        .bind(run["resumes_at"].as_str().unwrap())
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert!(exact, "{run}");
        // The limit was reset: only a worker is missing now.
        sqlx::query("UPDATE jobs SET run_at = now()")
            .execute(&f.pool)
            .await
            .unwrap();
        assert_eq!(f.run().await, queued);
    }

    // The wait passed its maximum.
    let claimed = f.claim().await;
    let expired = jobs::defer(
        &f.pool,
        claimed.id,
        claimed.fence,
        "ai_quota_exhausted",
        HOUR,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(expired, jobs::DeferOutcome::Expired);
    let failed = json!({"target_sha": SHA_A, "ai": true, "state": "failed", "failure": "limit"});
    assert_eq!(f.run().await, failed);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_newest_analysis_of_the_current_generation_is_shown(pool: PgPool) {
    let f = fixture(pool).await;
    let first = new_job(f.owner, f.project, 1, SHA_A, None);
    jobs::enqueue(&f.pool, &first).await.unwrap().unwrap();
    let claimed = f.claim().await;
    assert!(jobs::cancel(&f.pool, claimed.id).await.unwrap());
    assert_eq!(f.run().await["state"], "cancel_requested");
    jobs::acknowledge_cancel(&f.pool, claimed.id, claimed.fence)
        .await
        .unwrap();
    assert_eq!(f.run().await["state"], "cancelled");

    let second = new_job_without_ai(f.owner, f.project, 1, SHA_B, None);
    jobs::enqueue(&f.pool, &second).await.unwrap().unwrap();
    let claimed = f.claim().await;
    assert!(
        jobs::complete(&f.pool, claimed.id, claimed.fence)
            .await
            .unwrap()
    );
    let done = json!({"target_sha": SHA_B, "ai": false, "state": "succeeded"});
    assert_eq!(f.run().await, done);

    // A reconnected Project needs a new analysis; the old one is not its state.
    sqlx::query("UPDATE projects SET generation = 2")
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(f.run().await, Value::Null);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn only_the_owner_with_current_access_reads_it(pool: PgPool) {
    let f = fixture(pool).await;
    let job = new_job(f.owner, f.project, 1, SHA_A, None);
    jobs::enqueue(&f.pool, &job).await.unwrap().unwrap();
    assert_eq!(f.read_as(None).await.0, StatusCode::UNAUTHORIZED);
    let other = f.read_as(Some(&f.cookies[1])).await;
    assert_eq!(other.0, StatusCode::NOT_FOUND);

    // A wait outlasts the 5 minutes of derived data, not the 15 of a Project read.
    for (age, expected) in [
        ("10 minutes", StatusCode::OK),
        ("16 minutes", StatusCode::FORBIDDEN),
    ] {
        sqlx::query("UPDATE github_integrations SET verified_at = now() - $1::text::interval")
            .bind(age)
            .execute(&f.pool)
            .await
            .unwrap();
        assert_eq!(f.read_as(Some(&f.cookies[0])).await.0, expected, "{age}");
    }
    sqlx::query("UPDATE projects SET connection_state = 'suspended'")
        .execute(&f.pool)
        .await
        .unwrap();
    let blocked = f.read_as(Some(&f.cookies[0])).await;
    assert_eq!(blocked.0, StatusCode::FORBIDDEN);
}
