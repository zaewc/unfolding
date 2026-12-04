//! Installation token minting and archive fetch against an in-process HTTP
//! server. No real GitHub; the RSA key is generated per test run.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::KeyPair as _;
use base64::Engine;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{Value, json};
use unfolding_adapters::commit_source::GithubArchiveClient;
use unfolding_adapters::github_installation_token::{GithubAppCredentials, GithubAppTokenProvider};
use unfolding_domain::installation_token::{InstallationTokenProvider, TokenError};
use unfolding_domain::source::{CommitArchiveSource, CommitRef, FetchError, InstallationToken};

const T0: u64 = 1_893_456_000; // 2030-01-01T00:00:00Z
const APP_ID: &str = "424242";

#[derive(Debug)]
struct Seen {
    method: String,
    path: String,
    authorization: String,
    body: Vec<u8>,
}

#[derive(Default)]
struct Server {
    seen: Mutex<Vec<Seen>>,
    replies: Mutex<VecDeque<(u16, Vec<u8>)>>,
}

async fn handle(
    axum::extract::State(s): axum::extract::State<Arc<Server>>,
    req: axum::extract::Request,
) -> axum::response::Response {
    let (parts, body) = req.into_parts();
    let body = axum::body::to_bytes(body, 1 << 20).await.unwrap().to_vec();
    s.seen.lock().unwrap().push(Seen {
        method: parts.method.to_string(),
        path: parts.uri.path().to_string(),
        authorization: parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body,
    });
    let (status, bytes) = s
        .replies
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or((500, vec![]));
    axum::response::Response::builder()
        .status(status)
        .body(axum::body::Body::from(bytes))
        .unwrap()
}

async fn start() -> (String, Arc<Server>) {
    let server = Arc::new(Server::default());
    let app = axum::Router::new()
        .fallback(handle)
        .with_state(server.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, server)
}

fn reply(s: &Server, status: u16, body: Value) {
    s.replies
        .lock()
        .unwrap()
        .push_back((status, body.to_string().into_bytes()));
}

/// Fresh throwaway key: (PKCS#8 PEM, RSAPublicKey DER).
fn test_key() -> (String, Vec<u8>) {
    let pair = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let der = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&pair).unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
    let dashes = "-".repeat(5);
    let mut pem = format!("{dashes}BEGIN PRIVATE KEY{dashes}\n");
    for line in b64.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).unwrap());
        pem.push('\n');
    }
    pem.push_str(&format!("{dashes}END PRIVATE KEY{dashes}\n"));
    (pem, pair.public_key().as_ref().to_vec())
}

async fn provider() -> (GithubAppTokenProvider, Arc<Server>, Arc<AtomicU64>, Vec<u8>) {
    let (base, server) = start().await;
    let (pem, public) = test_key();
    let creds = GithubAppCredentials::from_pem(APP_ID, pem.as_bytes()).unwrap();
    let now = Arc::new(AtomicU64::new(T0));
    let clock = {
        let now = now.clone();
        Arc::new(move || UNIX_EPOCH + Duration::from_secs(now.load(Ordering::SeqCst)))
    };
    (
        GithubAppTokenProvider::with_base(creds, &base, clock),
        server,
        now,
        public,
    )
}

fn token_body(token: &str, expires_at: &str) -> Value {
    json!({"token": token, "expires_at": expires_at})
}

#[tokio::test]
async fn request_shape_jwt_claims_and_minimal_permissions() {
    let (p, server, _, public) = provider().await;
    reply(&server, 201, token_body("ghs_a", "2030-01-01T01:00:00Z"));
    let issued = p.installation_token(77, &[]).await.unwrap();
    assert_eq!(issued.token.expose(), "ghs_a");
    assert_eq!(
        issued.expires_at,
        UNIX_EPOCH + Duration::from_secs(T0 + 3600)
    );

    let seen = server.seen.lock().unwrap();
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/app/installations/77/access_tokens");
    let body: Value = serde_json::from_slice(&seen[0].body).unwrap();
    assert_eq!(
        body,
        json!({"permissions": {"contents": "read", "metadata": "read"}})
    );

    let jwt = seen[0].authorization.strip_prefix("Bearer ").unwrap();
    let header = jsonwebtoken::decode_header(jwt).unwrap();
    assert_eq!(header.alg, Algorithm::RS256);
    let mut v = Validation::new(Algorithm::RS256);
    v.validate_exp = false; // fixed fake clock; claims are checked below
    v.required_spec_claims.clear();
    let claims = jsonwebtoken::decode::<Value>(jwt, &DecodingKey::from_rsa_der(&public), &v)
        .unwrap()
        .claims;
    assert_eq!(claims["iss"], APP_ID);
    assert_eq!(claims["iat"], T0 - 60);
    let exp = claims["exp"].as_u64().unwrap();
    assert!(exp > T0 && exp - T0 <= 600, "exp must be within 10 minutes");
}

