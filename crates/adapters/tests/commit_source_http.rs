//! Raw loopback HTTP fixtures for the archive transport boundaries (#317).
//! No live GitHub, real credentials, database, or repository execution.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flate2::{Compression, write::GzEncoder};
use unfolding_adapters::commit_source::{
    GithubArchiveClient, SourceWorkspace, collect_commit_source,
};
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, FetchError, InstallationToken, SourceFailure, SourceLimits,
};

const SENTINEL: &str = "synthetic-upstream-content-317";
const TOKEN: &str = "synthetic-installation-317";

struct Server {
    base: String,
    task: Option<JoinHandle<String>>,
}

impl Server {
    fn start(reply: impl FnOnce(&mut TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let task = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "fixture received no request");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("fixture accept: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(request.len() < 8192);
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            reply(&mut socket);
            String::from_utf8(request).unwrap()
        });
        Self {
            base,
            task: Some(task),
        }
    }

    fn bytes(reply: impl Into<Vec<u8>>) -> Self {
        let reply = reply.into();
        Self::start(move |socket| socket.write_all(&reply).unwrap())
    }

    fn request(mut self) -> String {
        self.task.take().unwrap().join().unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

fn client(base: &str, timeout: Duration) -> GithubArchiveClient {
    GithubArchiveClient::with_base(
        reqwest::Client::builder()
            .no_proxy()
            .timeout(timeout)
            .build()
            .unwrap(),
        base,
    )
}

fn commit() -> CommitRef {
    CommitRef::new("fixture", "repo", &"a".repeat(40)).unwrap()
}

fn response(body: &[u8]) -> Vec<u8> {
    let mut reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    reply.extend_from_slice(body);
    reply
}

#[tokio::test]
async fn cross_host_redirect_drops_authorization_and_keeps_the_pinned_request() {
    let target = Server::bytes(response(b"archive"));
    let location = format!("{}/archive", target.base.replace("127.0.0.1", "localhost"));
    let api = Server::bytes(format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    ));
    let bytes = client(&api.base, Duration::from_secs(2))
        .fetch(&commit(), &InstallationToken::new(TOKEN), 7)
        .await
        .unwrap();
    assert_eq!(bytes, b"archive");
    let request = api.request().to_lowercase();
    assert!(request.starts_with(&format!(
        "get /repos/fixture/repo/tarball/{} http/1.1\r\n",
        "a".repeat(40)
    )));
    assert!(request.contains(&format!("authorization: bearer {TOKEN}\r\n")));
    let request = target.request().to_lowercase();
    assert!(request.starts_with("get /archive http/1.1\r\n"));
    assert!(request.contains("host: localhost:"));
    assert!(!request.contains("authorization:") && !request.contains(TOKEN));
}

#[tokio::test]
async fn body_limits_hold_without_content_length_and_allow_the_exact_boundary() {
    for reply in [
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nabcd\r\n3\r\nefg\r\n0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabcdefg",
    ] {
        for cap in [6, 7] {
            let server = Server::bytes(reply);
            let result = client(&server.base, Duration::from_secs(2))
                .fetch(&commit(), &InstallationToken::new(TOKEN), cap)
                .await;
            if cap == 6 {
                assert_eq!(result.unwrap_err(), FetchError::TooLarge);
            } else {
                assert_eq!(result.unwrap(), b"abcdefg");
            }
            server.request();
        }
    }
}

#[tokio::test]
async fn declared_oversize_is_refused_before_reading_an_absent_body() {
    let server =
        Server::bytes("HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n");
    let error = client(&server.base, Duration::from_secs(2))
        .fetch(&commit(), &InstallationToken::new(TOKEN), 10)
        .await
        .unwrap_err();
    assert_eq!(error, FetchError::TooLarge);
    server.request();
}

