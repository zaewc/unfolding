//! The GitHub client against a local fake GitHub: exact request shape, GitHub's
//! 200-with-error replies, and that secrets and tokens stay out of errors.

use std::collections::HashMap;
use std::net::SocketAddr;

use axum::extract::Form;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use unfolding_adapters::github_oauth::{
    Endpoints, Error, GithubUser, OAuthApp, exchange_code, fetch_user, http_client,
};

async fn token(Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<Value>) {
    let ok = form.get("client_id").map(String::as_str) == Some("Iv1.test")
        && form.get("client_secret").map(String::as_str) == Some("s3cret")
        && form.get("redirect_uri").map(String::as_str) == Some("http://127.0.0.1:3001/cb");
    match (ok, form.get("code").map(String::as_str)) {
        (true, Some("good")) => (StatusCode::OK, Json(json!({ "access_token": "ghu_token" }))),
        (true, Some("empty")) => (StatusCode::OK, Json(json!({ "access_token": "" }))),
        (true, Some("boom")) => (StatusCode::BAD_GATEWAY, Json(json!({}))),
        // GitHub reports a bad or reused code as 200 with an error name.
        _ => (
            StatusCode::OK,
            Json(
                json!({ "error": "bad_verification_code", "error_description": "leaky ghu_token s3cret" }),
            ),
        ),
    }
}

async fn user(headers: HeaderMap) -> (StatusCode, Json<Value>) {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    let accept = headers.get("accept").and_then(|v| v.to_str().ok());
    if bearer == Some("Bearer ghu_token") && accept == Some("application/vnd.github+json") {
        (
            StatusCode::OK,
            Json(json!({ "id": 583231, "login": "octo", "email": "ignored@example.com" })),
        )
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "Bad credentials" })),
        )
    }
}

async fn fake_github() -> (Endpoints, OAuthApp) {
    let router = Router::new()
        .route("/token", post(token))
        .route("/user", get(user));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let endpoints = Endpoints {
        authorize: format!("http://{addr}/authorize"),
        token: format!("http://{addr}/token"),
        user: format!("http://{addr}/user"),
    };
    (
        endpoints,
        OAuthApp::new("Iv1.test", "s3cret", "http://127.0.0.1:3001/cb"),
    )
}

#[tokio::test]
async fn code_becomes_a_token_then_a_user_identity() {
    let (endpoints, app) = fake_github().await;
    let http = http_client().unwrap();
    let access = exchange_code(&http, &app, &endpoints, "good")
        .await
        .unwrap();
    assert_eq!(access, "ghu_token");
    let who = fetch_user(&http, &endpoints, &access).await.unwrap();
    assert_eq!(
        who,
        GithubUser {
            id: 583231,
            login: "octo".into()
        }
    );
}

#[tokio::test]
async fn rejected_code_reports_only_githubs_error_name() {
    let (endpoints, app) = fake_github().await;
    let http = http_client().unwrap();
    let error = exchange_code(&http, &app, &endpoints, "stale")
        .await
        .unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(matches!(error, Error::Rejected(ref c) if c == "bad_verification_code"));
    assert!(
        !shown.contains("s3cret") && !shown.contains("ghu_token"),
        "{shown}"
    );
}

#[tokio::test]
async fn empty_token_server_errors_and_bad_credentials_fail_closed() {
    let (endpoints, app) = fake_github().await;
    let http = http_client().unwrap();
    assert!(matches!(
        exchange_code(&http, &app, &endpoints, "empty")
            .await
            .unwrap_err(),
        Error::Unexpected(200)
    ));
    assert!(matches!(
        exchange_code(&http, &app, &endpoints, "boom")
            .await
            .unwrap_err(),
        Error::Unexpected(502)
    ));
    assert!(matches!(
        fetch_user(&http, &endpoints, "wrong").await.unwrap_err(),
        Error::Unexpected(401)
    ));
}

#[tokio::test]
async fn unreachable_github_is_a_transport_error() {
    let app = OAuthApp::new("Iv1.test", "s3cret", "http://127.0.0.1:3001/cb");
    let endpoints = Endpoints {
        authorize: "http://127.0.0.1:1/a".into(),
        token: "http://127.0.0.1:1/t".into(),
        user: "http://127.0.0.1:1/u".into(),
    };
    let http = http_client().unwrap();
    assert!(matches!(
        exchange_code(&http, &app, &endpoints, "good")
            .await
            .unwrap_err(),
        Error::Transport
    ));
}
