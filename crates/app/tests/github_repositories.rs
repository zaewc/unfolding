//! Repository listing (#284) with the real router and database. GitHub is a local
//! synthetic fixture and the token port is fake; no live calls.

use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Uuid};
use tower::ServiceExt;
use unfolding_adapters::github_integrations::*;
use unfolding_adapters::github_repositories::Lister;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::github_repositories::{RepositoryState, routes};
use unfolding_app::http::router_with;
use unfolding_domain::github_integration::*;
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

const TOKEN: &str = "ghs_synthetic_secret";

struct Tokens(Result<(), TokenError>);

impl InstallationTokenProvider for Tokens {
    async fn installation_token(&self, id: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        assert_eq!(id, 20);
        self.0.map(|()| IssuedToken {
            token: InstallationToken::new(TOKEN),
            expires_at: SystemTime::now() + Duration::from_secs(600),
        })
    }
}

fn repo(id: i64) -> Value {
    json!({"id": id, "name": format!("synthetic-{id}"), "private": id == 2,
           "default_branch": "main", "full_name": "org/x", "owner": {}})
}

/// Installation repositories 1, 2, 3 on one page; `pages`: 100 per page, 250 in all.
async fn github(
    State(mode): State<&'static str>,
    Query(q): Query<Value>,
) -> (
    StatusCode,
    [(&'static str, &'static str); 1],
    axum::Json<Value>,
) {
    let page: i64 = q["page"].as_str().unwrap().parse().unwrap();
    let remaining = [(
        "x-ratelimit-remaining",
        if mode == "rate" { "0" } else { "9" },
    )];
    let items: Vec<Value> = match mode {
        "rate" | "gone" => return (StatusCode::FORBIDDEN, remaining, axum::Json(json!({}))),
        "down" => return (StatusCode::BAD_GATEWAY, remaining, axum::Json(json!({}))),
        "empty" => vec![],
        "pages" => ((page - 1) * 100 + 1..=(page * 100).min(250))
            .map(repo)
            .collect(),
        "full" => (1..=100).map(|i| repo((page - 1) * 100 + i)).collect(),
        _ => vec![repo(1), repo(2), repo(3)],
    };
    (
        StatusCode::OK,
        remaining,
        axum::Json(json!({"total_count": 3, "repositories": items})),
    )
}

