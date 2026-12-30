//! `analysis_initial` job (#428): fixture 저장소의 고정 SHA로 한 번 실행하면 게시 snapshot이
//! 저장되고, 소스·펜스·lease 실패에서는 이전 게시가 유지되며 작업 공간이 남지 않는다.
//! AI 단계(#500)는 가짜 공급자로만 확인한다. 실제 저장소 코드는 외부로 나가지 않는다.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flate2::{Compression, write::GzEncoder};
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::{
    NewCandidate, NewSnapshot, Publish, StageResult, current, publish, purge_blocked,
};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::jobs::{self, Claimed};
use unfolding_adapters::projects::{
    ConnectionState, ConnectionTransition, NewProject, create_project, transition_connection,
};
use unfolding_app::analysis_incremental::{Ancestry, Comparison};
use unfolding_app::analysis_initial::{
    AI_CONFIG_HASH, ANALYZER_VERSION, EMPTY_CONFIG_HASH, InitialAnalysis, JOB_KIND, Locator,
    new_job, new_job_without_ai,
};
use unfolding_app::analysis_interpretation::Interpretation;
use unfolding_app::worker::JobError;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::{ChatRequest, Completion, Pricing, Provider, ProviderError, Usage};
use unfolding_domain::analysis::incremental::file_inventory::FileInventory;
use unfolding_domain::analysis::interpretation::{mapper, summary};
use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};
use unfolding_domain::consent::{Attestations, ConsentItem, ConsentStore, Gate};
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

/// 정해진 비교 결과와 branch head. `head`가 `None`이면 head를 읽지 못한다.
struct FixtureAncestry {
    comparison: Comparison,
    head: Option<&'static str>,
}

impl FixtureAncestry {
    /// 대상이 현재 게시보다 앞선다. head는 읽지 않는다.
    const AHEAD: Self = Self {
        comparison: Comparison {
            is_ancestor: true,
            target_is_ancestor: false,
            commit_count: Some(1),
        },
        head: None,
    };
}

impl Ancestry for FixtureAncestry {
    async fn compare(
        &self,
        _project_id: Uuid,
        _base_sha: &str,
        _target_sha: &str,
    ) -> Result<Comparison, JobError> {
        Ok(self.comparison)
    }

    async fn branch_head(&self, _project_id: Uuid) -> Result<String, JobError> {
        self.head.map(str::to_owned).ok_or(JobError {
            code: "branch_head_unavailable",
            retryable: true,
            wait: None,
        })
    }
}

fn job(
    pool: &PgPool,
    base: &Path,
) -> InitialAnalysis<FixtureLocator, FixtureAncestry, FixtureSource, Script> {
    InitialAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        ancestry: FixtureAncestry::AHEAD,
        source: FixtureSource,
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
        interpretation: None,
    }
}

/// 요청 모양으로 단계를 가려 고정 답을 주는 가짜 공급자. 받은 요청 수를 센다.
#[derive(Clone, Default)]
struct Script {
    calls: Arc<AtomicUsize>,
}

impl Provider for Script {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let input: serde_json::Value = serde_json::from_str(request.messages[1].content()).unwrap();
        let reply = if let Some(files) = input.as_array() {
            let files: Vec<_> = files
                .iter()
                .map(|f| serde_json::json!({ "id": f["id"], "summary": "role" }))
                .collect();
            serde_json::json!({ "files": files })
        } else if input.get("external_imports").is_some() {
            serde_json::json!({ "technologies": [
                { "name": "Express", "usage": "HTTP server", "evidence": ["src/server.js:1-3"] }
            ], "patterns": [] })
        } else {
            serde_json::json!({ "features": [
                { "name": "Health check", "evidence": ["src/server.js:3"], "flow": [] }
            ] })
        };
        Ok(Completion {
            content: reply.to_string(),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }
}

fn ai_job(
    pool: &PgPool,
    base: &Path,
    provider: Script,
) -> InitialAnalysis<FixtureLocator, FixtureAncestry, FixtureSource, Script> {
    let settings = |max_tokens| mapper::Settings {
        model: "model".into(),
        max_tokens,
        enable_thinking: false,
        timeout: Duration::from_secs(5),
        max_input_bytes: 100_000,
    };
    InitialAnalysis {
        interpretation: Some(Interpretation {
            provider,
            gate: Gate {
                external_ai_enabled: true,
                external_image_enabled: false,
            },
            cipher: Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap()),
            account: "account".into(),
            service: "analysis".into(),
            pricing: Pricing {
                input: 1,
                cached_input: 1,
                output: 1,
            },
            limits: Limits {
                daily_micro_credits: u64::MAX,
                concurrent_calls: 1,
                margin_percent: 0,
                user_daily_micro_credits: None,
            },
            summary: summary::Settings {
                model: "model".into(),
                max_tokens: 1_000,
                enable_thinking: false,
                timeout: Duration::from_secs(5),
                max_batch_bytes: 50_000,
                max_batch_items: 20,
                max_batches: 10,
            },
            mapper: settings(2_000),
            technology: settings(2_000),
        }),
        ..job(pool, base)
    }
}

