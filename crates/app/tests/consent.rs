//! Consent endpoints with the real router and database.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::consent::{ConsentState, Gate, routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";

fn app(pool: &PgPool, external_ai_enabled: bool) -> axum::Router {
    app_with(pool, external_ai_enabled, true)
}

fn app_with(
    pool: &PgPool,
    external_ai_enabled: bool,
    external_image_enabled: bool,
) -> axum::Router {
    router_with(routes(ConsentState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Gate {
            external_ai_enabled,
            external_image_enabled,
        },
    }))
}

/// A user plus a session cookie for them.
async fn signed_in(pool: &PgPool) -> String {
    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    format!("unfolding_session={}", issued.token)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let body = match body {
        Some(value) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn grant_body() -> Value {
    json!({
        "scope": "kr.v1",
        "notice_version": 1,
        "third_party_attested": true,
        "age_14_plus_confirmed": true
    })
}

fn item<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["item"] == name)
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn requires_a_session_and_the_web_origin(pool: PgPool) {
    let app = app(&pool, false);
    let cookie = signed_in(&pool).await;
    let (status, _) = call(&app, "GET", "/consents", None, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        "POST",
        "/consents/storage/grant",
        None,
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for origin in [None, Some("https://evil.example")] {
        let (status, _) = call(
            &app,
            "POST",
            "/consents/storage/grant",
            Some(&cookie),
            origin,
            Some(grant_body()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(
            &app,
            "POST",
            "/consents/storage/withdraw",
            Some(&cookie),
            origin,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (_, view) = call(&app, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(item(&view, "storage")["granted"], false);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn grant_read_and_withdraw_round_trip(pool: PgPool) {
    let app = app(&pool, false);
    let cookie = signed_in(&pool).await;
    let (status, view) = call(&app, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["generation"], 0);
    assert!(
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["usable"] == false)
    );

    let (status, view) = call(
        &app,
        "POST",
        "/consents/storage/grant",
        Some(&cookie),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item(&view, "storage")["granted"], true);
    assert_eq!(item(&view, "storage")["usable"], true);
    assert_eq!(item(&view, "storage")["consent_revision"], 1);

    let (status, view) = call(
        &app,
        "POST",
        "/consents/storage/withdraw",
        Some(&cookie),
        Some(WEB),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["generation"], 1);
    assert_eq!(item(&view, "storage")["usable"], false);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn external_ai_grants_are_refused_while_the_gate_is_off(pool: PgPool) {
    let cookie = signed_in(&pool).await;
    let closed = app(&pool, false);
    for name in ["storage", "analysis"] {
        let uri = format!("/consents/{name}/grant");
        let (status, _) = call(
            &closed,
            "POST",
            &uri,
            Some(&cookie),
            Some(WEB),
            Some(grant_body()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    for name in ["ai_text", "ai_image", "ai_code"] {
        let uri = format!("/consents/{name}/grant");
        let (status, _) = call(
            &closed,
            "POST",
            &uri,
            Some(&cookie),
            Some(WEB),
            Some(grant_body()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let open = app(&pool, true);
    let (status, view) = call(
        &open,
        "POST",
        "/consents/ai_text/grant",
        Some(&cookie),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item(&view, "ai_text")["usable"], true);
    // The same record is not usable once the flag is off again.
    let (_, view) = call(&closed, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(item(&view, "ai_text")["granted"], true);
    assert_eq!(item(&view, "ai_text")["usable"], false);
    // `available` is the switch alone: it tells "not yet" from "not consented".
    for (name, open_now) in [("storage", true), ("ai_text", false), ("ai_code", false)] {
        assert_eq!(item(&view, name)["available"], open_now, "{name}");
    }
    let (_, view) = call(&open, "GET", "/consents", Some(&cookie), None, None).await;
    let code = item(&view, "ai_code");
    assert_eq!(
        (&code["available"], &code["usable"]),
        (&json!(true), &json!(false))
    );

    // A closed switch refuses new consents only; withdrawing still works.
    let uri = "/consents/ai_text/withdraw";
    let (status, view) = call(&closed, "POST", uri, Some(&cookie), Some(WEB), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item(&view, "ai_text")["granted"], false);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn bad_input_is_rejected_with_the_error_envelope(pool: PgPool) {
    let app = app(&pool, true);
    let cookie = signed_in(&pool).await;
    let post = |uri: &'static str, body: Option<Value>| {
        let (app, cookie) = (app.clone(), cookie.clone());
        async move { call(&app, "POST", uri, Some(&cookie), Some(WEB), body).await }
    };
    let (status, _) = post("/consents/nope/grant", Some(grant_body())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = post("/consents/nope/withdraw", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, error) = post("/consents/analysis/grant", Some(grant_body())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["code"], "invalid_request");
    let (status, _) = post(
        "/consents/storage/grant",
        Some(json!({ "scope": "has space", "notice_version": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post(
        "/consents/storage/grant",
        Some(json!({ "scope": "ok", "notice_version": 1, "text": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post("/consents/storage/grant", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn one_user_cannot_read_or_change_another(pool: PgPool) {
    let app = app(&pool, false);
    let (a, b) = (signed_in(&pool).await, signed_in(&pool).await);
    call(
        &app,
        "POST",
        "/consents/storage/grant",
        Some(&a),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    let (_, view_b) = call(&app, "GET", "/consents", Some(&b), None, None).await;
    assert_eq!(item(&view_b, "storage")["granted"], false);
    // B's withdrawal and grant act on B only.
    call(
        &app,
        "POST",
        "/consents/storage/withdraw",
        Some(&b),
        Some(WEB),
        None,
    )
    .await;
    let (_, view_a) = call(&app, "GET", "/consents", Some(&a), None, None).await;
    assert_eq!(item(&view_a, "storage")["granted"], true);
    assert_eq!(view_a["generation"], 0);
    // A user id in the URL or body is not accepted.
    let (status, _) = call(&app, "GET", "/consents/someone-else", Some(&b), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn storage_grant_needs_both_attestations_with_a_stable_code(pool: PgPool) {
    let app = app(&pool, false);
    let cookie = signed_in(&pool).await;
    let attempt = |extra: Value| {
        let (app, cookie) = (app.clone(), cookie.clone());
        async move {
            let mut body = json!({ "scope": "kr.v1", "notice_version": 1 });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            call(
                &app,
                "POST",
                "/consents/storage/grant",
                Some(&cookie),
                Some(WEB),
                Some(body),
            )
            .await
        }
    };
    for extra in [
        json!({}),
        json!({ "third_party_attested": true }),
        json!({ "age_14_plus_confirmed": true }),
        json!({ "third_party_attested": true, "age_14_plus_confirmed": false }),
        json!({ "third_party_attested": false, "age_14_plus_confirmed": true }),
    ] {
        let (status, error) = attempt(extra).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["error"]["code"], "attestation_required");
    }
    // Unknown fields are still rejected; a birth date or age is not accepted.
    for field in ["birth_date", "age", "text"] {
        let (status, error) = attempt(json!({
            "third_party_attested": true,
            "age_14_plus_confirmed": true,
            field: "x"
        }))
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["error"]["code"], "invalid_request");
    }
    let (_, view) = call(&app, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(item(&view, "storage")["granted"], false);
    assert_eq!(item(&view, "storage")["third_party_attested"], false);

    let (status, view) = attempt(json!({
        "third_party_attested": true,
        "age_14_plus_confirmed": true
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    let storage = item(&view, "storage");
    assert_eq!(storage["third_party_attested"], true);
    assert_eq!(storage["age_14_plus_confirmed"], Value::Null);
    assert_eq!(storage["age_14_plus_attested"], true);
    // Booleans only: no timestamps or age data in the view.
    let text = view.to_string();
    assert!(!text.contains("_at\"") && !text.contains("birth"));
    // Other items carry no attestation fields.
    assert_eq!(item(&view, "analysis")["third_party_attested"], Value::Null);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn old_storage_rows_show_no_attestation_and_attestations_are_per_user(pool: PgPool) {
    let app = app(&pool, false);
    let (a, b) = (signed_in(&pool).await, signed_in(&pool).await);
    // Both users hold an old-style storage row; only A re-grants with attestations.
    sqlx::query(
        "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope)
         SELECT id, 'storage', 'granted', 1, 1, 'kr.v1' FROM users",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, view) = call(&app, "GET", "/consents", Some(&a), None, None).await;
    assert_eq!(item(&view, "storage")["granted"], true);
    assert_eq!(item(&view, "storage")["third_party_attested"], false);
    assert_eq!(item(&view, "storage")["age_14_plus_attested"], false);
    let (status, view) = call(
        &app,
        "POST",
        "/consents/storage/grant",
        Some(&a),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item(&view, "storage")["consent_revision"], 1);
    assert_eq!(item(&view, "storage")["third_party_attested"], true);
    let (_, view_b) = call(&app, "GET", "/consents", Some(&b), None, None).await;
    assert_eq!(item(&view_b, "storage")["third_party_attested"], false);
    assert_eq!(item(&view_b, "storage")["age_14_plus_attested"], false);
    // Withdrawal clears the shown attestations for A only.
    call(
        &app,
        "POST",
        "/consents/storage/withdraw",
        Some(&a),
        Some(WEB),
        None,
    )
    .await;
    let (_, view) = call(&app, "GET", "/consents", Some(&a), None, None).await;
    assert_eq!(item(&view, "storage")["third_party_attested"], false);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn image_grants_need_their_own_switch(pool: PgPool) {
    let cookie = signed_in(&pool).await;
    let text_only = app_with(&pool, true, false);
    for name in ["storage", "analysis", "ai_text"] {
        let uri = format!("/consents/{name}/grant");
        let (status, _) = call(
            &text_only,
            "POST",
            &uri,
            Some(&cookie),
            Some(WEB),
            Some(grant_body()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{name}");
    }
    let (status, _) = call(
        &text_only,
        "POST",
        "/consents/ai_image/grant",
        Some(&cookie),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, view) = call(&text_only, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(item(&view, "ai_text")["usable"], true);
    assert_eq!(item(&view, "ai_image")["granted"], false);
    // With both switches on the image item can be granted and used.
    let both = app_with(&pool, true, true);
    let (status, view) = call(
        &both,
        "POST",
        "/consents/ai_image/grant",
        Some(&cookie),
        Some(WEB),
        Some(grant_body()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item(&view, "ai_image")["usable"], true);
    // The image record is not usable once only its own switch goes off.
    let (_, view) = call(&text_only, "GET", "/consents", Some(&cookie), None, None).await;
    assert_eq!(item(&view, "ai_image")["granted"], true);
    assert_eq!(item(&view, "ai_image")["usable"], false);
    assert_eq!(item(&view, "ai_text")["usable"], true);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn code_transfer_needs_only_the_age_confirmation(pool: PgPool) {
    let cookie = signed_in(&pool).await;
    let app = app(&pool, true);
    let grant = |body| {
        let uri = "/consents/ai_code/grant";
        call(&app, "POST", uri, Some(&cookie), Some(WEB), Some(body))
    };
    let (status, error) = grant(json!({ "scope": "p", "notice_version": 1 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["code"], "attestation_required");
    let body = json!({ "scope": "p", "notice_version": 1, "age_14_plus_confirmed": true });
    let (status, view) = grant(body).await;
    assert_eq!(status, StatusCode::OK);
    let code = item(&view, "ai_code");
    assert_eq!(
        (&code["usable"], &code["age_14_plus_attested"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(code["third_party_attested"], Value::Null);
    assert_eq!(item(&view, "storage")["granted"], false);
}