#[tokio::test]
async fn interrupted_bodies_and_header_or_body_timeouts_return_no_upstream_text() {
    for stage in 0..3 {
        let (release, hold) = std::sync::mpsc::channel();
        let server = Server::start(move |socket| {
            if stage == 0 {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n{SENTINEL}"
                )
                .unwrap();
            } else {
                if stage == 2 {
                    write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n{SENTINEL}"
                    )
                    .unwrap();
                }
                // Keep the peer alive beyond the watchdog: only the caller timeout
                // may end this request, not an eventual server-side close.
                let _ = hold.recv_timeout(Duration::from_secs(5));
            }
        });
        let outcome = tokio::time::timeout(
            Duration::from_secs(2),
            client(&server.base, Duration::from_millis(100)).fetch(
                &commit(),
                &InstallationToken::new(TOKEN),
                2000,
            ),
        )
        .await;
        let _ = release.send(());
        let error = outcome
            .expect("caller timeout must bound headers and body")
            .unwrap_err();
        assert_eq!(error, FetchError::Unavailable);
        let text = format!("{error:?} {}", SourceFailure::from(error).code());
        assert!(!text.contains(SENTINEL) && !text.contains(TOKEN));
        server.request();
    }
}

fn archive() -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (path, data) in [
        ("repo-sha/first.txt", &b"x"[..]),
        ("repo-sha/src/second.rs", &b"code"[..]),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(data.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, path, data).unwrap();
    }
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&tar.into_inner().unwrap()).unwrap();
    gzip.finish().unwrap()
}

#[tokio::test]
async fn http_collection_cleans_workspaces_after_success_and_late_extraction_failure() {
    let base = SourceWorkspace::create(&std::env::temp_dir()).unwrap();
    let bytes = archive();
    let server = Server::bytes(response(&bytes));
    let (workspace, report) = collect_commit_source(
        &client(&server.base, Duration::from_secs(2)),
        &commit(),
        &InstallationToken::new(TOKEN),
        &SourceLimits::default(),
        base.path(),
    )
    .await
    .unwrap();
    assert_eq!((report.files, report.bytes), (2, 5));
    assert_eq!(
        std::fs::read(workspace.path().join("src/second.rs")).unwrap(),
        b"code"
    );
    let path = workspace.path().to_owned();
    drop(workspace);
    assert!(!path.exists());
    server.request();

    for (body, limits, expected) in [
        (
            bytes.clone(),
            SourceLimits {
                max_file_bytes: 1,
                ..SourceLimits::default()
            },
            SourceFailure::FileTooLarge,
        ),
        (
            bytes,
            SourceLimits {
                max_archive_bytes: 1,
                ..SourceLimits::default()
            },
            SourceFailure::ArchiveTooLarge,
        ),
        (
            SENTINEL.as_bytes().to_vec(),
            SourceLimits::default(),
            SourceFailure::CorruptArchive,
        ),
    ] {
        let server = Server::bytes(response(&body));
        let error = collect_commit_source(
            &client(&server.base, Duration::from_secs(2)),
            &commit(),
            &InstallationToken::new(TOKEN),
            &limits,
            base.path(),
        )
        .await
        .unwrap_err();
        assert_eq!(error, expected);
        assert_eq!(std::fs::read_dir(base.path()).unwrap().count(), 0);
        server.request();
    }
}

#[tokio::test]
async fn rejected_upstream_bodies_become_stable_failures_without_a_workspace() {
    let base = SourceWorkspace::create(&std::env::temp_dir()).unwrap();
    for (status, code) in [
        (403, "source_access_denied"),
        (422, "source_commit_not_found"),
        (500, "source_provider_unavailable"),
    ] {
        let server = Server::bytes(format!(
            "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{SENTINEL}",
            SENTINEL.len()
        ));
        let error = collect_commit_source(
            &client(&server.base, Duration::from_secs(2)),
            &commit(),
            &InstallationToken::new(TOKEN),
            &SourceLimits::default(),
            base.path(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code(), code);
        let text = format!("{error:?} {}", error.code());
        assert!(!text.contains(SENTINEL) && !text.contains(TOKEN));
        assert_eq!(std::fs::read_dir(base.path()).unwrap().count(), 0);
        server.request();
    }
}
