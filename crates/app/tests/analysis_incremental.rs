//! `analysis_incremental` job (#574): 고정 SHA 두 개 사이에서 한 번 실행하면 기준선을 기록한 새
//! snapshot이 게시되고, 같은 SHA는 한 번만 게시되며, 기준선이 없거나 쓸 수 없으면 전체 분석
//! job으로 넘어가고, 실패·취소 뒤 작업 공간이 남지 않는다. AI 단계는 실행하지 않는다.
//! #606: 게시는 판단에 쓴 기준선이 아직 현재일 때만 하고, 늦게 끝난 오래된 job은 게시하지 않으며,
//! 이미 분석한 SHA로 되돌린 branch는 그 SHA를 다시 게시한다.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flate2::{Compression, write::GzEncoder};
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::{NewSnapshot, Publish, StageResult, current, publish};
use unfolding_adapters::jobs::{self, Claimed};
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_app::analysis_incremental::{
    Ancestry, BASE_SCHEMA_VERSION, BASE_STAGE, Comparison, DEFAULT_COMPARE_COMMIT_LIMIT,
    IncrementalAnalysis, JOB_KIND, new_job,
};
use unfolding_app::analysis_initial::{
    self, ANALYZER_VERSION, EMPTY_CONFIG_HASH, InitialAnalysis, Locator,
};
use unfolding_app::worker::JobError;
use unfolding_domain::ai::{ChatRequest, Completion, Provider, ProviderError};
use unfolding_domain::analysis::incremental::file_inventory::{self, FileInventory};
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, FetchError, InstallationToken, SourceLimits,
};

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// 파일 목록이 결과 상한을 넘는 저장소의 SHA.
const SHA_BIG: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccc";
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

/// 정해진 비교 결과와 branch head를 주고 호출 수를 센다. `head`가 `None`이면 head를 읽지
/// 못한다(재시도 가능한 오류).
struct FixtureAncestry {
    comparison: Comparison,
    head: Option<&'static str>,
    calls: Arc<AtomicUsize>,
}

impl Ancestry for FixtureAncestry {
    async fn compare(
        &self,
        _project_id: Uuid,
        _base_sha: &str,
        _target_sha: &str,
    ) -> Result<Comparison, JobError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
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

/// 소스를 가져오는 도중 끼어드는 일.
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

/// fixture 저장소를 돌려주고 fetch 수를 센다. SHA_DOWN은 공급자 장애로 실패한다.
struct FixtureSource {
    pool: PgPool,
    project_id: Uuid,
    fetches: Arc<AtomicUsize>,
    race: Race,
}

impl CommitArchiveSource for FixtureSource {
    async fn fetch(
        &self,
        commit: &CommitRef,
        _token: &InstallationToken,
        _max_bytes: u64,
    ) -> Result<Vec<u8>, FetchError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if commit.sha() == SHA_DOWN {
            return Err(FetchError::Unavailable);
        }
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
        if commit.sha() == SHA_BIG {
            return Ok(big_archive());
        }
        Ok(archive())
    }
}

/// 넘겨받은 최초 분석을 돌릴 때 쓴다. AI 단계를 설정하지 않으므로 불리지 않는다.
struct NoProvider;

impl Provider for NoProvider {
    async fn complete(&self, _request: &ChatRequest) -> Result<Completion, ProviderError> {
        unreachable!("no AI stage is configured")
    }
}

const PACKAGE_JSON: &str = r#"{"name":"fixture","dependencies":{"express":"^5.0.0"}}"#;
const SERVER_JS: &str = "const express = require(\"express\");\nconst app = express();\napp.get(\"/health\", (req, res) => res.send(\"ok\"));\n";

fn archive() -> Vec<u8> {
    tar_gz(&[
        ("repo-sha/package.json".into(), PACKAGE_JSON.as_bytes()),
        ("repo-sha/src/server.js".into(), SERVER_JS.as_bytes()),
    ])
}

/// 파일 목록이 1 MB를 넘는 저장소(약 270바이트 × 4000개). 내용은 비어 있고 경로만 길다.
fn big_archive() -> Vec<u8> {
    let files: Vec<(String, &[u8])> = (0..4000)
        .map(|i| {
            (
                format!("repo-sha/d/{i:05}-{}.txt", "x".repeat(190)),
                &b""[..],
            )
        })
        .collect();
    tar_gz(&files)
}

