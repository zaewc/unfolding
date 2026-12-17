//! `analysis_initial` job (#428): fixture 저장소의 고정 SHA로 한 번 실행하면 게시 snapshot이
//! 저장되고, 소스·펜스·lease 실패에서는 이전 게시가 유지되며 작업 공간이 남지 않는다.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flate2::{Compression, write::GzEncoder};
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::current;
use unfolding_adapters::jobs::{self, Claimed};
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_app::analysis_initial::{
    ANALYZER_VERSION, InitialAnalysis, JOB_KIND, Locator, new_job,
};
use unfolding_app::worker::JobError;
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, FetchError, InstallationToken, SourceLimits,
};

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// 공급자 장애를 흉내 내는 SHA.
const SHA_DOWN: &str = "dddddddddddddddddddddddddddddddddddddddd";

struct FixtureLocator;

impl Locator for FixtureLocator {
    async fn locate(
        &self,
        _project_id: Uuid,
        sha: &str,
    ) -> Result<(CommitRef, InstallationToken), JobError> {
        Ok((
            CommitRef::new("fixture", "repo", sha).unwrap(),
            InstallationToken::new("fixture-token"),
        ))
    }
}

/// fixture 저장소를 돌려준다. SHA_DOWN만 공급자 장애로 실패한다.
struct FixtureSource;

impl CommitArchiveSource for FixtureSource {
    async fn fetch(
        &self,
        commit: &CommitRef,
        _token: &InstallationToken,
        _max_bytes: u64,
    ) -> Result<Vec<u8>, FetchError> {
        if commit.sha() == SHA_DOWN {
            Err(FetchError::Unavailable)
        } else {
            Ok(archive())
        }
    }
}

/// `description`의 AWS 키 모양 값은 마스킹되고, lockfile의 integrity·version은 남아야 한다.
const PACKAGE_JSON: &str = r#"{"name":"fixture","description":"@KEY@",
"scripts":{"postinstall":"touch /tmp/must-not-run"},"dependencies":{"left-pad":"^1.3.0","express":"^5.0.0","next":"^15.0.0"}}"#;
/// express는 선언·import·등록이 모두 있고, next는 선언만 있다.
const SERVER_JS: &str = "const express = require(\"express\");\nconst app = express();\napp.get(\"/health\", (req, res) => res.send(\"ok\"));\n";
const PACKAGE_LOCK: &str = r#"{"name":"fixture","lockfileVersion":3,"packages":{
"":{"name":"fixture","dependencies":{"left-pad":"^1.3.0"}},
"node_modules/left-pad":{"version":"1.3.0","resolved":"https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz",
"integrity":"sha512-XI5MPzVNApjAyhQzphX8BkmKsKUxD4LdyK24iZeQGinBN9yTQT3bFlCBy/aVx2HrNcqQGsdot8ghrjyrvMCoEA=="}}}"#;

fn archive() -> Vec<u8> {
    // AWS 키 모양 값은 소스에 적지 않고 실행 때 만든다.
    let package_json = PACKAGE_JSON.replace("@KEY@", &format!("AKI{}", "AABCDEFGHIJKLMNOP"));
    let mut tar = tar::Builder::new(Vec::new());
    for (path, data) in [
        ("repo-sha/README.md", &b"# fixture"[..]),
        ("repo-sha/src/main.rs", &b"fn main() {}"[..]),
        ("repo-sha/package.json", package_json.as_bytes()),
        ("repo-sha/src/server.js", SERVER_JS.as_bytes()),
        ("repo-sha/package-lock.json", PACKAGE_LOCK.as_bytes()),
        ("repo-sha/poetry.lock", &b"[[package]]\nname = \"x\"\n"[..]),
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

fn workspace_base() -> PathBuf {
    let base = std::env::temp_dir().join(format!("unfolding-analysis-{}", Uuid::new_v4()));
    std::fs::create_dir(&base).unwrap();
    base
}

fn entries(base: &Path) -> usize {
    std::fs::read_dir(base).unwrap().count()
}

fn job(pool: &PgPool, base: &Path) -> InitialAnalysis<FixtureLocator, FixtureSource> {
    InitialAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        source: FixtureSource,
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
    }
}

async fn project(pool: &PgPool) -> (Uuid, Uuid) {
    let owner_id: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status,
         verified_at) VALUES ($1,$2,40,'active',now()) RETURNING id",
    )
    .bind(owner_id)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let record = NewProject {
        owner_id,
        integration_id,
        repository_id: 50,
        selected_branch: "main".into(),
    };
    let id = create_project(pool, &record).await.unwrap().unwrap();
    (owner_id, id)
}