async fn app(pool: &PgPool, tokens: Result<(), TokenError>, mode: &'static str) -> axum::Router {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = axum::Router::new().fallback(github).with_state(mode);
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    router_with(routes(RepositoryState {
        pool: pool.clone(),
        policy: Policy::default(),
        lister: Lister {
            pool: pool.clone(),
            tokens: Tokens(tokens),
            http: unfolding_adapters::github_oauth::http_client().unwrap(),
            api_base,
        },
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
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

/// (status, Retry-After, body); asserts the token never reaches a body.
async fn get(
    app: &axum::Router,
    cookie: Option<&str>,
    uri: &str,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, retry) = (
        response.status(),
        response.headers().get(header::RETRY_AFTER).cloned(),
    );
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains("budget_exceeded"));
    (
        status,
        retry.map(|v| v.to_str().unwrap().into()),
        serde_json::from_str(&text).unwrap(),
    )
}

/// (listed IDs, next_cursor, complete, stale) of a 200 page.
async fn page(
    app: &axum::Router,
    cookie: &str,
    id: Uuid,
    query: &str,
) -> (Vec<i64>, Value, bool, bool) {
    let (status, _, v) = get(
        app,
        Some(cookie),
        &format!("/integrations/github/{id}/repositories{query}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = v["repositories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap());
    (
        ids.collect(),
        v["next_cursor"].clone(),
        v["complete"] == true,
        v["stale"] == true,
    )
}

async fn status(app: &axum::Router, cookie: Option<&str>, id: &str, query: &str) -> StatusCode {
    get(
        app,
        cookie,
        &format!("/integrations/github/{id}/repositories{query}"),
    )
    .await
    .0
}

const DENY: &str = "INSERT INTO github_installation_denials
    (app_id, environment, installation_id, repository_id) VALUES (10, 'development', 20, $1)";

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn two_users_see_only_their_own_access_and_not_each_others_integration(pool: PgPool) {
    let app = app(&pool, Ok(()), "one").await;
    let [(a, a_id), (b, b_id)] = fixture(&pool, [&[1, 2], &[1]]).await;
    let uri = format!("/integrations/github/{a_id}/repositories");
    let (_, _, body) = get(&app, Some(&a), &uri).await;
    let item = |id: i64| json!({"id": id, "name": format!("synthetic-{id}"), "private": id == 2, "default_branch": "main"});
    assert_eq!(
        body,
        json!({"repositories": [item(1), item(2)], "next_cursor": null, "complete": true, "stale": false})
    );
    assert_eq!(page(&app, &b, b_id, "").await.0, [1]); // installation-only 3 hidden from both
    // Past the 15-minute window the user must re-authorize: 403, no repository names.
    sqlx::query(
        "UPDATE github_integrations SET verified_at = now() - interval '16 minutes' WHERE id = $1",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    let (late, _, late_body) = get(&app, Some(&a), &uri).await;
    assert_eq!(late, StatusCode::FORBIDDEN);
    assert!(!late_body.to_string().contains("synthetic"));
    sqlx::query("UPDATE github_integrations SET verified_at = now() WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    // Another user's Integration answers exactly like an unknown one.
    let (other, _, mut other_body) = get(&app, Some(&b), &uri).await;
    let unknown = format!("/integrations/github/{}/repositories", Uuid::new_v4());
    let (missing, _, mut missing_body) = get(&app, Some(&b), &unknown).await;
    other_body["error"]["request_id"] = Value::Null;
    missing_body["error"]["request_id"] = Value::Null;
    assert_eq!((other, other_body), (StatusCode::NOT_FOUND, missing_body));
    assert_eq!(missing, StatusCode::NOT_FOUND);
    // A removed repository disappears at once; an installation denial blocks the listing.
    sqlx::query(DENY).bind(2_i64).execute(&pool).await.unwrap();
    assert_eq!(page(&app, &a, a_id, "").await.0, [1]);
    sqlx::query(DENY).bind(0_i64).execute(&pool).await.unwrap();
    let a_id = a_id.to_string();
    assert_eq!(
        status(&app, Some(&a), &a_id, "").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status(&app, None, &a_id, "").await,
        StatusCode::UNAUTHORIZED
    );
    for (id, query) in [
        (a_id.as_str(), "?cursor=0"),
        (&a_id, "?cursor=11"),
        (&a_id, "?cursor=+2"),
        ("nope", ""),
    ] {
        assert_eq!(
            status(&app, Some(&a), id, query).await,
            StatusCode::BAD_REQUEST
        );
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn pages_empty_and_capped_lists_never_claim_completeness_falsely(pool: PgPool) {
    let [(a, id), _] = fixture(&pool, [&(1..=300).collect::<Vec<_>>(), &[]]).await;
    let pages = app(&pool, Ok(()), "pages").await;
    let first = page(&pages, &a, id, "").await;
    assert_eq!((first.0.len(), first.1, first.2), (100, json!("2"), false));
    let last = page(&pages, &a, id, "?cursor=3").await;
    assert_eq!(last, ((201..=250).collect(), Value::Null, true, false));
    let empty = app(&pool, Ok(()), "empty").await;
    assert_eq!(
        page(&empty, &a, id, "").await,
        (vec![], Value::Null, true, false)
    );
    // Page 10 still full: the cap is reached, so no cursor and not complete.
    let full = app(&pool, Ok(()), "full").await;
    assert_eq!(page(&full, &a, id, "?cursor=10").await.1, Value::Null);
    assert!(!page(&full, &a, id, "?cursor=10").await.2);
    // Verified before #284 (no snapshot): fails closed like an expired check.
    sqlx::query("UPDATE github_integrations SET accessible_repository_ids = NULL WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        status(&pages, Some(&a), &id.to_string(), "").await,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn revoked_provider_errors_and_rate_limits_are_distinct(pool: PgPool) {
    let [(a, id), _] = fixture(&pool, [&[1], &[1]]).await;
    let (forbidden, unavailable) = (StatusCode::FORBIDDEN, StatusCode::SERVICE_UNAVAILABLE);
    for (tokens, mode, expected, retry) in [
        (
            Err(TokenError::InstallationNotFound),
            "one",
            forbidden,
            None,
        ),
        (Ok(()), "gone", forbidden, None),
        (Err(TokenError::Unavailable), "one", unavailable, None),
        (
            Err(TokenError::RateLimited),
            "one",
            unavailable,
            Some("60".to_owned()),
        ),
        (Ok(()), "down", unavailable, None),
        (Ok(()), "rate", unavailable, Some("60".to_owned())),
    ] {
        let uri = format!("/integrations/github/{id}/repositories");
        let (got, got_retry, _) = get(&app(&pool, tokens, mode).await, Some(&a), &uri).await;
        assert_eq!((got, got_retry), (expected, retry), "{mode}");
    }
}
