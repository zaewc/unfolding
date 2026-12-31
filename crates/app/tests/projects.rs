//! Project creation (#286) with the real router and database. GitHub is a local
//! synthetic fixture and the token port is fake; no live calls.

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
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::http::router_with;
use unfolding_app::projects::{ProjectState, routes};
use unfolding_domain::consent::{ConsentItem, ConsentStore};
use unfolding_domain::github_integration::*;
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

const TOKEN: &str = "ghs_synthetic_secret";
const ORIGIN: &str = "https://web.example";

struct Tokens;

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, id: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        assert_eq!(id, 20);
        Ok(IssuedToken {
            token: InstallationToken::new(TOKEN),
            expires_at: SystemTime::now() + Duration::from_secs(600),
        })
    }
}

fn repo(id: i64) -> Value {
    json!({"id": id, "name": format!("synthetic-{id}"), "private": false,
           "default_branch": "main"})
}

/// Installation repositories 1, 2, 3; branches `main` and `feature/x` exist everywhere.
async fn github(
    State(mode): State<&'static str>,
    uri: Uri,
) -> (
    StatusCode,
    [(&'static str, &'static str); 1],
    axum::Json<Value>,
) {
    let remaining = [(
        "x-ratelimit-remaining",
        if mode == "rate" { "0" } else { "9" },
    )];
    match mode {
        "rate" => return (StatusCode::FORBIDDEN, remaining, axum::Json(json!({}))),
        "down" => return (StatusCode::BAD_GATEWAY, remaining, axum::Json(json!({}))),
        _ => {}
    }
    let path = uri.path();
    if let Some(branch) = path
        .split_once("/branches/")
        .map(|(_, branch)| branch.to_owned())
    {
        return match branch.as_str() {
            "main" | "feature/x" => (
                StatusCode::OK,
                remaining,
                axum::Json(json!({"name": branch})),
            ),
            _ => (StatusCode::NOT_FOUND, remaining, axum::Json(json!({}))),
        };
    }
    let mut repositories = [repo(1), repo(2), repo(3)];
    // Only these modes send an owner, so other tests keep running without a stored name.
    let named = match mode {
        "named" => Some(("octo", "first-name")),
        "renamed" => Some(("octo", "second-name")),
        "bad-owner" => Some(("octo/evil", "third-name")),
        _ => None,
    };
    if let Some((owner, name)) = named {
        for repository in &mut repositories {
            repository["owner"] = json!({"login": owner});
            repository["name"] = json!(name);
        }
    }
    (
        StatusCode::OK,
        remaining,
        axum::Json(json!({"total_count": 3, "repositories": repositories})),
    )
}

async fn app(pool: &PgPool, mode: &'static str) -> axum::Router {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new().fallback(github).with_state(mode);
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    router_with(routes(ProjectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: ORIGIN.into(),
        lister: Lister {
            pool: pool.clone(),
            tokens: Tokens,
            http: unfolding_adapters::github_oauth::http_client().unwrap(),
            api_base,
        },
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
        gate: unfolding_app::consent::Gate {
            external_ai_enabled: true,
            external_image_enabled: false,
        },
    }))
}

/// One organization installation (id 20) shared by two verified users.
async fn fixture(pool: &PgPool, access: [&[i64]; 2]) -> [(String, Uuid); 2] {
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
    let mut out = Vec::new();
    for (n, ids) in access.into_iter().enumerate() {
        let user_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
        let link = UserIntegration {
            user_id,
            installation_id: installation,
            github_user_id: 40 + n as i64,
        };
        let id = record_integration(pool, &link).await.unwrap();
        let live = SystemTime::now() + Duration::from_secs(60);
        let authorizing = sessions::issue(pool, user_id, Policy::default())
            .await
            .unwrap()
            .session_id;
        assert!(
            verify_integration(pool, authorizing, user_id, id, live, ids)
                .await
                .unwrap()
        );
        let token = sessions::issue(pool, user_id, Policy::default())
            .await
            .unwrap()
            .token;
        out.push((format!("unfolding_session={token}"), id));
    }
    out.try_into().unwrap()
}

/// (status, Retry-After, body); asserts no token or provider detail reaches a body.
async fn post(
    app: &axum::Router,
    cookie: Option<&str>,
    origin: Option<&str>,
    body: &str,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri("/projects")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let (status, retry) = (
        response.status(),
        response.headers().get(header::RETRY_AFTER).cloned(),
    );
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains("synthetic-"));
    (
        status,
        retry.map(|v| v.to_str().unwrap().into()),
        serde_json::from_str(&text).unwrap(),
    )
}

fn request(integration: Uuid, repository: i64, branch: &str) -> String {
    json!({"integration_id": integration.to_string(), "repository_id": repository, "branch": branch})
        .to_string()
}

async fn create(
    app: &axum::Router,
    cookie: &str,
    integration: Uuid,
    repository: i64,
    branch: &str,
) -> (StatusCode, Value) {
    let (status, _, body) = post(
        app,
        Some(cookie),
        Some(ORIGIN),
        &request(integration, repository, branch),
    )
    .await;
    (status, body)
}

/// The current publication, as the expected value of a publish (#606).
async fn latest(pool: &PgPool, owner: Uuid, project: Uuid) -> Option<Uuid> {
    unfolding_adapters::analysis_snapshots::current(pool, owner, project)
        .await
        .unwrap()
        .map(|c| c.snapshot_id)
}