async fn enqueue_and_claim(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
    generation: i64,
    sha: &str,
) -> Claimed {
    jobs::enqueue(pool, &new_job(owner, id, generation, sha))
        .await
        .unwrap()
        .unwrap();
    jobs::claim(pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn one_run_on_a_fixture_sha_publishes_a_snapshot(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    job(&pool, &base).run(claimed).await.unwrap();

    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_A);
    assert_eq!(published.analyzer_version, ANALYZER_VERSION);
    let manifest = &published.results[0];
    assert_eq!(
        (manifest.stage.as_str(), manifest.schema_version.as_str()),
        ("manifest", "manifest-v1")
    );
    let result = &manifest.result;
    assert_eq!(result["manifests"][0]["path"], "package.json");
    let dep = result["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "left-pad")
        .unwrap();
    assert_eq!(
        (dep["name"].as_str(), dep["declared"].as_str()),
        (Some("left-pad"), Some("^1.3.0"))
    );
    // 마스킹된 입력에서도 lockfile의 resolved 값이 유지된다.
    assert_eq!(dep["resolved"], "1.3.0");
    // 지원하지 않는 lockfile은 조용히 버리지 않고 결과에 남는다.
    assert_eq!(result["unsupported"][0]["path"], "poetry.lock");
    assert_eq!(result["unsupported"][0]["reason"], "lockfile_not_supported");
    assert!(
        !result.to_string().contains("AKIA"),
        "secret must not be stored"
    );
    // route 단계: 같은 SHA의 소스에서 Route를 찾고 manifest 선언만 있는 프레임워크도 남긴다.
    let routes = &published.results[1];
    assert_eq!(routes.stage, "routes");
    assert_eq!(routes.schema_version, "route-rules-v3");
    let found = &routes.result["routes"];
    assert_eq!(
        (found[0]["file"].as_str(), found[0]["path"].as_str()),
        (Some("src/server.js"), Some("/health"))
    );
    let status = |framework: &str| {
        routes.result["frameworks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["framework"] == framework)
            .map(|f| f["status"].as_str().unwrap().to_owned())
    };
    assert_eq!(status("express").as_deref(), Some("registered"));
    assert_eq!(status("nextjs").as_deref(), Some("manifest_only"));
    assert_eq!(status("fastapi"), None);
    assert_eq!(entries(&base), 0, "workspace must be removed");

    // 같은 프로젝트·SHA는 다시 넣지 않는다.
    assert!(
        jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_A))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn failures_keep_the_previous_publication_and_no_workspace(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let first = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    job(&pool, &base).run(first.clone()).await.unwrap();
    assert!(jobs::complete(&pool, first.id, first.fence).await.unwrap());
    let kept = current(&pool, owner, id)
        .await
        .unwrap()
        .unwrap()
        .snapshot_id;

    // 소스를 가져오지 못하면 재시도 가능한 오류다.
    let unavailable = enqueue_and_claim(&pool, owner, id, 1, SHA_DOWN).await;
    let error = job(&pool, &base)
        .run(unavailable.clone())
        .await
        .unwrap_err();
    assert_eq!(error.code, "source_provider_unavailable");
    assert!(error.retryable);
    jobs::cancel(&pool, unavailable.id).await.unwrap();

    // 소스를 가져온 뒤 generation이 맞지 않으면 게시하지 않는다.
    let stale = enqueue_and_claim(&pool, owner, id, 2, SHA_B).await;
    let error = job(&pool, &base).run(stale).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("project_fenced", false));

    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        kept
    );
    assert_eq!(entries(&base), 0, "workspaces must be removed");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_cancelled_job_publishes_nothing(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    assert!(jobs::cancel(&pool, claimed.id).await.unwrap());
    let error = job(&pool, &base).run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("stale_job", false));
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);
    assert_eq!(entries(&base), 0);
}