#[tokio::test]
async fn repository_ids_are_sent_sorted_and_deduplicated() {
    let (p, server, _, _) = provider().await;
    reply(&server, 201, token_body("ghs_a", "2030-01-01T01:00:00Z"));
    p.installation_token(1, &[7, 5, 7]).await.unwrap();
    let body: Value = serde_json::from_slice(&server.seen.lock().unwrap()[0].body).unwrap();
    assert_eq!(body["repository_ids"], json!([5, 7]));
    assert_eq!(
        body["permissions"],
        json!({"contents": "read", "metadata": "read"})
    );
}

#[tokio::test]
async fn caches_until_shortly_before_expiry_without_mixing_installations() {
    let (p, server, now, _) = provider().await;
    reply(&server, 201, token_body("ghs_one", "2030-01-01T01:00:00Z"));
    reply(&server, 201, token_body("ghs_two", "2030-01-01T01:00:00Z"));
    assert_eq!(
        p.installation_token(1, &[]).await.unwrap().token.expose(),
        "ghs_one"
    );
    assert_eq!(
        p.installation_token(2, &[]).await.unwrap().token.expose(),
        "ghs_two"
    );
    assert_eq!(server.seen.lock().unwrap().len(), 2);

    // Cache hits: same installation, repo-id order irrelevant for equal sets.
    now.store(T0 + 3000, Ordering::SeqCst); // 600s left, outside the refresh margin
    assert_eq!(
        p.installation_token(1, &[]).await.unwrap().token.expose(),
        "ghs_one"
    );
    assert_eq!(
        p.installation_token(2, &[]).await.unwrap().token.expose(),
        "ghs_two"
    );
    assert_eq!(server.seen.lock().unwrap().len(), 2);

    // A different repository set is a different token.
    reply(
        &server,
        201,
        token_body("ghs_scoped", "2030-01-01T01:00:00Z"),
    );
    let t = p.installation_token(1, &[9]).await.unwrap();
    assert_eq!(t.token.expose(), "ghs_scoped");
    assert_eq!(server.seen.lock().unwrap().len(), 3);

    // Inside the refresh margin: mint again.
    now.store(T0 + 3400, Ordering::SeqCst);
    reply(
        &server,
        201,
        token_body("ghs_fresh", "2030-01-01T02:00:00Z"),
    );
    assert_eq!(
        p.installation_token(1, &[]).await.unwrap().token.expose(),
        "ghs_fresh"
    );
    assert_eq!(server.seen.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn http_errors_map_to_stable_codes_without_secrets() {
    let (p, server, _, _) = provider().await;
    for (status, want) in [
        (401, TokenError::AppUnauthorized),
        (403, TokenError::Forbidden),
        (404, TokenError::InstallationNotFound),
        (422, TokenError::InvalidRequest),
        (429, TokenError::RateLimited),
        (500, TokenError::Unavailable),
        (502, TokenError::Unavailable),
    ] {
        reply(
            &server,
            status,
            json!({"message": "ghs_LEAK PRIVATE KEY material"}),
        );
        let err = p.installation_token(1, &[]).await.unwrap_err();
        assert_eq!(err, want, "status {status}");
        let text = format!("{err} {err:?} {p:?}");
        assert!(!text.contains("ghs_LEAK") && !text.contains("PRIVATE KEY"));
    }
    // Unreadable success bodies are an availability problem, never cached.
    reply(
        &server,
        201,
        json!({"token": "ghs_x", "expires_at": "tomorrow"}),
    );
    assert_eq!(
        p.installation_token(1, &[]).await.unwrap_err(),
        TokenError::Unavailable
    );
}

#[tokio::test]
async fn archive_client_sends_bearer_and_maps_errors_and_size() {
    let (base, server) = start().await;
    let client = GithubArchiveClient::with_base(reqwest::Client::new(), &base);
    let sha = "a".repeat(40);
    let commit = CommitRef::new("acme", "repo", &sha).unwrap();
    let token = InstallationToken::new("ghs_tok");

    server
        .replies
        .lock()
        .unwrap()
        .push_back((200, b"tarbytes".to_vec()));
    let bytes = client.fetch(&commit, &token, 1024).await.unwrap();
    assert_eq!(bytes, b"tarbytes");
    {
        let seen = server.seen.lock().unwrap();
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path, format!("/repos/acme/repo/tarball/{sha}"));
        assert_eq!(seen[0].authorization, "Bearer ghs_tok");
    }

    server
        .replies
        .lock()
        .unwrap()
        .push_back((200, vec![0u8; 100]));
    assert_eq!(
        client.fetch(&commit, &token, 10).await.unwrap_err(),
        FetchError::TooLarge
    );
    for (status, want) in [
        (401, FetchError::Unauthorized),
        (403, FetchError::Unauthorized),
        (404, FetchError::NotFound),
        (503, FetchError::Unavailable),
    ] {
        server.replies.lock().unwrap().push_back((status, vec![]));
        assert_eq!(client.fetch(&commit, &token, 1024).await.unwrap_err(), want);
    }
}