async fn count(pool: &PgPool) -> (i64, i64) {
    (
        sqlx::query_scalar("SELECT count(*) FROM projects")
            .fetch_one(pool)
            .await
            .unwrap(),
        sqlx::query_scalar("SELECT count(*) FROM project_members")
            .fetch_one(pool)
            .await
            .unwrap(),
    )
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn creates_once_and_an_identical_request_returns_the_same_project(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1, 2], &[1]]).await;
    let (status, created) = create(&app, &a, a_id, 1, "feature/x").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["repository_id"], 1);
    assert_eq!(created["branch"], "feature/x");
    assert_eq!(created["connection_state"], "active");
    assert_eq!(created["generation"], 1);
    assert_eq!(created.as_object().unwrap().len(), 5);
    let (status, again) = create(&app, &a, a_id, 1, "feature/x").await;
    assert_eq!((status, &again), (StatusCode::OK, &created));
    assert_eq!(count(&pool).await, (1, 1));
    // Another branch of the same repository is another Project.
    assert_eq!(
        create(&app, &a, a_id, 1, "main").await.0,
        StatusCode::CREATED
    );
    assert_eq!(count(&pool).await, (2, 2));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn concurrent_identical_submits_resolve_to_one_created_and_the_rest_existing(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let (app, a) = (app.clone(), a.clone());
            tokio::spawn(async move { create(&app, &a, a_id, 1, "main").await })
        })
        .collect();
    let mut results = Vec::new();
    for task in tasks {
        results.push(task.await.unwrap());
    }
    let created = results
        .iter()
        .filter(|(s, _)| *s == StatusCode::CREATED)
        .count();
    let existing = results.iter().filter(|(s, _)| *s == StatusCode::OK).count();
    assert_eq!((created, existing), (1, 7));
    assert!(
        results
            .iter()
            .all(|(_, b)| b["project_id"] == results[0].1["project_id"])
    );
    assert_eq!(count(&pool).await, (1, 1));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn origin_session_and_body_are_checked_before_anything_is_created(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let ok = request(a_id, 1, "main");
    for origin in [None, Some("https://evil.example"), Some("null")] {
        assert_eq!(
            post(&app, Some(&a), origin, &ok).await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        post(&app, None, Some(ORIGIN), &ok).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post(&app, Some("unfolding_session=bogus"), Some(ORIGIN), &ok)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let bad = [
        "not json".to_owned(),
        "{}".to_owned(),
        json!({"integration_id": "x", "repository_id": 1, "branch": "main"}).to_string(),
        json!({"integration_id": a_id.to_string(), "repository_id": 0, "branch": "main"}).to_string(),
        json!({"integration_id": a_id.to_string(), "repository_id": "1", "branch": "main"}).to_string(),
        json!({"integration_id": a_id.to_string(), "repository_id": 1, "branch": "main", "owner_id": a_id.to_string()})
            .to_string(),
        request(a_id, 1, ""),
        request(a_id, 1, " main"),
        request(a_id, 1, "a//b"),
        request(a_id, 1, "../main"),
        request(a_id, 1, "ma\nin"),
        request(a_id, 1, &"b".repeat(256)),
        format!("{{\"pad\":\"{}\"}}", "x".repeat(5000)),
    ];
    for body in bad {
        assert_eq!(
            post(&app, Some(&a), Some(ORIGIN), &body).await.0,
            StatusCode::BAD_REQUEST,
            "{body:.60}"
        );
    }
    assert_eq!(count(&pool).await, (0, 0));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn forged_or_unselectable_targets_are_a_uniform_not_found(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (_, b_id)] = fixture(&pool, [&[1, 2], &[1, 3]]).await;
    let missing = create(&app, &a, Uuid::new_v4(), 1, "main").await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
    for (integration, repository, branch) in [
        (b_id, 1, "main"),    // another user's Integration
        (a_id, 3, "main"),    // installation-only: the user cannot access it
        (a_id, 99, "main"),   // unknown repository
        (a_id, 1, "missing"), // branch GitHub does not know
    ] {
        let got = create(&app, &a, integration, repository, branch).await;
        assert_eq!(got.0, StatusCode::NOT_FOUND);
        assert_eq!(got.1["error"]["code"], "not_found");
        assert_eq!(
            got.1["error"].as_object().unwrap().len(),
            missing.1["error"].as_object().unwrap().len()
        );
    }
    // Access removed after the user listed repositories: refused, nothing created.
    sqlx::query("UPDATE github_integrations SET accessible_repository_ids = '{1}' WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        create(&app, &a, a_id, 2, "main").await.0,
        StatusCode::NOT_FOUND
    );
    // A repository denial hides the repository, even if the access snapshot still lists it.
    sqlx::query(DENY).bind(1_i64).execute(&pool).await.unwrap();
    assert_eq!(
        create(&app, &a, a_id, 1, "main").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(count(&pool).await, (0, 0));
}

const DENY: &str = "INSERT INTO github_installation_denials
    (app_id, environment, installation_id, repository_id) VALUES (10, 'development', 20, $1)";

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_unusable_own_integration_is_forbidden_and_provider_trouble_is_unavailable(
    pool: PgPool,
) {
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let app_ok = app(&pool, "one").await;
    sqlx::query(
        "UPDATE github_integrations SET verified_at = now() - interval '16 minutes' WHERE id = $1",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        create(&app_ok, &a, a_id, 1, "main").await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query("UPDATE github_integrations SET verified_at = now() WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, retry, body) = post(
        &app(&pool, "down").await,
        Some(&a),
        Some(ORIGIN),
        &request(a_id, 1, "main"),
    )
    .await;
    assert_eq!(
        (status, retry, &body["error"]["code"]),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            None,
            &json!("provider_unavailable")
        )
    );
    let (status, retry, _) = post(
        &app(&pool, "rate").await,
        Some(&a),
        Some(ORIGIN),
        &request(a_id, 1, "main"),
    )
    .await;
    assert_eq!(
        (status, retry.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("60"))
    );
    sqlx::query(DENY).bind(0_i64).execute(&pool).await.unwrap();
    assert_eq!(
        create(&app_ok, &a, a_id, 1, "main").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(count(&pool).await, (0, 0));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_existing_project_of_another_integration_or_state_is_not_found_not_returned(
    pool: PgPool,
) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    // The same owner reaches repository 1 through a second installation's Integration.
    let second = record_installation(
        &pool,
        &Installation {
            app_id: 10,
            environment: Environment::Development,
            installation_id: 21,
            account_id: 31,
            account_type: AccountType::Organization,
            repository_selection: RepositorySelection::Selected,
            contents_read: true,
            metadata_read: true,
        },
    )
    .await
    .unwrap();
    assert!(verify_installation(&pool, second).await.unwrap());
    let owner: Uuid = sqlx::query_scalar("SELECT user_id FROM github_integrations WHERE id = $1")
        .bind(a_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let other = record_integration(
        &pool,
        &UserIntegration {
            user_id: owner,
            installation_id: second,
            github_user_id: 40,
        },
    )
    .await
    .unwrap();
    let authorizing = sessions::issue(&pool, owner, Policy::default())
        .await
        .unwrap()
        .session_id;
    assert!(
        verify_integration(
            &pool,
            authorizing,
            owner,
            other,
            SystemTime::now() + Duration::from_secs(60),
            &[1]
        )
        .await
        .unwrap()
    );
    let seeded = unfolding_adapters::projects::create_project(
        &pool,
        &unfolding_adapters::projects::NewProject {
            owner_id: owner,
            integration_id: other,
            repository_id: 1,
            selected_branch: "main".into(),
        },
    )
    .await
    .unwrap();
    assert!(seeded.is_some());
    assert_eq!(
        create(&app, &a, a_id, 1, "main").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(count(&pool).await, (1, 1));
    // The same Integration, once the Project is being deleted, is never revived (#378).
    sqlx::query("UPDATE projects SET integration_id = $1, connection_state = 'deleting'")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        create(&app, &a, a_id, 1, "main").await.0,
        StatusCode::NOT_FOUND
    );
    // Once deletion has finished, the same selection is a new Project.
    sqlx::query("UPDATE projects SET connection_state = 'deleted'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, renewed) = create(&app, &a, a_id, 1, "main").await;
    assert_eq!(
        (status, &renewed["generation"]),
        (StatusCode::CREATED, &json!(1))
    );
    assert_eq!(count(&pool).await, (2, 2));
}

/// Restricts installation 20 the way a stored denial does (#321): repository 0
/// suspends, a repository ID disconnects.
async fn restrict(pool: &PgPool, repository: i64) {
    sqlx::query(DENY)
        .bind(repository)
        .execute(pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    unfolding_adapters::projects::fence_denials(&mut tx, (10, "development"), 20, &[repository])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn lift(pool: &PgPool) {
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(pool)
        .await
        .unwrap();
}

/// The same owner's identical request reactivates the Project in place once access is
/// proven again: same ID, new generation, no second row (#378).
async fn reactivates_in_place(pool: PgPool, denied: i64, blocked: StatusCode) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (b, b_id)] = fixture(&pool, [&[1], &[1]]).await;
    let (status, created) = create(&app, &a, a_id, 1, "main").await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/projects/{}", created["project_id"].as_str().unwrap());
    restrict(&pool, denied).await;
    assert_eq!(create(&app, &a, a_id, 1, "main").await.0, blocked);
    lift(&pool).await;
    // Another user's identical selection is their own Project, never this one.
    assert_eq!(
        create(&app, &b, b_id, 1, "main").await.0,
        StatusCode::CREATED
    );
    assert_eq!(get(&app, Some(&a), &uri).await.0, StatusCode::FORBIDDEN);
    let (status, again) = create(&app, &a, a_id, 1, "main").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["project_id"], created["project_id"]);
    assert_eq!(again["connection_state"], "active");
    assert_eq!(again["generation"], 3);
    assert_eq!(
        get(&app, Some(&a), &uri).await,
        (StatusCode::OK, again.clone())
    );
    assert_eq!(
        create(&app, &a, a_id, 1, "main").await,
        (StatusCode::OK, again)
    );
    assert_eq!(count(&pool).await, (2, 2));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_suspended_project_is_reactivated_by_the_same_request(pool: PgPool) {
    // While the installation is suspended the owner's Integration is not usable.
    reactivates_in_place(pool, 0, StatusCode::FORBIDDEN).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_disconnected_project_is_reactivated_by_the_same_request(pool: PgPool) {
    // While the repository is removed it is not selectable.
    reactivates_in_place(pool, 1, StatusCode::NOT_FOUND).await;
}

async fn get(app: &axum::Router, cookie: Option<&str>, uri: &str) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    if status.is_success() {
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains("synthetic-"));
    (status, serde_json::from_str(&text).unwrap())
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn only_the_owner_reads_an_active_project_and_others_see_a_uniform_not_found(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&app, &a, a_id, 1, "main").await;
    let uri = format!("/projects/{}", created["project_id"].as_str().unwrap());
    assert_eq!(get(&app, Some(&a), &uri).await, (StatusCode::OK, created));
    let foreign = get(&app, Some(&b), &uri).await;
    let unknown = get(&app, Some(&b), &format!("/projects/{}", Uuid::new_v4())).await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    assert_eq!(foreign.1["error"]["code"], "not_found");
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(
        foreign.1["error"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        unknown.1["error"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>()
    );
    assert_eq!(get(&app, None, &uri).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        get(&app, Some(&a), "/projects/not-a-uuid").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn revoked_and_cleaning_projects_are_blocked_without_content(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1, 2], &[1]]).await;
    let (_, first) = create(&app, &a, a_id, 1, "main").await;
    let (_, second) = create(&app, &a, a_id, 2, "main").await;
    let first = format!("/projects/{}", first["project_id"].as_str().unwrap());
    let second = format!("/projects/{}", second["project_id"].as_str().unwrap());
    assert_eq!(get(&app, Some(&a), &first).await.0, StatusCode::OK);
    // A stored repository denial blocks the read even before the Project row is fenced.
    sqlx::query(DENY).bind(1_i64).execute(&pool).await.unwrap();
    let (status, body) = get(&app, Some(&a), &first).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("forbidden"))
    );
    assert!(body.get("project_id").is_none() && body["error"].get("branch").is_none());
    assert_eq!(get(&app, Some(&a), &second).await.0, StatusCode::OK); // unrelated repo isolated
    // Fenced by the lifecycle: suspended and disconnected are revoked, deleting is pending.
    for (state, expected, code) in [
        ("suspended", StatusCode::FORBIDDEN, "forbidden"),
        ("disconnected", StatusCode::FORBIDDEN, "forbidden"),
        (
            "deleting",
            StatusCode::SERVICE_UNAVAILABLE,
            "deletion_pending",
        ),
        ("deleted", StatusCode::NOT_FOUND, "not_found"),
    ] {
        sqlx::query("UPDATE projects SET connection_state = $1, generation = generation + 1 WHERE repository_id = 2")
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        let (status, body) = get(&app, Some(&a), &second).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (expected, &json!(code)),
            "{state}"
        );
        assert!(body.get("project_id").is_none());
    }
    // An installation-wide denial blocks an active Project too.
    sqlx::query("UPDATE projects SET connection_state = 'active'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(DENY).bind(0_i64).execute(&pool).await.unwrap();
    assert_eq!(get(&app, Some(&a), &second).await.0, StatusCode::FORBIDDEN);
}

async fn read_status(app: &axum::Router, cookie: &str, uri: &str) -> (StatusCode, Option<String>) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let retry = response
        .headers()
        .get(header::RETRY_AFTER)
        .map(|v| v.to_str().unwrap().to_owned());
    (response.status(), retry)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_read_rechecks_current_access_and_holds_when_the_provider_cannot_answer(pool: PgPool) {
    let app_ok = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1, 2], &[1]]).await;
    let (_, created) = create(&app_ok, &a, a_id, 1, "main").await;
    let uri = format!("/projects/{}", created["project_id"].as_str().unwrap());
    assert_eq!(read_status(&app_ok, &a, &uri).await.0, StatusCode::OK);

    // GitHub cannot answer: hold with 503, never a state change or a false revocation.
    let down = read_status(&app(&pool, "down").await, &a, &uri).await;
    assert_eq!(down, (StatusCode::SERVICE_UNAVAILABLE, None));
    let rate = read_status(&app(&pool, "rate").await, &a, &uri).await;
    assert_eq!(
        rate,
        (StatusCode::SERVICE_UNAVAILABLE, Some("60".to_owned()))
    );
    let stored: (String, i64) =
        sqlx::query_as("SELECT connection_state, generation FROM projects LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored,
        ("active".to_owned(), created["generation"].as_i64().unwrap())
    );
    assert_eq!(read_status(&app_ok, &a, &uri).await.0, StatusCode::OK);

    // The user's access snapshot no longer covers the repository: revoked, no webhook needed.
    sqlx::query("UPDATE github_integrations SET accessible_repository_ids = '{2}' WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = get(&app_ok, Some(&a), &uri).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("forbidden"))
    );
    assert!(body.get("project_id").is_none());
    // The snapshot denial wins over a provider outage: no 503 that hides the re-authorization.
    assert_eq!(
        read_status(&app(&pool, "down").await, &a, &uri).await,
        (StatusCode::FORBIDDEN, None)
    );
    sqlx::query("UPDATE github_integrations SET accessible_repository_ids = '{1,2}' WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(read_status(&app_ok, &a, &uri).await.0, StatusCode::OK);

    // A user access check older than the window must be repeated (re-authorize).
    sqlx::query(
        "UPDATE github_integrations SET verified_at = now() - interval '16 minutes' WHERE id = $1",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        read_status(&app_ok, &a, &uri).await.0,
        StatusCode::FORBIDDEN
    );
}

/// #498: derived-data reads accept a user access snapshot of at most 5 minutes, the
/// status read keeps 15 minutes.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn derived_data_reads_need_a_fresher_user_access_snapshot_than_the_status_read(pool: PgPool) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let status = format!("/projects/{project}");
    let derived = [
        format!("/projects/{project}/learning-paths"),
        format!("/projects/{project}/analysis-review"),
    ];
    for minutes in [4_i32, 6] {
        sqlx::query(
            "UPDATE github_integrations SET verified_at = now() - make_interval(mins => $2) WHERE id = $1",
        )
        .bind(a_id)
        .bind(minutes)
        .execute(&pool)
        .await
        .unwrap();
        // The status read is unchanged: still allowed inside 15 minutes.
        assert_eq!(read_status(&ok, &a, &status).await.0, StatusCode::OK);
        let want = if minutes == 4 {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        for uri in &derived {
            assert_eq!(
                read_status(&ok, &a, uri).await.0,
                want,
                "{minutes} min {uri}"
            );
        }
    }
}

/// #498/#504: the user lost the repository but the App installation stays active. The
/// status read and every derived read answer 403 with no content, and a user who still
/// has access is unaffected.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_user_who_lost_the_repository_is_blocked_on_derived_reads_while_the_installation_stays(
    pool: PgPool,
) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    seed_learning(&pool, &project).await;
    let uris = [
        format!("/projects/{project}"),
        format!("/projects/{project}/learning-paths"),
        format!("/projects/{project}/analysis-review"),
    ];
    for uri in &uris {
        assert_eq!(get(&ok, Some(&a), uri).await.0, StatusCode::OK, "{uri}");
    }
    // The user's fresh snapshot no longer lists the repository; the installation is untouched.
    sqlx::query("UPDATE github_integrations SET accessible_repository_ids = '{2}' WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    for uri in &uris {
        let (status, body) = get(&ok, Some(&a), uri).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (StatusCode::FORBIDDEN, &json!("forbidden")),
            "{uri}"
        );
        assert!(body.get("paths").is_none() && body.get("candidates").is_none());
    }
    // Another user is a uniform not found and is not affected by the revocation.
    for uri in &uris {
        assert_eq!(
            get(&ok, Some(&b), uri).await.0,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

/// Publishes a snapshot with one feature path and one technology path and records
/// `react.state` as verified in v1 and restarted in v2, `react.effects` as verified
/// (#434). Synthetic data only.
async fn seed_learning(pool: &PgPool, project: &str) {
    use unfolding_adapters::analysis_snapshots::{NewSnapshot, Publish, publish};
    use unfolding_adapters::learning_paths::save_paths;
    use unfolding_domain::learning::path::{FeaturePath, ModuleRole, PathModule, TechnologyPath};
    let id = Uuid::parse_str(project).unwrap();
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let snapshot = NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: "a".repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![],
    };
    let Publish::Published(snapshot_id) =
        publish(pool, owner, &snapshot, latest(pool, owner, id).await)
            .await
            .unwrap()
    else {
        panic!("publish fenced");
    };
    let module = |concept: &str, role, prerequisites: &[&str], evidence: &[&str]| PathModule {
        concept: concept.into(),
        role,
        evidence: evidence.iter().map(|e| e.to_string()).collect(),
        prerequisites: prerequisites.iter().map(|p| p.to_string()).collect(),
    };
    let feature = FeaturePath {
        feature_id: "login".into(),
        catalog_version: 1,
        modules: vec![
            module("react.state", ModuleRole::Prerequisite, &[], &[]),
            module(
                "react.effects",
                ModuleRole::Evidenced,
                &["react.state"],
                &["src/login.tsx:12"],
            ),
        ],
    };
    let technology = TechnologyPath {
        technology: "react".into(),
        catalog_version: 1,
        evidence: vec!["package.json:3".into()],
        modules: vec![module("react.state", ModuleRole::Owned, &[], &[])],
    };
    // Saved out of order; the response sorts by subject.
    let auth = FeaturePath {
        feature_id: "auth".into(),
        catalog_version: 1,
        modules: vec![module("react.state", ModuleRole::Prerequisite, &[], &[])],
    };
    let features = [feature, auth];
    assert!(
        save_paths(pool, owner, id, 1, snapshot_id, &features, &[technology])
            .await
            .unwrap()
    );
    sqlx::query(
        "INSERT INTO lesson_progress (project_id, user_id, concept, stage, version, last_verified)
         VALUES ($1, $2, 'react.state', 'learning', 'v2', 'v1'),
                ($1, $2, 'react.effects', 'verified', 'v1', 'v1')",
    )
    .bind(id)
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn learning_paths_follow_the_contract_for_the_owner_only(pool: PgPool) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/learning-paths");

    // No published analysis yet: an empty 200, not an error.
    let (status, empty) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["snapshot_id"], Value::Null);
    assert_eq!(empty["paths"], json!([]));

    seed_learning(&pool, &project).await;
    let response = ok
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::COOKIE, &a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    let both = json!({"features": ["auth", "login"], "technologies": ["react"]});
    let expected = json!({
        "contract_version": 1,
        "project_id": project,
        "generation": 1,
        "snapshot_id": body["snapshot_id"],
        "target_sha": "a".repeat(40),
        "paths": [
            {"kind": "feature", "subject": "auth", "catalog_version": 1, "modules": [
                {"concept": "react.state", "role": "prerequisite", "prerequisites": [],
                 "links": both}]},
            {"kind": "feature", "subject": "login", "catalog_version": 1, "modules": [
                {"concept": "react.state", "role": "prerequisite", "prerequisites": [],
                 "links": both},
                {"concept": "react.effects", "role": "evidenced",
                 "prerequisites": ["react.state"],
                 "links": {"features": ["login"], "technologies": []}}]},
            {"kind": "technology", "subject": "react", "catalog_version": 1, "modules": [
                {"concept": "react.state", "role": "owned", "prerequisites": [],
                 "links": both}]}],
        "progress": {"completed_concepts": ["react.effects", "react.state"],
                     "needs_reverification": ["react.state"]}
    });
    assert_eq!(body, expected);
    assert!(body["snapshot_id"].is_string());
    // No evidence or file path leaves the server.
    assert!(!body.to_string().contains("login.tsx") && !body.to_string().contains("package"));

    // Same error semantics as GET /projects/{project_id}, without any path field.
    let foreign_response = ok
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::COOKIE, &b)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        foreign_response.headers()[header::CACHE_CONTROL],
        "no-store"
    );
    let foreign = get(&ok, Some(&b), &uri).await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    assert!(foreign.1.get("paths").is_none());
    assert_eq!(get(&ok, None, &uri).await.0, StatusCode::UNAUTHORIZED);
    let bad = get(&ok, Some(&a), "/projects/not-a-uuid/learning-paths").await;
    assert_eq!(bad.0, StatusCode::BAD_REQUEST);
    for (state, expected, code) in [
        ("suspended", StatusCode::FORBIDDEN, "forbidden"),
        (
            "deleting",
            StatusCode::SERVICE_UNAVAILABLE,
            "deletion_pending",
        ),
    ] {
        sqlx::query("UPDATE projects SET connection_state = $1, generation = generation + 1")
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        let (status, body) = get(&ok, Some(&a), &uri).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (expected, &json!(code)),
            "{state}"
        );
        assert!(body.get("paths").is_none() && body.get("progress").is_none());
    }
    // Provider trouble holds the read like the project read does.
    sqlx::query("UPDATE projects SET connection_state = 'active'")
        .execute(&pool)
        .await
        .unwrap();
    let down = read_status(&app(&pool, "down").await, &a, &uri).await;
    assert_eq!(down, (StatusCode::SERVICE_UNAVAILABLE, None));
}