fn tar_gz(files: &[(String, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (path, data) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(data.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, path, *data).unwrap();
    }
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&tar.into_inner().unwrap()).unwrap();
    gzip.finish().unwrap()
}

fn workspace_base() -> PathBuf {
    let base = std::env::temp_dir().join(format!("unfolding-incremental-{}", Uuid::new_v4()));
    std::fs::create_dir(&base).unwrap();
    base
}

fn entries(base: &Path) -> usize {
    std::fs::read_dir(base).unwrap().count()
}

struct Counters {
    compares: Arc<AtomicUsize>,
    fetches: Arc<AtomicUsize>,
}

fn job(
    pool: &PgPool,
    base: &Path,
    project_id: Uuid,
    comparison: Comparison,
    race: Race,
) -> (
    IncrementalAnalysis<FixtureLocator, FixtureAncestry, FixtureSource>,
    Counters,
) {
    let counters = Counters {
        compares: Arc::new(AtomicUsize::new(0)),
        fetches: Arc::new(AtomicUsize::new(0)),
    };
    let job = IncrementalAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        ancestry: FixtureAncestry {
            comparison,
            head: None,
            calls: counters.compares.clone(),
        },
        source: FixtureSource {
            pool: pool.clone(),
            project_id,
            fetches: counters.fetches.clone(),
            race,
        },
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
        compare_commit_limit: DEFAULT_COMPARE_COMMIT_LIMIT,
    };
    (job, counters)
}

const ANCESTOR: Comparison = Comparison {
    is_ancestor: true,
    target_is_ancestor: false,
    commit_count: Some(3),
};

/// 대상이 기준선의 조상이다(뒤처짐).
const BEHIND: Comparison = Comparison {
    is_ancestor: false,
    target_is_ancestor: true,
    commit_count: None,
};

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

/// 지금 현재 게시 snapshot.
async fn latest(pool: &PgPool, owner: Uuid, id: Uuid) -> Option<Uuid> {
    current(pool, owner, id)
        .await
        .unwrap()
        .map(|c| c.snapshot_id)
}

/// 파일 목록(#411)이 있는, job 없이 바로 게시할 snapshot.
fn snapshot(id: Uuid, sha: &str, version: &str) -> NewSnapshot {
    let inventory = StageResult {
        stage: file_inventory::STAGE.into(),
        schema_version: file_inventory::CONTRACT_VERSION.into(),
        result: serde_json::json!({
            "file_count": 1,
            "files": [{"path": "package.json", "blob_sha": "a".repeat(40)}],
        }),
    };
    snapshot_with(id, sha, version, Some(inventory))
}

/// `inventory`가 `None`이면 파일 목록 단계가 없다(#411 전 snapshot).
fn snapshot_with(
    id: Uuid,
    sha: &str,
    version: &str,
    inventory: Option<StageResult>,
) -> NewSnapshot {
    NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: sha.into(),
        analyzer_version: version.into(),
        config_hash: EMPTY_CONFIG_HASH.into(),
        job: None,
        results: std::iter::once(StageResult {
            stage: "manifest".into(),
            schema_version: "manifest-v1".into(),
            result: serde_json::json!({"manifests": [], "dependencies": [], "unsupported": []}),
        })
        .chain(inventory)
        .collect(),
        code_transfer_consent: None,
        candidates: Vec::new(),
    }
}

/// 파일 목록이 있는 기준선 snapshot을 바로 게시한다.
async fn publish_baseline(pool: &PgPool, owner: Uuid, id: Uuid, sha: &str, version: &str) -> Uuid {
    publish_snapshot(pool, owner, id, &snapshot(id, sha, version)).await
}

async fn publish_snapshot(pool: &PgPool, owner: Uuid, id: Uuid, snapshot: &NewSnapshot) -> Uuid {
    let expected = latest(pool, owner, id).await;
    match publish(pool, owner, snapshot, expected).await.unwrap() {
        Publish::Published(snapshot_id) => snapshot_id,
        other => panic!("baseline not published: {other:?}"),
    }
}