/// 사용자의 코드 전송 동의(#614)와 프로젝트 코드 전송 동의(#558).
async fn ai_consents(pool: &PgPool, owner: Uuid, id: Uuid) {
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(owner, ConsentItem::AiCode, "p", 1, Attestations::BOTH)
        .await
        .unwrap();
    consent_row(pool, owner, id, true).await;
}

async fn candidates(pool: &PgPool, id: Uuid) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT c.candidate_id, c.kind, c.name FROM analysis_candidates c
         JOIN analysis_publications p ON p.snapshot_id = c.snapshot_id
         WHERE p.project_id = $1 ORDER BY c.kind",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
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

async fn claim(pool: &PgPool) -> Claimed {
    jobs::claim(pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap()
}

/// 시작 API처럼 현재 게시를 읽어 job을 넣고 가져온다.
async fn enqueue_and_claim(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
    generation: i64,
    sha: &str,
) -> Claimed {
    let baseline = latest(pool, owner, id).await;
    jobs::enqueue(pool, &new_job(owner, id, generation, sha, baseline))
        .await
        .unwrap()
        .unwrap();
    claim(pool).await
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
    let stage = |name: &str| published.results.iter().find(|r| r.stage == name).unwrap();
    let manifest = stage("manifest");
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
    let routes = stage("routes");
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
    // 파일 목록 단계(#411): 소스 읽기가 다루지 않는 파일도 경로와 blob SHA로 남는다.
    let inventory = stage("file_inventory");
    assert_eq!(inventory.schema_version, "file-inventory-v1");
    let files = FileInventory::files_from(&inventory.schema_version, &inventory.result).unwrap();
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "README.md",
            "package-lock.json",
            "package.json",
            "poetry.lock",
            "src/main.rs",
            "src/server.js",
        ]
    );
    // git hash-object로 확인한 값.
    assert_eq!(
        files[4].blob_sha,
        "e71fdf55421d043f171eba8c32329338498cad17"
    );
    assert_eq!(entries(&base), 0, "workspace must be removed");

    // 같은 프로젝트·SHA는 다시 넣지 않는다.
    assert!(
        jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_A, None))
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

/// fetch와 게시 사이에 끼어드는 일.
enum Race {
    None,
    /// 프로젝트 generation을 올린다(차단).
    Fence,
    /// 다른 job이 먼저 게시한다.
    Publish {
        owner: Uuid,
        snapshot: Box<NewSnapshot>,
        expected: Option<Uuid>,
    },
}

/// fetch가 불리면 센다. 가져오는 도중 `race`를 일으킨다.
struct CountingSource {
    pool: PgPool,
    project_id: Uuid,
    fetches: Arc<AtomicUsize>,
    race: Race,
}

