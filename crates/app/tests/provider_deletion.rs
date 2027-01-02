//! Operator and user routes for AI provider deletion requests with the real router and database (#587).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::types::Uuid;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::http::router_with;
use unfolding_app::provider_deletion::{ProviderDeletionState, UserState, routes, user_routes};

const OPERATOR: i64 = 1001;
const ORIGIN: &str = "http://127.0.0.1:3000";
const BASE: &str = "/operator/ai-provider-deletions";

fn app_without_peer(pool: &PgPool) -> axum::Router {
    router_with(routes(ProviderDeletionState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: ORIGIN.into(),
        operators: vec![OPERATOR],
    }))
}

/// Only the user route, as on a server without operators.
fn user_app(pool: &PgPool) -> axum::Router {
    router_with(user_routes(UserState {
        pool: pool.clone(),
        policy: Policy::default(),
    }))
}

async fn mine(app: &axum::Router, cookie: &str) -> (StatusCode, Value) {
    let request = Request::get("/me/ai-provider-deletions").header(header::COOKIE, cookie);
    send(app, request.body(Body::empty()).unwrap()).await
}

/// The router as the server runs it: every request has a peer address.
fn app(pool: &PgPool) -> axum::Router {
    let address = std::net::SocketAddr::from(([192, 0, 2, 7], 443));
    app_without_peer(pool).layer(axum::Extension(axum::extract::ConnectInfo(address)))
}

async fn signed_in(pool: &PgPool, github_user_id: i64) -> (Uuid, String) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO github_identities (github_user_id, user_id, login) VALUES ($1, $2, 'u')",
    )
    .bind(github_user_id)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    (user, format!("unfolding_session={}", issued.token))
}

async fn send(app: &axum::Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn list(app: &axum::Router, status: &str, cookie: &str) -> (StatusCode, Value) {
    let request = Request::get(format!("{BASE}?status={status}")).header(header::COOKIE, cookie);
    send(app, request.body(Body::empty()).unwrap()).await
}

async fn post(
    app: &axum::Router,
    path: &str,
    cookie: &str,
    origin: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::post(format!("{BASE}/{path}"))
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, origin)
        .header(header::CONTENT_TYPE, "application/json");
    let body = body.map_or(Body::empty(), |b| Body::from(b.to_string()));
    send(app, request.body(body).unwrap()).await
}

fn outcome(code: &str) -> Option<Value> {
    Some(json!({ "outcome": code }))
}

/// A pending item of `user` covering one call at 01:00:00.5 on 2026-12-01.
async fn item(pool: &PgPool, user: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ai_provider_deletion_requests
             (user_id, account, service, first_call_at, last_call_at, call_count, triggers)
         VALUES ($1, 'acc', 'chat', '2026-12-01T01:00:00.5Z', '2026-12-01T01:00:00.5Z', 1,
                 '{ai_code_withdrawn}') RETURNING id",
    )
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn call(pool: &PgPool, user: Uuid, account: &str, started_at: &str) {
    sqlx::query(
        "INSERT INTO ai_usage (account, service, call_id, job_id, model, state, micro_credits,
             settled_at, started_at, user_id)
         VALUES ($1, 'chat', gen_random_uuid()::text, 'j', 'm', 'confirmed', 1, now(),
             $2::text::timestamptz, $3)",
    )
    .bind(account)
    .bind(started_at)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