async fn claim(pool: &PgPool, kind: &str) -> Claimed {
    jobs::claim(pool, &[kind.to_owned()], Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap()
}

/// push 처리처럼 현재 게시를 읽어 job을 넣고 가져온다.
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
    claim(pool, JOB_KIND).await
}

async fn snapshots_for(pool: &PgPool, id: Uuid, sha: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM analysis_snapshots WHERE project_id = $1 AND target_sha = $2",
    )
    .bind(id)
    .bind(sha)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn queued_initial(pool: &PgPool, id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT payload->>'sha' FROM jobs
         WHERE project_id = $1 AND kind = $2 AND state = 'queued' ORDER BY created_at",
    )
    .bind(id)
    .bind(analysis_initial::JOB_KIND)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn one_run_between_two_shas_publishes_a_snapshot_with_its_baseline(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let baseline = publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed).await.unwrap();

    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_B);
    assert_eq!(published.analyzer_version, ANALYZER_VERSION);
    let stages: Vec<&str> = published.results.iter().map(|r| r.stage.as_str()).collect();
    assert_eq!(
        stages,
        ["file_inventory", "incremental_base", "manifest", "routes"]
    );
    let recorded = published
        .results
        .iter()
        .find(|r| r.stage == BASE_STAGE)
        .unwrap();
    assert_eq!(recorded.schema_version, BASE_SCHEMA_VERSION);
    assert_eq!(
        recorded.result,
        serde_json::json!({
            "base_sha": SHA_A,
            "base_snapshot_id": baseline.to_string(),
            "decision_reason": "ancestor_within_limit",
            "reuse_blob_cache": true,
        })
    );
    // 대상 SHA의 소스로 단계를 실행했다.
    let routes = published
        .results
        .iter()
        .find(|r| r.stage == "routes")
        .unwrap();
    assert_eq!(routes.result["routes"][0]["path"], "/health");
    // 다음 증분 분석이 비교할 대상 SHA의 파일 목록.
    let inventory = published
        .results
        .iter()
        .find(|r| r.stage == file_inventory::STAGE)
        .unwrap();
    let files = FileInventory::files_from(&inventory.schema_version, &inventory.result).unwrap();
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["package.json", "src/server.js"]);
    assert_eq!(counters.compares.load(Ordering::SeqCst), 1);
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 1);
    assert!(queued_initial(&pool, id).await.is_empty());
    assert_eq!(entries(&base), 0, "workspace must be removed");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_same_project_sha_and_version_publishes_once(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let baseline = publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    // 대기·실행 중인 같은 job은 다시 들어가지 않는다.
    assert!(
        jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_B, Some(baseline)))
            .await
            .unwrap()
            .is_none()
    );
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed.clone()).await.unwrap();
    // 같은 job이 다시 실행되어도(재시도) 기준선이 이미 대상 SHA라 판단이 `Noop`(같은 SHA)이 되어
    // 소스도 가져오지 않고 게시도, 전체 분석 넘김도 하지 않는다.
    job.run(claimed.clone()).await.unwrap();
    assert!(
        jobs::complete(&pool, claimed.id, claimed.fence)
            .await
            .unwrap()
    );
    // 성공한 job이 있어도 다시 들어가지 않는다.
    assert!(
        jobs::enqueue(&pool, &new_job(owner, id, 1, SHA_B, Some(baseline)))
            .await
            .unwrap()
            .is_none()
    );

    assert_eq!(snapshots_for(&pool, id, SHA_B).await, 1);
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 1);
    assert!(queued_initial(&pool, id).await.is_empty());
    assert_eq!(entries(&base), 0);
}