impl CommitArchiveSource for CountingSource {
    async fn fetch(
        &self,
        _commit: &CommitRef,
        _token: &InstallationToken,
        _max_bytes: u64,
    ) -> Result<Vec<u8>, FetchError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        match &self.race {
            Race::None => {}
            Race::Fence => {
                sqlx::query("UPDATE projects SET generation = generation + 1 WHERE id = $1")
                    .bind(self.project_id)
                    .execute(&self.pool)
                    .await
                    .unwrap();
            }
            Race::Publish {
                owner,
                snapshot,
                expected,
            } => {
                let won = publish(&self.pool, *owner, snapshot, *expected).await;
                assert!(matches!(won, Ok(Publish::Published(_))), "{won:?}");
            }
        }
        Ok(archive())
    }
}

fn counting_job(
    pool: &PgPool,
    base: &Path,
    project_id: Uuid,
    race: Race,
) -> (
    InitialAnalysis<FixtureLocator, FixtureAncestry, CountingSource, Script>,
    Arc<AtomicUsize>,
) {
    let fetches = Arc::new(AtomicUsize::new(0));
    let job = InitialAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        ancestry: FixtureAncestry::AHEAD,
        source: CountingSource {
            pool: pool.clone(),
            project_id,
            fetches: fetches.clone(),
            race,
        },
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
        interpretation: None,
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
    let (job, fetches) = counting_job(&pool, &base, id, Race::None);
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
    let (job, fetches) = counting_job(&pool, &base, id, Race::None);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("stale_job", false));
    assert_eq!(fetches.load(Ordering::SeqCst), 0, "fetch must not run");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_fence_between_fetch_and_publish_prevents_the_publish(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let (job, fetches) = counting_job(&pool, &base, id, Race::Fence);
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
           (project_id, user_id, granted, notice_version, user_ai_code_revision)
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

/// #500: with consent, the AI stages run and the candidates are published with the snapshot,
/// and a later analysis keeps the same stable ids.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn with_consent_the_ai_stages_publish_candidates_with_stable_ids(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    ai_consents(&pool, owner, id).await;
    let provider = Script::default();

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    ai_job(&pool, &base, provider.clone())
        .run(claimed)
        .await
        .unwrap();
    let first = candidates(&pool, id).await;
    let kinds: Vec<_> = first
        .iter()
        .map(|(_, k, n)| (k.as_str(), n.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [("feature", "Health check"), ("technology", "Express")]
    );
    assert!(first[0].0.starts_with("feature:"));
    assert!(
        provider.calls.load(Ordering::SeqCst) >= 3,
        "summary, mapper, technology"
    );
    assert_eq!(entries(&base), 0, "workspace must be removed");
    // #402: the technology with import evidence gets its manifest version under its candidate id.
    // left-pad and next are only in the manifest and stay out.
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    let stages: Vec<_> = published
        .results
        .iter()
        .map(|r| (r.stage.as_str(), r.schema_version.as_str()))
        .collect();
    assert_eq!(
        stages,
        [
            ("file_inventory", "file-inventory-v1"),
            ("manifest", "manifest-v1"),
            ("routes", "route-rules-v3"),
            ("technology_versions", "technology-versions-v2")
        ]
    );
    assert_eq!(
        published.results[3].result,
        serde_json::json!({ "technologies": [{
            "candidate_id": first[1].0,
            "technology": "Express",
            "manifest_links": [{
                "manifest_path": "package.json",
                "package": "express",
                "declared": "^5.0.0",
                "resolved": null,
                "scope": "runtime",
                "via": { "path": "src/server.js", "module": "express" },
            }],
        }] })
    );

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    ai_job(&pool, &base, provider).run(claimed).await.unwrap();
    assert_eq!(
        candidates(&pool, id).await,
        first,
        "same targets keep their ids"
    );
}

/// #511: with the transfer switch off, consent alone does not open the provider.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn with_the_transfer_switch_off_no_provider_request_is_made(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    ai_consents(&pool, owner, id).await;
    let provider = Script::default();
    let mut job = ai_job(&pool, &base, provider.clone());
    job.interpretation
        .as_mut()
        .unwrap()
        .gate
        .external_ai_enabled = false;

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!(error.code, "code_transfer_consent_required");
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert!(current(&pool, owner, id).await.unwrap().is_none());
}