/// fetch가 불리면 센다. `fence_during_fetch`면 가져오는 도중 프로젝트 generation을 올려
/// fetch와 게시 사이에 차단이 끼어드는 경쟁을 흉내 낸다.
struct CountingSource {
    pool: PgPool,
    project_id: Uuid,
    fetches: Arc<AtomicUsize>,
    fence_during_fetch: bool,
}

impl CommitArchiveSource for CountingSource {
    async fn fetch(
        &self,
        _commit: &CommitRef,
        _token: &InstallationToken,
        _max_bytes: u64,
    ) -> Result<Vec<u8>, FetchError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if self.fence_during_fetch {
            sqlx::query("UPDATE projects SET generation = generation + 1 WHERE id = $1")
                .bind(self.project_id)
                .execute(&self.pool)
                .await
                .unwrap();
        }
        Ok(archive())
    }
}

fn counting_job(
    pool: &PgPool,
    base: &Path,
    project_id: Uuid,
    fence_during_fetch: bool,
) -> (
    InitialAnalysis<FixtureLocator, CountingSource>,
    Arc<AtomicUsize>,
) {
    let fetches = Arc::new(AtomicUsize::new(0));
    let job = InitialAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        source: CountingSource {
            pool: pool.clone(),
            project_id,
            fetches: fetches.clone(),
            fence_during_fetch,
        },
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
    };
    (job, fetches)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_fenced_project_never_reaches_the_source(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    // job은 generation 1로 만들었는데 프로젝트는 이미 2다.
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    sqlx::query("UPDATE projects SET generation = 2 WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let (job, fetches) = counting_job(&pool, &base, id, false);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("project_fenced", false));
    assert_eq!(fetches.load(Ordering::SeqCst), 0, "fetch must not run");
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);
    assert_eq!(entries(&base), 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_cancelled_job_never_reaches_the_source(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    assert!(jobs::cancel(&pool, claimed.id).await.unwrap());
    let (job, fetches) = counting_job(&pool, &base, id, false);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("stale_job", false));
    assert_eq!(fetches.load(Ordering::SeqCst), 0, "fetch must not run");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_fence_between_fetch_and_publish_prevents_the_publish(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let (job, fetches) = counting_job(&pool, &base, id, true);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("project_fenced", false));
    assert_eq!(fetches.load(Ordering::SeqCst), 1);
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);
    assert_eq!(entries(&base), 0, "workspace must be removed");
}

async fn recorded_consent(pool: &PgPool, id: Uuid, sha: &str) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT code_transfer_consent_seq FROM analysis_snapshots
         WHERE project_id = $1 AND target_sha = $2",
    )
    .bind(id)
    .bind(sha)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn consent_row(pool: &PgPool, owner: Uuid, id: Uuid, granted: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO project_code_transfer_consents
           (project_id, user_id, granted, notice_version, user_ai_text_revision)
         VALUES ($1, $2, $3, 1, CASE WHEN $3 THEN 1 END) RETURNING seq",
    )
    .bind(id)
    .bind(owner)
    .bind(granted)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_snapshot_records_the_consent_that_held_when_the_analysis_started(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;

    // Never consented: the AI-free stages still run and the snapshot records none.
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    job(&pool, &base).run(claimed).await.unwrap();
    assert_eq!(recorded_consent(&pool, id, SHA_A).await, None);

    let granted = consent_row(&pool, owner, id, true).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    job(&pool, &base).run(claimed).await.unwrap();
    assert_eq!(recorded_consent(&pool, id, SHA_B).await, Some(granted));

    // A withdrawal is the newest row, so a later analysis records none again.
    consent_row(&pool, owner, id, false).await;
    let sha_c = "cccccccccccccccccccccccccccccccccccccccc";
    let claimed = enqueue_and_claim(&pool, owner, id, 1, sha_c).await;
    job(&pool, &base).run(claimed).await.unwrap();
    assert_eq!(recorded_consent(&pool, id, sha_c).await, None);
}