/// POST /projects/{id}/progress; (status, Cache-Control, body).
async fn record_progress(
    app: &axum::Router,
    cookie: &str,
    origin: Option<&str>,
    uri: &str,
    body: Value,
) -> (StatusCode, String, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache = response.headers()[header::CACHE_CONTROL]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, cache, serde_json::from_slice(&bytes).unwrap())
}

fn event(concept: &str, version: &str, event: &str) -> Value {
    json!({"concept": concept, "lesson_version": version, "event": event})
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn progress_records_keep_verified_concepts_complete_for_the_owner_only(pool: PgPool) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    seed_learning(&pool, &project).await;
    let uri = format!("/projects/{project}/progress");
    let paths_uri = format!("/projects/{project}/learning-paths");

    // react.effects was verified in v1; opening v2 keeps it complete and asks to re-verify.
    let (status, cache, body) = record_progress(
        &ok,
        &a,
        Some(ORIGIN),
        &uri,
        event("react.effects", "v2", "start"),
    )
    .await;
    assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-store"));
    let expected = json!({"concept": "react.effects", "stage": "learning", "version": "v2",
                          "last_verified": "v1", "needs_reverification": true});
    assert_eq!(body, expected);
    let (_, paths) = get(&ok, Some(&a), &paths_uri).await;
    let both = json!(["react.effects", "react.state"]);
    assert_eq!(paths["progress"]["completed_concepts"], both);
    assert_eq!(paths["progress"]["needs_reverification"], both);
    let practiced = event("react.effects", "v2", "practice");
    let (status, _, body) = record_progress(&ok, &a, Some(ORIGIN), &uri, practiced).await;
    assert_eq!(
        (status, &body["stage"]),
        (StatusCode::OK, &json!("practiced"))
    );

    // Refused without writing: other version, unknown concept, client verify, extra field.
    for refused in [
        event("react.state", "v1", "practice"),
        event("vue.refs", "v1", "start"),
        event("react.state", "v2", "verify"),
        json!({"concept": "react.state", "lesson_version": "v2", "event": "start", "x": 1}),
    ] {
        let (status, cache, body) = record_progress(&ok, &a, Some(ORIGIN), &uri, refused).await;
        assert_eq!(
            (status, cache.as_str()),
            (StatusCode::BAD_REQUEST, "no-store")
        );
        assert!(body.get("stage").is_none());
    }
    let start = event("react.state", "v3", "start");
    let wrong_origin = record_progress(&ok, &a, None, &uri, start.clone()).await;
    assert_eq!(wrong_origin.0, StatusCode::FORBIDDEN);
    let foreign = record_progress(&ok, &b, Some(ORIGIN), &uri, start).await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    let state: (String, String) =
        sqlx::query_as("SELECT stage, version FROM lesson_progress WHERE concept = 'react.state'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(state, ("learning".to_owned(), "v2".to_owned()));

    // Same errors as the paths read for a revoked or cleaning Project.
    for (lifecycle, expected) in [
        ("suspended", StatusCode::FORBIDDEN),
        ("deleting", StatusCode::SERVICE_UNAVAILABLE),
    ] {
        sqlx::query("UPDATE projects SET connection_state = $1, generation = generation + 1")
            .bind(lifecycle)
            .execute(&pool)
            .await
            .unwrap();
        let start = event("react.state", "v3", "start");
        let (status, _, body) = record_progress(&ok, &a, Some(ORIGIN), &uri, start).await;
        let (paths_status, read_body) = get(&ok, Some(&a), &paths_uri).await;
        assert_eq!((status, paths_status), (expected, expected), "{lifecycle}");
        assert_eq!(body["error"]["code"], read_body["error"]["code"]);
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn analysis_review_reads_for_the_owner_only(pool: PgPool) {
    use unfolding_adapters::analysis_snapshots::{NewCandidate, NewSnapshot, publish};
    use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/analysis-review");

    // No published snapshot yet: empty read, no write target.
    let (status, empty) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["snapshot_id"], Value::Null);
    assert_eq!(empty["candidates"], json!([]));

    let id = Uuid::parse_str(&project).unwrap();
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let snapshot = NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: "a".repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![NewCandidate {
            id: "f-login".into(),
            kind: CandidateKind::Feature,
            name: "Login".into(),
            evidence: EvidenceLevel::Partial,
            references: 3,
            detail: json!({}),
        }],
    };
    publish(&pool, owner, &snapshot, latest(&pool, owner, id).await)
        .await
        .unwrap();

    let hide = unfolding_domain::analysis::review::Override {
        target: "f-login".into(),
        seen_name: "Login".into(),
        decision: unfolding_domain::analysis::review::Decision::Hide,
    };
    assert!(
        unfolding_adapters::review_overrides::append(&pool, owner, id, &hide)
            .await
            .unwrap()
    );

    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["candidates"][0]["id"], "f-login");
    assert_eq!(body["candidates"][0]["evidence"], "partial");
    let saved = json!([{"targetId": "f-login", "seenName": "Login", "decision": {"kind": "hide"}}]);
    assert_eq!(body["overrides"], saved);
    assert_eq!(body["orphaned"], json!([]));

    // Another user: uniform not found. Nobody signed in: 401.
    assert_eq!(get(&ok, Some(&b), &uri).await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&ok, None, &uri).await.0, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn analysis_review_writes_overrides_for_the_owner_only(pool: PgPool) {
    use unfolding_adapters::analysis_snapshots::{NewCandidate, NewSnapshot, publish};
    use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/analysis-review/overrides");
    let id = Uuid::parse_str(&project).unwrap();
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let hide = json!({"targetId": "f-login", "seenName": "Login", "decision": {"kind": "hide"}});

    // No published snapshot: the target does not exist.
    let (status, cache, _) = record_progress(&ok, &a, Some(ORIGIN), &uri, hide.clone()).await;
    assert_eq!(
        (status, cache.as_str()),
        (StatusCode::BAD_REQUEST, "no-store")
    );

    let candidate = |id: &str| NewCandidate {
        id: id.into(),
        kind: CandidateKind::Feature,
        name: id.into(),
        evidence: EvidenceLevel::Direct,
        references: 1,
        detail: json!({}),
    };
    let snapshot = NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: "a".repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![candidate("f-login"), candidate("f-signin")],
    };
    publish(&pool, owner, &snapshot, latest(&pool, owner, id).await)
        .await
        .unwrap();

    let (status, cache, body) = record_progress(&ok, &a, Some(ORIGIN), &uri, hide.clone()).await;
    assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-store"));
    assert_eq!(body["overrides"], json!([hide]));
    assert_eq!(body["candidates"].as_array().unwrap().len(), 2);

    // Rejected: self merge, unknown field, empty text, hidden target of a merge.
    let bad = [
        json!({"targetId": "f-login", "seenName": "x", "decision": {"kind": "merge", "intoId": "f-login"}}),
        json!({"targetId": "f-login", "seenName": "x", "decision": {"kind": "hide"}, "extra": 1}),
        json!({"targetId": "f-login", "seenName": "x", "decision": {"kind": "rename", "name": " "}}),
        json!({"targetId": "f-signin", "seenName": "x", "decision": {"kind": "merge", "intoId": "f-login"}}),
    ];
    for value in bad {
        let (status, _, _) = record_progress(&ok, &a, Some(ORIGIN), &uri, value).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    // Origin and session are required; another user sees a uniform not found.
    let denied = record_progress(&ok, &a, None, &uri, hide.clone()).await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
    let other = record_progress(&ok, &b, Some(ORIGIN), &uri, hide).await;
    assert_eq!(other.0, StatusCode::NOT_FOUND);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM review_overrides")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

const FLOW_FEATURE: &str = "feature:00000000-0000-4000-8000-000000000001";
const DECLARED_FEATURE: &str = "feature:00000000-0000-4000-8000-000000000004";

/// Publishes one snapshot with a partial feature whose flow has a step, a gap and a step,
/// a technology, an insufficient feature and a feature with stored declaration evidence
/// (#272, #502 `detail.flow`). The first feature is an old row without `cites_declaration`
/// and `dropped`. Synthetic data only.
async fn seed_flow(pool: &PgPool, project: &str, sha: char) -> String {
    use unfolding_adapters::analysis_snapshots::{NewCandidate, NewSnapshot, Publish, publish};
    use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};
    let id = Uuid::parse_str(project).unwrap();
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let reference = |path: &str, from: u32, to: u32| json!({"path": path, "blob_sha": "b".repeat(40), "lines": [from, to]});
    let candidate = |id: &str, kind, evidence, detail| NewCandidate {
        id: id.into(),
        kind,
        name: "Order create".into(),
        evidence,
        references: 2,
        detail,
    };
    let flow = json!({
        "evidence": [reference("src/orders.ts", 1, 40)],
        "flow": [
            {"step": "validate request", "evidence": [reference("src/orders.ts", 12, 30)]},
            null,
            {"step": "save order", "evidence": [reference("src/db.ts", 3, 9)]},
        ],
    });
    let cited = |from: u32, declares: bool| {
        let mut found = reference("src/orders.ts", from, from + 5);
        found["cites_declaration"] = json!(declares);
        found
    };
    let declared = json!({
        "evidence": [cited(1, true)],
        "dropped": 2,
        "flow": [
            {"step": "validate request", "evidence": [cited(12, true), cited(20, true)]},
            {"step": "save order", "evidence": [cited(30, true), cited(40, false)]},
        ],
    });
    let snapshot = NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: sha.to_string().repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![
            candidate(
                DECLARED_FEATURE,
                CandidateKind::Feature,
                EvidenceLevel::Partial,
                declared,
            ),
            candidate(
                FLOW_FEATURE,
                CandidateKind::Feature,
                EvidenceLevel::Partial,
                flow,
            ),
            candidate(
                "technology:00000000-0000-4000-8000-000000000002",
                CandidateKind::Technology,
                EvidenceLevel::Direct,
                json!({"evidence": [], "usage": "HTTP server"}),
            ),
            candidate(
                "feature:00000000-0000-4000-8000-000000000003",
                CandidateKind::Feature,
                EvidenceLevel::Insufficient,
                json!({"evidence": [], "flow": []}),
            ),
        ],
    };
    let Publish::Published(snapshot_id) =
        publish(pool, owner, &snapshot, latest(pool, owner, id).await)
            .await
            .unwrap()
    else {
        panic!("publish fenced");
    };
    snapshot_id.to_string()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn feature_flow_reads_stored_declaration_evidence_and_dropped_refs(pool: PgPool) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/features/{DECLARED_FEATURE}/flow");
    seed_flow(&pool, &project, 'a').await;

    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    // One undeclared reference keeps the whole step inferred.
    let steps = &body["steps"];
    assert_eq!(steps[0]["evidence"], "confirmed");
    assert_eq!(steps[1]["evidence"], "inferred");
    assert_eq!(steps[1]["refs"][0]["cites_declaration"], true);
    assert_eq!(steps[1]["refs"][1]["cites_declaration"], false);
    // No gap, but dropped references alone make the coverage partial.
    let coverage = &body["coverage"];
    assert_eq!(coverage["state"], "partial");
    assert_eq!(coverage["omitted_steps"], 0);
    assert_eq!(coverage["dropped_refs"], 2);

    // Nothing dropped and no gap is complete; a value of the wrong type is an error.
    for (dropped, expected) in [
        (json!(0), StatusCode::OK),
        (json!("2"), StatusCode::INTERNAL_SERVER_ERROR),
    ] {
        sqlx::query(
            "UPDATE analysis_candidates SET detail = jsonb_set(detail, '{dropped}', $1::jsonb)
             WHERE candidate_id = $2",
        )
        .bind(dropped.to_string())
        .bind(DECLARED_FEATURE)
        .execute(&pool)
        .await
        .unwrap();
        let (status, body) = get(&ok, Some(&a), &uri).await;
        assert_eq!(status, expected);
        if status == StatusCode::OK {
            assert_eq!(body["coverage"]["state"], "complete");
        }
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn feature_flow_follows_the_contract_for_the_owner_only(pool: PgPool) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let base = format!("/projects/{project}/features");
    let uri = format!("{base}/{FLOW_FEATURE}/flow");

    // Never analyzed: the same 404 as an unknown feature.
    assert_eq!(get(&ok, Some(&a), &uri).await.0, StatusCode::NOT_FOUND);

    let first = seed_flow(&pool, &project, 'a').await;
    let response = ok
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::COOKIE, &a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    let sha = "a".repeat(40);
    let step = |order: u32, title: &str, path: &str, from: u32, to: u32| {
        let step_id = format!("{FLOW_FEATURE}/{order}");
        json!({
            "step_id": step_id, "order": order, "kind": "step",
            "title": title, "evidence": "inferred",
            "refs": [{"commit_sha": sha, "path": path, "blob_sha": "b".repeat(40),
                      "start_line": from, "end_line": to, "symbol": null,
                      "cites_declaration": false, "excerpt": null}],
            "target_id": step_id,
            "role": null, "does": null, "inputs": [], "outputs": [], "edge_in": null,
            "branches": [], "module": null, "async_before": null, "loop": null,
            "stop_after": null,
        })
    };
    let expected = json!({
        "contract_version": "code-flow/1",
        "project_id": project,
        "feature_id": FLOW_FEATURE,
        "snapshot": {"snapshot_id": first, "target_sha": sha, "branch": "main", "state": "current"},
        "feature": {"name": "Order create", "level": "partial"},
        "coverage": {"state": "partial", "omitted_steps": 1, "dropped_refs": 0,
                     "scope": "기능 매퍼 입력 한도 안의 파일"},
        "steps": [
            step(0, "validate request", "src/orders.ts", 12, 30),
            {"step_id": format!("{FLOW_FEATURE}/1"), "order": 1, "kind": "gap"},
            step(2, "save order", "src/db.ts", 3, 9),
        ],
    });
    assert_eq!(body, expected);
    // The colon may come percent-encoded.
    let encoded = uri.replace("feature:", "feature%3A");
    assert_eq!(
        get(&ok, Some(&a), &encoded).await,
        (StatusCode::OK, expected)
    );

    // Malformed, unknown, technology and insufficient ids: one 404 without flow fields.
    for feature in [
        "00000000-0000-4000-8000-000000000001",
        "feature:nope",
        "feature:00000000-0000-4000-8000-000000000009",
        "technology:00000000-0000-4000-8000-000000000002",
        "feature:00000000-0000-4000-8000-000000000003",
    ] {
        let (status, body) = get(&ok, Some(&a), &format!("{base}/{feature}/flow")).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (StatusCode::NOT_FOUND, &json!("not_found")),
            "{feature}"
        );
        assert!(body.get("steps").is_none());
    }
    // Query: unknown field or a bad snapshot id is 400; a snapshot of no use is 404.
    for query in ["?x=1", "?snapshot=nope"] {
        let bad = get(&ok, Some(&a), &format!("{uri}{query}")).await;
        assert_eq!(bad.0, StatusCode::BAD_REQUEST, "{query}");
    }
    let unknown = format!("{uri}?snapshot=00000000-0000-4000-8000-000000000009");
    assert_eq!(get(&ok, Some(&a), &unknown).await.0, StatusCode::NOT_FOUND);

    // A newer publication: the old snapshot is served as stale, the default follows the new one.
    let second = seed_flow(&pool, &project, 'c').await;
    let (_, old) = get(&ok, Some(&a), &format!("{uri}?snapshot={first}")).await;
    assert_eq!(
        (&old["snapshot"]["snapshot_id"], &old["snapshot"]["state"]),
        (&json!(first), &json!("stale"))
    );
    let (_, now) = get(&ok, Some(&a), &uri).await;
    assert_eq!(
        (&now["snapshot"]["snapshot_id"], &now["snapshot"]["state"]),
        (&json!(second), &json!("current"))
    );
    assert_eq!(now["steps"][0]["refs"][0]["commit_sha"], "c".repeat(40));

    // Another user: uniform 404. Nobody signed in: 401.
    let foreign = get(&ok, Some(&b), &uri).await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    assert!(foreign.1.get("steps").is_none());
    assert_eq!(get(&ok, None, &uri).await.0, StatusCode::UNAUTHORIZED);

    // A user access snapshot older than 5 minutes: 403 with no content.
    sqlx::query(
        "UPDATE github_integrations SET verified_at = now() - interval '6 minutes' WHERE id = $1",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("forbidden"))
    );
    assert!(body.get("steps").is_none());
}