/// #558: without the project consent, or after a withdrawal, the job stops before any provider
/// request and the previous publication stays.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn without_consent_no_provider_request_is_made_and_nothing_is_published(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let provider = Script::default();

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let error = ai_job(&pool, &base, provider.clone())
        .run(claimed)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, error.retryable),
        ("code_transfer_consent_required", false)
    );
    assert!(current(&pool, owner, id).await.unwrap().is_none());
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    let reserved: i64 = sqlx::query_scalar("SELECT count(*) FROM ai_usage")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(reserved, 0, "no budget reservation without consent");

    ai_consents(&pool, owner, id).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    ai_job(&pool, &base, provider.clone())
        .run(claimed)
        .await
        .unwrap();
    let calls = provider.calls.load(Ordering::SeqCst);
    let published = candidates(&pool, id).await;
    assert!(!published.is_empty());

    // A withdrawal while the next job waits in the queue: the user's own code consent with the
    // project grant still in place (#614), then the project's with the user's back.
    let store = PgConsentStore::new(pool.clone());
    for (users_own, sha) in [(true, "c".repeat(40)), (false, "e".repeat(40))] {
        ai_consents(&pool, owner, id).await;
        let claimed = enqueue_and_claim(&pool, owner, id, 1, &sha).await;
        if users_own {
            store.withdraw(owner, ConsentItem::AiCode).await.unwrap();
        } else {
            consent_row(&pool, owner, id, false).await;
        }
        let error = ai_job(&pool, &base, provider.clone())
            .run(claimed)
            .await
            .unwrap_err();
        assert_eq!(error.code, "code_transfer_consent_required");
    }
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        calls,
        "no request after withdrawal"
    );
    assert_eq!(
        current(&pool, owner, id).await.unwrap().unwrap().target_sha,
        SHA_B
    );
    assert_eq!(
        candidates(&pool, id).await,
        published,
        "previous candidates stay"
    );
    assert_eq!(entries(&base), 0, "workspace must be removed");
}

/// #69: a used-up per-user cap stops the job before any provider request, and the job keeps the
/// reason and the time until the reset.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_used_up_user_cap_defers_the_job_without_a_provider_request(pool: PgPool) {
    const CAP: u64 = 1_000_000_000_000;
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    ai_consents(&pool, owner, id).await;
    // An open reservation in another service counts against the user on any KST day and leaves
    // this job's lane free.
    sqlx::query(
        "INSERT INTO ai_usage (account, service, call_id, job_id, model, state,
         reserved_micro_credits, expires_at, user_id)
         VALUES ('account', 'other', 'c', 'j', 'm', 'reserved', $1, now() + interval '1 hour', $2)",
    )
    .bind(CAP as i64)
    .bind(owner)
    .execute(&pool)
    .await
    .unwrap();
    let provider = Script::default();
    let mut job = ai_job(&pool, &base, provider.clone());
    job.interpretation
        .as_mut()
        .unwrap()
        .limits
        .user_daily_micro_credits = Some(CAP);

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!(error.code, "ai_user_cap_reached");
    let wait = error.wait.expect("waits for the reset");
    assert!(wait <= Duration::from_secs(24 * 60 * 60), "{wait:?}");
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert!(current(&pool, owner, id).await.unwrap().is_none());
    assert_eq!(entries(&base), 0, "workspace must be removed");
}