/// 전체 분석으로 넘겼을 때: 이 job은 게시·비교·소스 요청 없이 같은 SHA의 최초 분석 job만 넣는다.
async fn assert_handed_off(pool: &PgPool, id: Uuid, base: &Path, counters: &Counters) {
    assert_eq!(queued_initial(pool, id).await, [SHA_B]);
    assert_eq!(snapshots_for(pool, id, SHA_B).await, 0);
    assert_eq!(
        counters.fetches.load(Ordering::SeqCst),
        0,
        "no source for a hand-off"
    );
    assert_eq!(entries(base), 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_missing_baseline_queues_the_full_analysis(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed).await.unwrap();
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);
    assert_eq!(
        counters.compares.load(Ordering::SeqCst),
        0,
        "no compare without a baseline"
    );
    assert_handed_off(&pool, id, &base, &counters).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_rewritten_history_queues_the_full_analysis(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let kept = publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    // 강제 push로 기준선이 대상의 조상이 아니다.
    let rewritten = Comparison {
        is_ancestor: false,
        target_is_ancestor: false,
        commit_count: None,
    };
    let (job, counters) = job(&pool, &base, id, rewritten, Race::None);
    job.run(claimed).await.unwrap();
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.snapshot_id, kept, "the baseline stays published");
    assert_handed_off(&pool, id, &base, &counters).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_older_analyzer_version_queues_the_full_analysis(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    publish_baseline(&pool, owner, id, SHA_A, "analysis-v0").await;
    // 예전 분석기 버전에서 같은 SHA의 최초 분석이 이미 성공했어도 새 버전 분석을 막지 않는다.
    // 키에 버전이 없으면 새 job의 키가 이 성공 행(버전 없는 이전 형식)과 겹쳐 들어가지 않는다.
    sqlx::query(
        "INSERT INTO jobs (kind, project_id, owner_id, dedupe_key, state, finished_at)
         VALUES ($1, $2, $3, $4, 'succeeded', now())",
    )
    .bind(analysis_initial::JOB_KIND)
    .bind(id)
    .bind(owner)
    .bind(format!("analysis:{id}:{SHA_B}"))
    .execute(&pool)
    .await
    .unwrap();
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed).await.unwrap();
    // 버전이 달라도 뒤처졌는지 알아야 해서 비교한다(#606).
    assert_eq!(counters.compares.load(Ordering::SeqCst), 1);
    assert_handed_off(&pool, id, &base, &counters).await;
}

/// #606: 같은 기준선에서 시작한 두 job 중 나중에 끝난 오래된 job은 먼저 게시된 더 새로운
/// snapshot을 덮지 않는다. 진 job은 아무것도 게시하지 않고 작업 공간을 지우며 재시도하고, 다시
/// 판단하면 뒤처진 대상이라 게시 없이 끝난다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_late_publish_does_not_overwrite_a_newer_snapshot_from_the_same_baseline(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let a = publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    // B를 분석하는 동안 같은 기준선 A에서 시작한 C의 job이 먼저 게시한다.
    let newer = Race::Publish {
        owner,
        snapshot: Box::new(snapshot(id, SHA_C, ANALYZER_VERSION)),
        expected: Some(a),
    };
    let (late, counters) = job(&pool, &base, id, ANCESTOR, newer);
    let error = late.run(claimed.clone()).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("baseline_moved", true));
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 1);
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_C);
    assert_eq!(snapshots_for(&pool, id, SHA_B).await, 0);
    assert_eq!(entries(&base), 0, "workspace must be removed");

    // 재시도: 기준선이 C이고 B는 C의 조상이며 head는 C다.
    let (mut retry, counters) = job(&pool, &base, id, BEHIND, Race::None);
    retry.ancestry.head = Some(SHA_C);
    retry.run(claimed).await.unwrap();
    assert_eq!(counters.compares.load(Ordering::SeqCst), 1);
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        published.snapshot_id
    );
    assert_eq!(snapshots_for(&pool, id, SHA_B).await, 0);
    assert!(queued_initial(&pool, id).await.is_empty());
}

/// #606(zaewc #634 리뷰): 분석기 버전이 바뀐 직후에도 늦게 끝난 오래된 job은 전체 분석으로
/// 넘어가지 않고 게시 없이 끝난다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn with_a_changed_analyzer_version_a_late_older_job_does_not_publish(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let kept = publish_baseline(&pool, owner, id, SHA_C, "analysis-v0").await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (mut late, counters) = job(&pool, &base, id, BEHIND, Race::None);
    late.ancestry.head = Some(SHA_C);
    late.run(claimed).await.unwrap();
    assert_eq!(counters.compares.load(Ordering::SeqCst), 1);
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 0);
    assert!(queued_initial(&pool, id).await.is_empty());
    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        kept
    );
}