async fn grant_user_consents(pool: &PgPool, integration: Uuid) {
    use unfolding_domain::consent::{Attestations, ConsentItem::*};
    let user: Uuid = sqlx::query_scalar("SELECT user_id FROM github_integrations WHERE id = $1")
        .bind(integration)
        .fetch_one(pool)
        .await
        .unwrap();
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(user, AiCode, "provider", 1, Attestations::BOTH)
        .await
        .unwrap();
}

async fn consent_call(
    app: &axum::Router,
    cookie: Option<&str>,
    origin: Option<&str>,
    project: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/projects/{project}/code-transfer-consent"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    if status.is_success() {
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn consent_rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM project_code_transfer_consents")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn code_transfer_consent_is_set_by_the_owner_and_needs_the_users_own_consent(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&app, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let grant = json!({"granted": true, "notice_version": 1});

    // Origin, session and body are checked first; a non-owner sees a uniform not found.
    assert_eq!(
        consent_call(&app, Some(&a), None, &project, grant.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        consent_call(&app, None, Some(ORIGIN), &project, grant.clone())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    for bad in [
        json!({"granted": true}),
        json!({"granted": true, "notice_version": 0}),
        json!({"granted": true, "notice_version": 1, "extra": 1}),
    ] {
        assert_eq!(
            consent_call(&app, Some(&a), Some(ORIGIN), &project, bad)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        consent_call(&app, Some(&b), Some(ORIGIN), &project, grant.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(consent_rows(&pool).await, 0);

    // Without the user's own AI-text consent a grant is refused with the stable code.
    let (status, body) = consent_call(&app, Some(&a), Some(ORIGIN), &project, grant.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "code_transfer_consent_required");
    assert_eq!(consent_rows(&pool).await, 0);

    grant_user_consents(&pool, a_id).await;
    let (status, _) = consent_call(&app, Some(&a), Some(ORIGIN), &project, grant).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(consent_rows(&pool).await, 1);

    // A withdrawal is always accepted and kept as history.
    let (status, _) = consent_call(
        &app,
        Some(&a),
        Some(ORIGIN),
        &project,
        json!({"granted": false, "notice_version": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(consent_rows(&pool).await, 2);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_project_can_be_created_with_the_consent_in_one_request(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1, 2], &[1]]).await;
    let with = |repo: i64| {
        let mut body: Value = serde_json::from_str(&request(a_id, repo, "main")).unwrap();
        body["code_transfer_consent"] = json!({"notice_version": 1});
        body.to_string()
    };

    // No user consent: the Project exists, the grant is refused, nothing is recorded.
    let (status, _, body) = post(&app, Some(&a), Some(ORIGIN), &with(1)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "code_transfer_consent_required");
    assert_eq!(count(&pool).await, (1, 1));
    assert_eq!(consent_rows(&pool).await, 0);

    // After the user consents, repeating the request returns the Project and records the grant.
    grant_user_consents(&pool, a_id).await;
    let (status, _, _) = post(&app, Some(&a), Some(ORIGIN), &with(1)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(consent_rows(&pool).await, 1);
    // A request without the field records nothing; a bad version is a 400.
    assert_eq!(
        create(&app, &a, a_id, 2, "main").await.0,
        StatusCode::CREATED
    );
    assert_eq!(consent_rows(&pool).await, 1);
    let mut bad: Value = serde_json::from_str(&request(a_id, 2, "main")).unwrap();
    bad["code_transfer_consent"] = json!({"notice_version": 0});
    assert_eq!(
        post(&app, Some(&a), Some(ORIGIN), &bad.to_string()).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_owner_reads_and_withdraws_the_consent_even_without_github(pool: PgPool) {
    let app_ok = app(&pool, "one").await;
    let down = app(&pool, "down").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&app_ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/code-transfer-consent");
    let view = |granted: bool, usable: bool| {
        let version = granted.then_some(2);
        json!({"granted": granted, "notice_version": version, "user_consent_usable": usable})
    };
    let set = |granted: bool| json!({"granted": granted, "notice_version": 2});

    assert_eq!(get(&down, None, &uri).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&down, Some(&b), &uri).await.0, StatusCode::NOT_FOUND);
    let malformed = "/projects/not-a-uuid/code-transfer-consent";
    let (status, _) = get(&down, Some(&a), malformed).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let none = (StatusCode::OK, view(false, false));
    assert_eq!(get(&down, Some(&a), &uri).await, none);

    grant_user_consents(&pool, a_id).await;
    // A grant still needs live repository access.
    let (status, _) = consent_call(&down, Some(&a), Some(ORIGIN), &project, set(true)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _) = consent_call(&app_ok, Some(&a), Some(ORIGIN), &project, set(true)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(get(&down, Some(&a), &uri).await.1, view(true, true));

    // Neither an outage nor a suspended Project blocks the withdrawal; another user cannot.
    sqlx::query("UPDATE projects SET connection_state = 'suspended', generation = generation + 1")
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = consent_call(&down, Some(&b), Some(ORIGIN), &project, set(false)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // A suspended Project takes no new grant.
    let (status, _) = consent_call(&app_ok, Some(&a), Some(ORIGIN), &project, set(true)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Without the user's own consent the grant stays recorded but reads as not usable.
    let user: Uuid = sqlx::query_scalar("SELECT owner_id FROM projects")
        .fetch_one(&pool)
        .await
        .unwrap();
    PgConsentStore::new(pool.clone())
        .withdraw(user, ConsentItem::AiCode)
        .await
        .unwrap();
    assert_eq!(get(&down, Some(&a), &uri).await.1, view(true, false));

    let (status, _) = consent_call(&down, Some(&a), Some(ORIGIN), &project, set(false)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(get(&down, Some(&a), &uri).await.1, view(false, false));

    // While the Project is being deleted neither call answers.
    sqlx::query("UPDATE projects SET connection_state = 'deleting', generation = generation + 1")
        .execute(&pool)
        .await
        .unwrap();
    let pending = json!("deletion_pending");
    let (status, body) = get(&down, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], pending);
    let (status, body) = consent_call(&down, Some(&a), Some(ORIGIN), &project, set(false)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], pending);
}

async fn delete_project(
    app: &axum::Router,
    cookie: Option<&str>,
    origin: Option<&str>,
    project: &str,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder()
        .method("DELETE")
        .uri(format!("/projects/{project}"));
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        cache,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_owner_starts_deletion_and_access_stops_at_once(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1, 2], &[1]]).await;
    let (_, first) = create(&app, &a, a_id, 1, "main").await;
    let (_, other) = create(&app, &a, a_id, 2, "main").await;
    let project = first["project_id"].as_str().unwrap().to_owned();
    let other = other["project_id"].as_str().unwrap().to_owned();
    let id = Uuid::parse_str(&project).unwrap();
    let job = |state: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO jobs (kind, project_id, state, lease_until)
                 VALUES ('analysis_initial', $1, $2, CASE WHEN $2 = 'running' THEN now() + interval '1 minute' END)",
            )
            .bind(id)
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    job("queued").await;
    job("running").await;

    // Origin and session first; another user and unknown ids look the same.
    assert_eq!(
        delete_project(&app, Some(&a), None, &project).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        delete_project(&app, None, Some(ORIGIN), &project).await.0,
        StatusCode::UNAUTHORIZED
    );
    let foreign = delete_project(&app, Some(&b), Some(ORIGIN), &project).await;
    let unknown = delete_project(&app, Some(&b), Some(ORIGIN), &Uuid::new_v4().to_string()).await;
    let malformed = delete_project(&app, Some(&a), Some(ORIGIN), "not-a-uuid").await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    let shape = |r: &(StatusCode, Option<String>, Value)| {
        (
            r.0,
            r.2["error"]["code"].clone(),
            r.2["error"]["message"].clone(),
        )
    };
    assert_eq!(shape(&unknown), shape(&foreign));
    assert_eq!(shape(&malformed), shape(&foreign));
    let state = |id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, i64)>(
                "SELECT connection_state, generation FROM projects WHERE id = $1",
            )
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(state(project.clone()).await, ("active".into(), 1));

    // The owner: 202 deleting, generation up, jobs stopped, reads refused with the pending code.
    let (status, cache, body) = delete_project(&app, Some(&a), Some(ORIGIN), &project).await;
    assert_eq!(
        (status, cache.as_deref(), &body),
        (
            StatusCode::ACCEPTED,
            Some("no-store"),
            &json!({"state": "deleting"})
        )
    );
    assert_eq!(state(project.clone()).await, ("deleting".into(), 2));
    let jobs: Vec<(String, bool)> = sqlx::query_as(
        "SELECT state, cancel_requested FROM jobs WHERE project_id = $1 ORDER BY state",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        jobs,
        vec![("cancelled".into(), true), ("running".into(), true)]
    );
    let (status, read) = get(&app, Some(&a), &format!("/projects/{project}")).await;
    assert_eq!(
        (status, &read["error"]["code"]),
        (StatusCode::SERVICE_UNAVAILABLE, &json!("deletion_pending"))
    );

    // Repeating is idempotent: same answer, no second generation bump.
    let again = delete_project(&app, Some(&a), Some(ORIGIN), &project).await;
    assert_eq!(
        (again.0, &again.2),
        (StatusCode::ACCEPTED, &json!({"state": "deleting"}))
    );
    assert_eq!(state(project.clone()).await, ("deleting".into(), 2));
    // The other Project is untouched.
    assert_eq!(state(other).await, ("active".into(), 1));

    // Once the sweep marks it deleted, the owner sees the same 404 as anyone.
    let (done, failed) = unfolding_adapters::project_deletion::sweep(&pool, 10)
        .await
        .unwrap();
    assert_eq!((done, failed), (1, 0));
    assert_eq!(state(project.clone()).await.0, "deleted");
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        unfolding_adapters::project_deletion::residual_rows(&mut conn, id)
            .await
            .unwrap(),
        0
    );
    let gone = delete_project(&app, Some(&a), Some(ORIGIN), &project).await;
    assert_eq!(shape(&gone), shape(&foreign));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_owner_who_lost_repository_access_can_still_delete(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), _] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&app, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    sqlx::query(DENY).bind(0_i64).execute(&pool).await.unwrap();
    sqlx::query("UPDATE projects SET connection_state = 'suspended', generation = generation + 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        delete_project(&app, Some(&a), Some(ORIGIN), &project)
            .await
            .0,
        StatusCode::ACCEPTED
    );
    let state: String = sqlx::query_scalar("SELECT connection_state FROM projects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(state, "deleting");
}

fn listed<'a>(body: &'a Value, project: &Value) -> Option<&'a Value> {
    body["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["project_id"] == project["project_id"])
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_list_holds_only_own_projects_and_no_metadata_of_blocked_ones(pool: PgPool) {
    let app = app(&pool, "one").await;
    let [(a, a_id), (b, b_id)] = fixture(&pool, [&[1, 2], &[1]]).await;
    let empty = json!({"projects": [], "truncated": false});
    assert_eq!(
        get(&app, Some(&a), "/projects").await,
        (StatusCode::OK, empty.clone())
    );
    let (_, first) = create(&app, &a, a_id, 1, "main").await;
    let (_, second) = create(&app, &a, a_id, 2, "main").await;
    let (_, foreign) = create(&app, &b, b_id, 1, "main").await;

    let (status, body) = get(&app, Some(&a), "/projects").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["projects"].as_array().unwrap().len(), 2);
    assert!(listed(&body, &foreign).is_none());
    assert_eq!(
        listed(&body, &first),
        Some(
            &json!({"project_id": first["project_id"], "access": "available",
            "repository_id": 1, "branch": "main", "generation": 1})
        )
    );
    assert_eq!(
        get(&app, None, "/projects").await.0,
        StatusCode::UNAUTHORIZED
    );

    // A stored repository denial blocks the first Project; its metadata leaves the list.
    sqlx::query(DENY).bind(1_i64).execute(&pool).await.unwrap();
    for (state, access) in [
        ("deleting", Some("deletion_pending")),
        ("suspended", Some("blocked")),
        ("deleted", None),
    ] {
        sqlx::query("UPDATE projects SET connection_state = $1, generation = generation + 1 WHERE repository_id = 2")
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        let body = get(&app, Some(&a), "/projects").await.1;
        assert_eq!(
            listed(&body, &first),
            Some(&json!({"project_id": first["project_id"], "access": "blocked"}))
        );
        assert_eq!(
            listed(&body, &second).map(|entry| entry["access"].clone()),
            access.map(|access| json!(access)),
            "{state}"
        );
        assert!(listed(&body, &second).is_none_or(|entry| entry.get("branch").is_none()));
    }

    // A stale user access snapshot blocks the list entry like the single read's 403.
    let (_, other) = get(&app, Some(&b), "/projects").await;
    assert_eq!(listed(&other, &foreign).unwrap()["access"], "blocked"); // repository 1 denied
    sqlx::query("UPDATE github_integrations SET verified_at = now() - interval '16 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(&pool)
        .await
        .unwrap();
    let body = get(&app, Some(&a), "/projects").await.1;
    assert_eq!(listed(&body, &first).unwrap()["access"], "blocked");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_overview_joins_candidates_and_paths_of_one_publication_for_the_owner_only(
    pool: PgPool,
) {
    let ok = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1], &[1]]).await;
    let (_, created) = create(&ok, &a, a_id, 1, "main").await;
    let project = created["project_id"].as_str().unwrap().to_owned();
    let uri = format!("/projects/{project}/overview");

    let (status, empty) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&empty["nodes"], &empty["edges"], &empty["coverage"]),
        (&json!([]), &json!([]), &Value::Null)
    );
    assert_eq!(empty["display_name"], Value::Null);

    seed_learning(&pool, &project).await;
    sqlx::query(
        "INSERT INTO analysis_candidates (snapshot_id, candidate_id, kind, name, evidence, \"references\")
         SELECT snapshot_id, c.id, c.kind, c.name, 'direct', 3 FROM analysis_publications,
         (VALUES ('login', 'feature', 'Login'), ('react', 'technology', 'React')) AS c(id, kind, name)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = get(&ok, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["coverage"], "partial");
    assert_eq!(body["contract_version"], 1);
    let nodes: Vec<(&str, &str)> = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["kind"].as_str().unwrap(), n["id"].as_str().unwrap()))
        .collect();
    assert_eq!(
        nodes,
        [
            ("feature", "login"),
            ("technology", "react"),
            ("module", "react.effects"),
            ("module", "react.state")
        ]
    );
    assert_eq!(body["nodes"][0]["name"], "Login");
    assert_eq!(body["nodes"][0]["references"], 3);
    assert_eq!(body["nodes"][2]["evidence"], "insufficient");
    assert!(
        body["edges"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["verified"] == false)
    );
    assert!(
        body["edges"]
            .as_array()
            .unwrap()
            .contains(&json!({"from": "react.state", "to": "react.effects",
                "relation": "prerequisite", "verified": false}))
    );
    // Evidence references and progress stay in their own contracts.
    let text = body.to_string();
    assert!(!text.contains("login.tsx") && !text.contains("completed"));

    let response = ok
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::COOKIE, &a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    // Another user and a signed-out caller get the same refusals as the other reads.
    let (status, foreign) = get(&ok, Some(&b), &uri).await;
    assert_eq!(
        (status, &foreign["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!("not_found"))
    );
    assert!(foreign.get("nodes").is_none());
    assert_eq!(get(&ok, None, &uri).await.0, StatusCode::UNAUTHORIZED);
    let bad = get(&ok, Some(&a), "/projects/not-a-uuid/overview").await;
    assert_eq!(bad.0, StatusCode::BAD_REQUEST);
}

/// #651: the name comes from GitHub's listing, is refreshed and backfilled by the overview's
/// own access check, and appears in no other response.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_overview_alone_returns_the_current_repository_name(pool: PgPool) {
    let named = app(&pool, "named").await;
    let renamed = app(&pool, "renamed").await;
    let bad_owner = app(&pool, "bad-owner").await;
    let ownerless = app(&pool, "one").await;
    let [(a, a_id), (b, _)] = fixture(&pool, [&[1, 2], &[1]]).await;

    let (status, created) = create(&named, &a, a_id, 1, "main").await;
    assert_eq!(status, StatusCode::CREATED);
    let single = format!("/projects/{}", created["project_id"].as_str().unwrap());
    let uri = format!("{single}/overview");
    let stored: String = sqlx::query_scalar("SELECT display_name FROM project_display_names")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "octo/first-name");
    for body in [
        created,
        get(&named, Some(&a), &single).await.1,
        get(&named, Some(&a), "/projects").await.1,
        get(&named, Some(&b), &uri).await.1,
    ] {
        assert!(!body.to_string().contains("first-name"));
    }

    // Without a usable name in the reply the stored one stays.
    for app in [&named, &ownerless, &bad_owner] {
        let (status, body) = get(app, Some(&a), &uri).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["display_name"], "octo/first-name");
    }
    let (_, body) = get(&renamed, Some(&a), &uri).await;
    assert_eq!(body["display_name"], "octo/second-name");

    // A Project created before names were stored gets one on its next overview read.
    sqlx::query("DELETE FROM project_display_names")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = get(&ownerless, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.get("display_name"), Some(&Value::Null));
    let (_, body) = get(&named, Some(&a), &uri).await;
    assert_eq!(body["display_name"], "octo/first-name");

    // An unusable name stores nothing and does not fail the creation.
    let (status, other) = create(&bad_owner, &a, a_id, 2, "main").await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!(
        "/projects/{}/overview",
        other["project_id"].as_str().unwrap()
    );
    let (status, body) = get(&bad_owner, Some(&a), &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.get("display_name"), Some(&Value::Null));
}