/// #608: an analysis asked for without AI needs no consent, sends nothing and publishes no
/// candidates. After consent the same SHA can be analysed again and gets its candidates.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_analysis_without_ai_needs_no_consent_and_does_not_block_a_later_one(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let provider = Script::default();
    let without_ai = new_job_without_ai(owner, id, 1, SHA_A, None);
    let claim = async || {
        jobs::claim(&pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
            .await
            .unwrap()
            .unwrap()
    };

    assert!(jobs::enqueue(&pool, &without_ai).await.unwrap().is_some());
    assert!(jobs::enqueue(&pool, &without_ai).await.unwrap().is_none());
    let claimed = claim().await;
    let (job_id, fence) = (claimed.id, claimed.fence);
    ai_job(&pool, &base, provider.clone())
        .run(claimed)
        .await
        .unwrap();
    assert!(jobs::complete(&pool, job_id, fence).await.unwrap());
    let first = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(first.target_sha, SHA_A);
    let stages: Vec<_> = first.results.iter().map(|r| r.stage.as_str()).collect();
    assert_eq!(stages, ["file_inventory", "manifest", "routes"]);
    assert!(candidates(&pool, id).await.is_empty());
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    let reserved: i64 = sqlx::query_scalar("SELECT count(*) FROM ai_usage")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(reserved, 0);

    ai_consents(&pool, owner, id).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    ai_job(&pool, &base, provider).run(claimed).await.unwrap();
    let second = current(&pool, owner, id).await.unwrap().unwrap();
    assert_ne!(second.snapshot_id, first.snapshot_id);
    assert_eq!(candidates(&pool, id).await.len(), 2);

    // After a withdrawal, asking again for the same SHA keeps the candidates already published.
    consent_row(&pool, owner, id, false).await;
    sqlx::query("DELETE FROM jobs")
        .execute(&pool)
        .await
        .unwrap();
    jobs::enqueue(&pool, &without_ai).await.unwrap().unwrap();
    let claimed = claim().await;
    ai_job(&pool, &base, Script::default())
        .run(claimed)
        .await
        .unwrap();
    let kept = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(kept.snapshot_id, second.snapshot_id);
    assert_eq!(entries(&base), 0, "workspace must be removed");
}

/// 지금 현재 게시 snapshot. job을 넣는 쪽이 읽는 기준선이다.
async fn latest(pool: &PgPool, owner: Uuid, id: Uuid) -> Option<Uuid> {
    current(pool, owner, id)
        .await
        .unwrap()
        .map(|c| c.snapshot_id)
}

/// job 없이 바로 게시할 snapshot.
fn snapshot(id: Uuid, sha: &str, config_hash: &str, candidates: Vec<NewCandidate>) -> NewSnapshot {
    NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: sha.into(),
        analyzer_version: ANALYZER_VERSION.into(),
        config_hash: config_hash.into(),
        job: None,
        results: vec![StageResult {
            stage: "manifest".into(),
            schema_version: "manifest-v1".into(),
            result: serde_json::json!({"manifests": [], "dependencies": [], "unsupported": []}),
        }],
        code_transfer_consent: None,
        candidates,
    }
}

async fn publish_now(pool: &PgPool, owner: Uuid, snapshot: &NewSnapshot) -> Uuid {
    let expected = latest(pool, owner, snapshot.project_id).await;
    match publish(pool, owner, snapshot, expected).await.unwrap() {
        Publish::Published(id) => id,
        other => panic!("not published: {other:?}"),
    }
}

/// #606(zaewc #634 리뷰): 증분 job이 넘긴 최초 분석이 시작하기 전에 더 새로운 SHA가 게시되면,
/// 넘겨받은 분석의 대상은 뒤처졌거나 갈라졌고 head가 아니므로 소스도 가져오지 않고 덮지도 않는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_handed_off_analysis_does_not_overwrite_a_newer_sha_published_before_it_starts(
    pool: PgPool,
) {
    let sha_d = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let a = publish_now(
        &pool,
        owner,
        &snapshot(id, SHA_A, EMPTY_CONFIG_HASH, vec![]),
    )
    .await;
    // 기준선 A에서 B로 되돌린 branch라 판단해 B의 최초 분석을 넘겼다.
    jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_B, Some(a)))
        .await
        .unwrap()
        .unwrap();
    // 그 job이 시작하기 전에 D가 push되어 먼저 게시됐다.
    let d = publish_now(
        &pool,
        owner,
        &snapshot(id, sha_d, EMPTY_CONFIG_HASH, vec![]),
    )
    .await;
    let claimed = claim(&pool).await;
    // B는 D의 조상이거나(뒤처짐) D와 갈라졌고, head는 D다.
    for comparison in [
        Comparison {
            is_ancestor: false,
            target_is_ancestor: true,
            commit_count: None,
        },
        Comparison {
            is_ancestor: false,
            target_is_ancestor: false,
            commit_count: None,
        },
    ] {
        let (mut job, fetches) = counting_job(&pool, &base, id, Race::None);
        job.ancestry = FixtureAncestry {
            comparison,
            head: Some(sha_d),
        };
        job.run(claimed.clone()).await.unwrap();
        assert_eq!(
            fetches.load(Ordering::SeqCst),
            0,
            "no source for a late job"
        );
        assert_eq!(latest(&pool, owner, id).await, Some(d));
    }
    // head를 읽지 못하면 판단하지 않고 재시도한다.
    let (mut job, fetches) = counting_job(&pool, &base, id, Race::None);
    job.ancestry.comparison.is_ancestor = false;
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!(
        (error.code, error.retryable),
        ("branch_head_unavailable", true)
    );
    assert_eq!(fetches.load(Ordering::SeqCst), 0);
    assert_eq!(latest(&pool, owner, id).await, Some(d));
    assert_eq!(entries(&base), 0);
}