/// 뒤처진 대상인데 branch head를 읽지 못하면 판단하지 않고 재시도한다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_unreadable_branch_head_retries_without_deciding(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    publish_baseline(&pool, owner, id, SHA_C, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job, counters) = job(&pool, &base, id, BEHIND, Race::None);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!(
        (error.code, error.retryable),
        ("branch_head_unavailable", true)
    );
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 0);
    assert!(queued_initial(&pool, id).await.is_empty());
}

/// 넘겨받은 최초 분석을 돌릴 job. AI 단계 없이 manifest·routes만 게시한다.
fn initial(
    pool: &PgPool,
    base: &Path,
    comparison: Comparison,
    head: &'static str,
) -> InitialAnalysis<FixtureLocator, FixtureAncestry, FixtureSource, NoProvider> {
    InitialAnalysis {
        pool: pool.clone(),
        locator: FixtureLocator,
        ancestry: FixtureAncestry {
            comparison,
            head: Some(head),
            calls: Arc::new(AtomicUsize::new(0)),
        },
        source: FixtureSource {
            pool: pool.clone(),
            project_id: Uuid::nil(),
            fetches: Arc::new(AtomicUsize::new(0)),
            race: Race::None,
        },
        limits: SourceLimits::default(),
        workspace_base: base.to_path_buf(),
        interpretation: None,
    }
}

async fn finish(pool: &PgPool, claimed: &Claimed) {
    assert!(
        jobs::complete(pool, claimed.id, claimed.fence)
            .await
            .unwrap()
    );
}

/// #606(zaewc 2026-12-24): force push로 branch를 이미 분석한 이전 SHA로 되돌리면, 그 SHA의
/// 증분·최초 분석이 이미 성공했어도 다시 판단해 그 SHA가 현재 게시가 된다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_branch_rewound_to_an_analysed_sha_republishes_it(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    // A의 최초 분석.
    jobs::enqueue(&pool, &analysis_initial::new_job(owner, id, 1, SHA_A, None))
        .await
        .unwrap()
        .unwrap();
    let first = claim(&pool, analysis_initial::JOB_KIND).await;
    initial(&pool, &base, ANCESTOR, SHA_A)
        .run(first.clone())
        .await
        .unwrap();
    finish(&pool, &first).await;
    let a = current(&pool, owner, id)
        .await
        .unwrap()
        .unwrap()
        .snapshot_id;
    // A의 push가 한 번 더 와도(A가 기준선) 판단은 같은 SHA라 게시 없이 끝난다.
    let again = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let (job_a, _) = job(&pool, &base, id, ANCESTOR, Race::None);
    job_a.run(again.clone()).await.unwrap();
    finish(&pool, &again).await;
    // B로 증분 분석.
    let push_b = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job_b, _) = job(&pool, &base, id, ANCESTOR, Race::None);
    job_b.run(push_b.clone()).await.unwrap();
    finish(&pool, &push_b).await;
    assert_eq!(
        current(&pool, owner, id).await.unwrap().unwrap().target_sha,
        SHA_B
    );

    // A로 되돌린 push: A는 B의 조상이고 head다.
    let rewound = enqueue_and_claim(&pool, owner, id, 1, SHA_A).await;
    let (mut job_rewound, counters) = job(&pool, &base, id, BEHIND, Race::None);
    job_rewound.ancestry.head = Some(SHA_A);
    job_rewound.run(rewound.clone()).await.unwrap();
    finish(&pool, &rewound).await;
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(queued_initial(&pool, id).await, [SHA_A]);

    let full = claim(&pool, analysis_initial::JOB_KIND).await;
    initial(&pool, &base, BEHIND, SHA_A)
        .run(full)
        .await
        .unwrap();
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_A);
    assert_eq!(
        published.snapshot_id, a,
        "the same snapshot is published again"
    );
    assert_eq!(entries(&base), 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn failures_keep_the_baseline_and_leave_no_workspace(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let kept = publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;

    // 소스를 가져오지 못하면 재시도 가능한 오류다.
    let unavailable = enqueue_and_claim(&pool, owner, id, 1, SHA_DOWN).await;
    let (down, _) = job(&pool, &base, id, ANCESTOR, Race::None);
    let error = down.run(unavailable.clone()).await.unwrap_err();
    assert_eq!(
        (error.code, error.retryable),
        ("source_provider_unavailable", true)
    );
    jobs::cancel(&pool, unavailable.id).await.unwrap();
    assert_eq!(entries(&base), 0);

    // 소스를 작업 공간에 푼 뒤 차단되면 게시하지 않고 작업 공간을 지운다.
    let fenced = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (racing, counters) = job(&pool, &base, id, ANCESTOR, Race::Fence);
    let error = racing.run(fenced).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("project_fenced", false));
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 1);

    assert_eq!(snapshots_for(&pool, id, SHA_B).await, 0);
    assert_eq!(
        entries(&base),
        0,
        "workspace must be removed after a failure"
    );
    // 차단된 프로젝트는 `current`가 감추므로 게시 포인터를 직접 본다.
    let pointer: Uuid =
        sqlx::query_scalar("SELECT snapshot_id FROM analysis_publications WHERE project_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pointer, kept);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_cancelled_job_never_reaches_the_source(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    assert!(jobs::cancel(&pool, claimed.id).await.unwrap());
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    let error = job.run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("stale_job", false));
    assert_eq!(counters.compares.load(Ordering::SeqCst), 0);
    assert_eq!(counters.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(snapshots_for(&pool, id, SHA_B).await, 0);
    assert_eq!(entries(&base), 0);
}