async fn status_of(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM ai_provider_deletion_requests WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// (operator, source, action, subjects) of every access record, oldest first.
async fn records(pool: &PgPool) -> Vec<(i64, String, String, Vec<Uuid>)> {
    sqlx::query_as(
        "SELECT operator_github_user_id, host(source_address), action, subject_user_ids
           FROM operator_access_records ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn others_get_404_and_writes_need_the_web_origin(pool: PgPool) {
    let app = app(&pool);
    let (user, other) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    let id = item(&pool, user).await;
    let (requested, resolved) = (format!("{id}/requested"), format!("{id}/resolved"));

    for cookie in ["", other.as_str()] {
        assert_eq!(list(&app, "pending", cookie).await.0, StatusCode::NOT_FOUND);
        for origin in [ORIGIN, "https://evil.example"] {
            let (status, _) = post(&app, &requested, cookie, origin, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            let (status, _) = post(&app, &resolved, cookie, origin, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
    }
    let (status, _) = post(&app, &requested, &operator, "https://evil.example", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let body = outcome("provider_confirmed");
    let (status, _) = post(&app, &resolved, &operator, "https://evil.example", body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = list(&app, "open", &operator).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    for missing in [
        "not-a-uuid/requested".into(),
        format!("{}/requested", Uuid::nil()),
    ] {
        let (status, _) = post(&app, &missing, &operator, ORIGIN, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    assert_eq!(status_of(&pool, id).await, "pending");
    assert_eq!(records(&pool).await, [], "nothing was read or changed");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_item_is_requested_with_the_latest_period_then_resolved(pool: PgPool) {
    let app = app(&pool);
    let (user, _) = signed_in(&pool, 2002).await;
    let (other_user, _) = signed_in(&pool, 3003).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    let id = item(&pool, user).await;

    let (status, body) = list(&app, "pending", &operator).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["more"], false);
    let created_at = body["requests"][0]["created_at"].clone();
    let expected = json!({
        "id": id.to_string(), "account": "acc", "service": "chat",
        "first_call_at": "2026-12-01T01:00:00.500000Z",
        "last_call_at": "2026-12-01T01:00:00.500000Z",
        "call_count": 1, "status": "pending", "outcome": null, "created_at": created_at,
        "requested_at": null, "resolved_at": null, "overdue": false,
    });
    assert_eq!(body["requests"], json!([expected]), "no user id");

    // Calls recorded after the item: the user's own widen it, others' do not.
    call(&pool, user, "acc", "2026-12-01T01:00:00.5Z").await;
    call(&pool, user, "acc", "2026-12-02T01:00:00Z").await;
    call(&pool, user, "else", "2026-12-03T01:00:00Z").await;
    call(&pool, other_user, "acc", "2026-12-04T01:00:00Z").await;
    let resolved = format!("{id}/resolved");
    let confirmed = || outcome("provider_confirmed");
    let (status, _) = post(&app, &resolved, &operator, ORIGIN, confirmed()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not requested yet");

    let requested = format!("{id}/requested");
    let (status, asked) = post(&app, &requested, &operator, ORIGIN, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(asked["status"], "requested");
    assert_eq!(asked["first_call_at"], "2026-12-01T01:00:00.500000Z");
    assert_eq!(asked["last_call_at"], "2026-12-02T01:00:00.000000Z");
    assert_eq!(asked["call_count"], 2);
    // Asked once: a later call does not change it, and a repeat answers the same.
    call(&pool, user, "acc", "2026-12-05T01:00:00Z").await;
    let again = post(&app, &requested, &operator, ORIGIN, None).await;
    assert_eq!(again, (StatusCode::OK, asked));

    for bad in [
        None,
        outcome("done"),
        Some(json!({"outcome": "provider_refused", "note": "x"})),
    ] {
        let (status, _) = post(&app, &resolved, &operator, ORIGIN, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, done) = post(&app, &resolved, &operator, ORIGIN, confirmed()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&done["status"], &done["outcome"]),
        (&json!("completed"), &json!("provider_confirmed"))
    );
    let again = post(&app, &resolved, &operator, ORIGIN, confirmed()).await;
    assert_eq!(again, (StatusCode::OK, done));
    // The result is final.
    let refused = outcome("provider_refused");
    let (status, _) = post(&app, &resolved, &operator, ORIGIN, refused).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post(&app, &requested, &operator, ORIGIN, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(status_of(&pool, id).await, "completed");

    // Every answer with data is recorded, with whose data it was.
    let row = |step: &str| {
        let action = format!("ai_provider_deletion.{step}");
        (OPERATOR, "192.0.2.7".to_owned(), action, vec![user])
    };
    let expected = ["list", "requested", "requested", "resolved", "resolved"].map(row);
    assert_eq!(records(&pool).await, expected);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn refusals_and_items_of_deleted_accounts_can_be_recorded(pool: PgPool) {
    let app = app(&pool);
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    for (github_id, code) in [
        (2002, "provider_unidentifiable"),
        (3003, "provider_refused"),
    ] {
        let (user, _) = signed_in(&pool, github_id).await;
        let id = item(&pool, user).await;
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        // The period copied before the deletion is what is left, and it stays.
        let (status, asked) = post(&app, &format!("{id}/requested"), &operator, ORIGIN, None).await;
        assert_eq!((status, &asked["call_count"]), (StatusCode::OK, &json!(1)));
        let path = format!("{id}/resolved");
        let (status, done) = post(&app, &path, &operator, ORIGIN, outcome(code)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (&done["status"], &done["outcome"]),
            (&json!("refused"), &json!(code))
        );
    }
    let records = records(&pool).await;
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(|r| r.3.is_empty()));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn calls_purged_from_usage_still_count_when_a_later_call_is_added(pool: PgPool) {
    let app = app(&pool);
    let (user, _) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    // The item's own call is no longer in `ai_usage`.
    let id = item(&pool, user).await;
    call(&pool, user, "acc", "2026-12-02T01:00:00Z").await;
    let (status, asked) = post(&app, &format!("{id}/requested"), &operator, ORIGIN, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(asked["first_call_at"], "2026-12-01T01:00:00.500000Z");
    assert_eq!(asked["last_call_at"], "2026-12-02T01:00:00.000000Z");
    assert_eq!(asked["call_count"], 2);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn thirty_days_only_mark_an_item_and_long_lists_say_so(pool: PgPool) {
    let app = app(&pool);
    let (user, _) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    sqlx::query(
        "INSERT INTO ai_provider_deletion_requests (user_id, account, service, first_call_at,
             last_call_at, call_count, triggers, status, created_at, requested_at)
         SELECT $1, 'acc', 'chat', now(), now(), 1, '{project_deleted}', 'requested',
                now() - make_interval(days => 40, secs => -n),
                now() - make_interval(days => CASE n WHEN 1 THEN 30 ELSE 29 END)
         FROM generate_series(1, 201) n",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = list(&app, "requested", &operator).await;
    assert_eq!(status, StatusCode::OK);
    let items = body["requests"].as_array().unwrap();
    assert_eq!((items.len(), &body["more"]), (200, &json!(true)));
    assert_eq!(items[0]["overdue"], true, "oldest first");
    assert_eq!(items[0]["status"], "requested");
    assert!(items[1..].iter().all(|i| i["overdue"] == false));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn without_an_access_record_nothing_is_answered_or_changed(pool: PgPool) {
    let (user, _) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    let id = item(&pool, user).await;
    let requested = format!("{id}/requested");
    let check = async |app: axum::Router| {
        let (status, body) = list(&app, "pending", &operator).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(body.get("requests").is_none());
        let (status, _) = post(&app, &requested, &operator, ORIGIN, None).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(status_of(&pool, id).await, "pending");
    };
    check(app_without_peer(&pool)).await;
    sqlx::query("ALTER TABLE operator_access_records ADD CHECK (id < 0) NOT VALID")
        .execute(&pool)
        .await
        .unwrap();
    check(app(&pool)).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_user_follows_their_own_request_to_its_result(pool: PgPool) {
    let (operators, users) = (app(&pool), user_app(&pool));
    let (user, cookie) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    assert_eq!(
        mine(&users, &cookie).await,
        (StatusCode::OK, json!({ "requests": [] }))
    );

    let id = item(&pool, user).await;
    let (status, body) = mine(&users, &cookie).await;
    assert_eq!(status, StatusCode::OK);
    let created_at = body["requests"][0]["created_at"].clone();
    assert!(created_at.is_string());
    // Exactly these fields: no account, service, period, count or trigger.
    let pending = json!({
        "id": id.to_string(), "status": "pending", "outcome": null,
        "created_at": created_at, "requested_at": null, "resolved_at": null,
    });
    assert_eq!(body, json!({ "requests": [pending] }));

    post(
        &operators,
        &format!("{id}/requested"),
        &operator,
        ORIGIN,
        None,
    )
    .await;
    let (_, body) = mine(&users, &cookie).await;
    let asked = &body["requests"][0];
    assert_eq!(asked["status"], "requested");
    assert!(asked["requested_at"].is_string() && asked["resolved_at"].is_null());

    let refused = outcome("provider_unidentifiable");
    post(
        &operators,
        &format!("{id}/resolved"),
        &operator,
        ORIGIN,
        refused,
    )
    .await;
    let (_, body) = mine(&users, &cookie).await;
    let done = &body["requests"][0];
    assert_eq!(
        (&done["status"], &done["outcome"]),
        (&json!("refused"), &json!("provider_unidentifiable"))
    );
    assert!(done["resolved_at"].is_string());

    // A later request comes first.
    sqlx::query(
        "INSERT INTO ai_provider_deletion_requests (user_id, account, service, first_call_at,
             last_call_at, call_count, triggers, created_at)
         VALUES ($1, 'acc', 'chat', now(), now(), 1, '{project_deleted}',
                 now() + interval '1 hour')",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let (_, body) = mine(&users, &cookie).await;
    let statuses: Vec<_> = body["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["pending", "refused"]);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_user_never_sees_requests_of_others_or_of_deleted_accounts(pool: PgPool) {
    let app = user_app(&pool);
    let (a, a_cookie) = signed_in(&pool, 2002).await;
    let (b, b_cookie) = signed_in(&pool, 3003).await;
    let (gone, gone_cookie) = signed_in(&pool, 4004).await;
    let a_item = item(&pool, a).await;
    let b_item = item(&pool, b).await;
    item(&pool, gone).await;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

    for (cookie, own) in [(&a_cookie, a_item), (&b_cookie, b_item)] {
        let (status, body) = mine(&app, cookie).await;
        assert_eq!(status, StatusCode::OK);
        let items = body["requests"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], own.to_string());
    }
    for cookie in ["", "unfolding_session=nope", gone_cookie.as_str()] {
        let (status, body) = mine(&app, cookie).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.get("requests").is_none());
    }
}