/// #606(zaewc 2026-12-24 #613 사례): 같은 SHA에서 AI 없는 job이 도는 동안 AI job이 후보를
/// 게시하면, AI 없는 job은 `baseline_moved`로 지고 재시도에서 게시 없이 끝나 후보가 남는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn ai_candidates_survive_a_concurrent_analysis_without_ai_of_the_same_sha(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    jobs::enqueue(&pool, &new_job_without_ai(owner, id, 1, SHA_A, None))
        .await
        .unwrap()
        .unwrap();
    let claimed = claim(&pool).await;
    let with_candidates = snapshot(
        id,
        SHA_A,
        AI_CONFIG_HASH,
        vec![NewCandidate {
            id: "feature:1".into(),
            kind: CandidateKind::Feature,
            name: "Health check".into(),
            evidence: EvidenceLevel::Direct,
            references: 1,
            detail: serde_json::json!({}),
        }],
    );
    let race = Race::Publish {
        owner,
        snapshot: Box::new(with_candidates),
        expected: None,
    };
    let (job, fetches) = counting_job(&pool, &base, id, race);
    let error = job.run(claimed.clone()).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("baseline_moved", true));
    assert_eq!(fetches.load(Ordering::SeqCst), 1);
    assert_eq!(entries(&base), 0, "workspace must be removed");
    let kept = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(kept.config_hash, AI_CONFIG_HASH);

    // 재시도는 같은 SHA에 후보가 있는 게시를 보고 소스 없이 끝난다.
    let (job, fetches) = counting_job(&pool, &base, id, Race::None);
    job.run(claimed).await.unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 0);
    assert_eq!(latest(&pool, owner, id).await, Some(kept.snapshot_id));
    assert_eq!(candidates(&pool, id).await.len(), 1);
}

/// #606(zaewc 2026-12-24): 재활성화한 프로젝트는 generation이 바뀌어 같은 SHA를 다시 분석할 수
/// 있다. 같은 generation에서는 여전히 한 번만 넣는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_reactivated_project_can_analyse_the_same_sha_again(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let first = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    job(&pool, &base).run(first.clone()).await.unwrap();
    assert!(jobs::complete(&pool, first.id, first.fence).await.unwrap());
    // 정지했다가 보관 기한이 지나 snapshot이 지워진 뒤 다시 활성이 된다.
    for (generation, target) in [
        (1, ConnectionState::Suspended),
        (2, ConnectionState::Active),
    ] {
        let change = ConnectionTransition {
            project_id: id,
            owner_id: owner,
            generation,
            target,
        };
        assert!(transition_connection(&pool, &change).await.unwrap());
        if generation == 1 {
            assert_eq!(purge_blocked(&pool, Duration::ZERO).await.unwrap(), 1);
        }
    }
    assert_eq!(latest(&pool, owner, id).await, None);
    // 예전 generation의 키는 성공한 job에 막힌다.
    assert!(
        jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_A, None))
            .await
            .unwrap()
            .is_none()
    );
    let again = enqueue_and_claim(&pool, owner, id, 3, SHA_A).await;
    job(&pool, &base).run(again).await.unwrap();
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_A);
    assert_eq!(entries(&base), 0);
}