/// #411: 기준선에 파일 목록 단계가 없거나(이 단계 전 snapshot) 생략 표시만 있으면 비교할 수 없어
/// 판단이 증분이어도 전체 분석으로 넘긴다.
async fn assert_full_without_a_file_list(pool: PgPool, inventory: Option<StageResult>) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    let baseline = snapshot_with(id, SHA_A, ANALYZER_VERSION, inventory);
    let kept = publish_snapshot(&pool, owner, id, &baseline).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_B).await;
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed).await.unwrap();
    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.snapshot_id, kept, "the baseline stays published");
    assert_handed_off(&pool, id, &base, &counters).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_baseline_without_a_file_list_queues_the_full_analysis(pool: PgPool) {
    assert_full_without_a_file_list(pool, None).await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_baseline_with_an_omitted_file_list_queues_the_full_analysis(pool: PgPool) {
    let omitted = StageResult {
        stage: file_inventory::STAGE.into(),
        schema_version: file_inventory::CONTRACT_VERSION.into(),
        result: serde_json::json!({"file_count": 20000, "omitted": "too_large"}),
    };
    assert_full_without_a_file_list(pool, Some(omitted)).await;
}

/// #411: 파일 목록이 결과 상한을 넘어도 분석은 실패하지 않고 생략 표시와 함께 게시되며, 그 다음
/// 분석은 비교할 목록이 없어 전체 분석으로 넘어간다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_oversized_file_list_is_published_as_omitted_and_the_next_run_goes_full(pool: PgPool) {
    let base = workspace_base();
    let (owner, id) = project(&pool).await;
    publish_baseline(&pool, owner, id, SHA_A, ANALYZER_VERSION).await;
    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_BIG).await;
    let (job, counters) = job(&pool, &base, id, ANCESTOR, Race::None);
    job.run(claimed).await.unwrap();

    let published = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(published.target_sha, SHA_BIG);
    let inventory = published
        .results
        .iter()
        .find(|r| r.stage == file_inventory::STAGE)
        .unwrap();
    assert_eq!(
        inventory.result,
        serde_json::json!({"file_count": 4000, "omitted": "too_large"})
    );
    assert_eq!(entries(&base), 0);

    let claimed = enqueue_and_claim(&pool, owner, id, 1, SHA_C).await;
    job.run(claimed).await.unwrap();
    assert_eq!(queued_initial(&pool, id).await, [SHA_C]);
    assert_eq!(snapshots_for(&pool, id, SHA_C).await, 0);
    assert_eq!(
        counters.fetches.load(Ordering::SeqCst),
        1,
        "no source for a hand-off"
    );
    assert_eq!(entries(&base), 0);
}
