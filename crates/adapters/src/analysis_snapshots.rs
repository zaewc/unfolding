//! 게시 snapshot 저장(#428, 스키마는 #114 합의). snapshot은 게시가 끝난 것만 남고 내용과
//! 식별은 바뀌지 않는다. 게시가 바꾸는 것은 프로젝트별 "현재 게시" 포인터뿐이고, 행은
//! 프로젝트 삭제 cascade나 `purge_blocked`로만 지워진다.
//!
//! 포인터는 compare-and-swap으로만 옮긴다(#606): 게시하는 쪽이 판단에 쓴 현재 게시를 넘기고,
//! 그 사이 다른 게시가 끼었으면 아무것도 쓰지 않는다. 늦게 끝난 오래된 분석이 더 새로운
//! 게시를 덮지 못한다.
//!
//! 쓰기와 읽기 모두 `projects::guard_project`를 거친다. 게시는 가드가 잡은 share lock 아래
//! 한 트랜잭션에서 하므로, 그 사이 차단(generation 증가)이 끼면 아무것도 쓰지 않고 이전
//! 게시가 그대로 남는다. 차단된 프로젝트의 snapshot은 읽을 수 없고, 차단 후 보관 기한이
//! 지나면 `purge_blocked`가 지운다(#101: 즉시 차단, 5일 안 삭제).

use std::time::Duration;

use serde_json::Value;
use sqlx::types::{Json, Uuid};
use sqlx::{PgPool, Postgres, Transaction};

use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};

use crate::analysis_review::{evidence_text, kind_text};
use crate::projects::guard_project;

/// 한 단계의 결과와 그 계약 버전(예: `manifest`, `manifest-v1`).
#[derive(Debug, Clone, PartialEq)]
pub struct StageResult {
    pub stage: String,
    pub schema_version: String,
    pub result: Value,
}

/// 게시할 snapshot. `generation`은 소스를 가져올 때 읽은 프로젝트 generation이다.
#[derive(Debug, Clone)]
pub struct NewSnapshot {
    pub project_id: Uuid,
    pub generation: i64,
    pub target_sha: String,
    pub analyzer_version: String,
    pub config_hash: String,
    /// 게시하는 job. 있으면 같은 트랜잭션에서 그 job이 아직 이 fence로 실행 중이고
    /// 취소 요청이 없는지 확인한다.
    pub job: Option<JobRef>,
    pub results: Vec<StageResult>,
    /// job 시작 시점의 프로젝트 코드 전송 동의 행(`project_code_transfer_consents.seq`, #558).
    /// 부여 사실의 증빙일 뿐 권한이 아니다. 호출 직전 확인은 `project_code_consent::permit`이 한다.
    /// 동의가 없었으면 `None`.
    pub code_transfer_consent: Option<i64>,
    /// 기능·기술 후보(#301). snapshot과 함께 저장하고 바꾸지 않는다.
    pub candidates: Vec<NewCandidate>,
}

/// 후보 하나. `detail`은 근거 참조만 담는다(코드 원문 없음).
#[derive(Debug, Clone)]
pub struct NewCandidate {
    pub id: String,
    pub kind: CandidateKind,
    pub name: String,
    pub evidence: EvidenceLevel,
    pub references: u32,
    pub detail: Value,
}

/// 실행 중인 job과 그 fence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobRef {
    pub id: Uuid,
    pub fence: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publish {
    /// 이 snapshot이 현재 게시가 되었다.
    Published(Uuid),
    /// 프로젝트가 차단되었거나 generation이 바뀌었거나 소유자가 아니다. 아무것도 쓰지 않았다.
    Fenced,
    /// job이 lease를 잃었거나 취소 요청을 받았다. 아무것도 쓰지 않았다.
    StaleJob,
    /// 현재 게시가 예상한 snapshot이 아니다(그 사이 다른 게시가 있었다). 아무것도 쓰지 않았다.
    /// 호출자는 현재 게시를 다시 읽고 다시 판단한다.
    BaselineMoved,
}

/// 현재 게시 snapshot과 그 단계 결과(단계 이름 순).
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub snapshot_id: Uuid,
    pub target_sha: String,
    pub analyzer_version: String,
    pub config_hash: String,
    pub results: Vec<StageResult>,
}

/// 프로젝트 guard와 job lease를 한 트랜잭션에서 확인한다. 막히면 `Fenced` 또는 `StaleJob`,
/// 통과하면 `None`이다. 게시와 소스 가져오기 전 펜스가 같은 판단을 쓴다(#377).
async fn denial(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    job: Option<JobRef>,
) -> Result<Option<Publish>, sqlx::Error> {
    if guard_project(tx, owner_id, project_id, generation)
        .await?
        .is_none()
    {
        return Ok(Some(Publish::Fenced));
    }
    if let Some(job) = job {
        let live: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM jobs
             WHERE id = $1 AND fence = $2 AND state = 'running' AND NOT cancel_requested
             FOR UPDATE",
        )
        .bind(job.id)
        .bind(job.fence)
        .fetch_optional(&mut **tx)
        .await?;
        if live.is_none() {
            return Ok(Some(Publish::StaleJob));
        }
    }
    Ok(None)
}

/// 소스 가져오기 전에 호출하는 펜스. 프로젝트가 차단되었거나 generation이 바뀌었거나 job이
/// lease를 잃었으면 `Fenced`/`StaleJob`을, 통과하면 `None`을 돌려준다. 아무것도 쓰지 않는다.
pub async fn fence(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    job: JobRef,
) -> Result<Option<Publish>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    denial(&mut tx, owner_id, project_id, generation, Some(job)).await
}

/// snapshot을 저장하고 현재 게시로 바꾼다. 같은 식별(프로젝트, SHA, 분석기 버전, 설정
/// hash)의 snapshot이 이미 있으면 불변이므로 결과를 다시 쓰지 않고 그것을 게시한다.
/// 어느 단계에서 실패해도 롤백되어 이전 게시가 유지된다.
///
/// `expected`는 호출자가 판단에 쓴 현재 게시 snapshot이다(`None`은 "게시 없음"). 지금 현재
/// 게시가 그것과 다르면 아무것도 쓰지 않고 `BaselineMoved`를 돌려준다. 확인과 교체는 포인터
/// 행을 잠근 한 트랜잭션에서 하고, 게시가 없을 때는 포인터 삽입이 충돌하면 진다.
pub async fn publish(
    pool: &PgPool,
    owner_id: Uuid,
    snapshot: &NewSnapshot,
    expected: Option<Uuid>,
) -> Result<Publish, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if let Some(denied) = denial(
        &mut tx,
        owner_id,
        snapshot.project_id,
        snapshot.generation,
        snapshot.job,
    )
    .await?
    {
        return Ok(denied);
    }
    let pointer: Option<Uuid> = sqlx::query_scalar(
        "SELECT snapshot_id FROM analysis_publications WHERE project_id = $1 FOR UPDATE",
    )
    .bind(snapshot.project_id)
    .fetch_optional(&mut *tx)
    .await?;
    if pointer != expected {
        return Ok(Publish::BaselineMoved);
    }
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO analysis_snapshots
             (project_id, target_sha, analyzer_version, config_hash, generation, job_id,
              code_transfer_consent_seq)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (project_id, target_sha, analyzer_version, config_hash) DO NOTHING
         RETURNING id",
    )
    .bind(snapshot.project_id)
    .bind(&snapshot.target_sha)
    .bind(&snapshot.analyzer_version)
    .bind(&snapshot.config_hash)
    .bind(snapshot.generation)
    .bind(snapshot.job.map(|job| job.id))
    .bind(snapshot.code_transfer_consent)
    .fetch_optional(&mut *tx)
    .await?;
    let id = match inserted {
        Some(id) => {
            insert_results(&mut tx, id, &snapshot.results).await?;
            insert_candidates(&mut tx, id, &snapshot.candidates).await?;
            id
        }
        None => {
            sqlx::query_scalar(
                "SELECT id FROM analysis_snapshots WHERE project_id = $1 AND target_sha = $2
                   AND analyzer_version = $3 AND config_hash = $4",
            )
            .bind(snapshot.project_id)
            .bind(&snapshot.target_sha)
            .bind(&snapshot.analyzer_version)
            .bind(&snapshot.config_hash)
            .fetch_one(&mut *tx)
            .await?
        }
    };
    // 행이 있으면 위에서 잠갔다. 없으면 동시에 첫 게시를 하는 쪽과 삽입에서 겨루고, 진 쪽은
    // 0행이라 롤백한다.
    let sql = match expected {
        Some(_) => {
            "UPDATE analysis_publications SET snapshot_id = $2, published_at = now()
             WHERE project_id = $1"
        }
        None => {
            "INSERT INTO analysis_publications (project_id, snapshot_id) VALUES ($1, $2)
             ON CONFLICT (project_id) DO NOTHING"
        }
    };
    let moved = sqlx::query(sql)
        .bind(snapshot.project_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if moved.rows_affected() != 1 {
        return Ok(Publish::BaselineMoved);
    }
    tx.commit().await?;
    Ok(Publish::Published(id))
}

async fn insert_results(
    tx: &mut Transaction<'_, Postgres>,
    snapshot_id: Uuid,
    results: &[StageResult],
) -> Result<(), sqlx::Error> {
    for result in results {
        sqlx::query(
            "INSERT INTO analysis_snapshot_results (snapshot_id, stage, schema_version, result)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(snapshot_id)
        .bind(&result.stage)
        .bind(&result.schema_version)
        .bind(Json(&result.result))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn insert_candidates(
    tx: &mut Transaction<'_, Postgres>,
    snapshot_id: Uuid,
    candidates: &[NewCandidate],
) -> Result<(), sqlx::Error> {
    for c in candidates {
        sqlx::query(
            "INSERT INTO analysis_candidates
                 (snapshot_id, candidate_id, kind, name, evidence, \"references\", detail)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(snapshot_id)
        .bind(&c.id)
        .bind(kind_text(c.kind))
        .bind(&c.name)
        .bind(evidence_text(c.evidence))
        .bind(
            i32::try_from(c.references)
                .map_err(|_| sqlx::Error::Protocol("candidate references out of range".into()))?,
        )
        .bind(Json(&c.detail))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// 소유자의 현재 게시 snapshot. 프로젝트가 없거나 남의 것이거나 차단되었거나 아직
/// 게시가 없으면 `None`이다(구분하지 않는다).
pub async fn current(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
) -> Result<Option<Published>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let generation: Option<i64> =
        sqlx::query_scalar("SELECT generation FROM projects WHERE id = $1 AND owner_id = $2")
            .bind(project_id)
            .bind(owner_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(generation) = generation else {
        return Ok(None);
    };
    if guard_project(&mut tx, owner_id, project_id, generation)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let head: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT s.id, s.target_sha, s.analyzer_version, s.config_hash
         FROM analysis_publications p JOIN analysis_snapshots s ON s.id = p.snapshot_id
         WHERE p.project_id = $1",
    )
    .bind(project_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((snapshot_id, target_sha, analyzer_version, config_hash)) = head else {
        return Ok(None);
    };
    let rows: Vec<(String, String, Json<Value>)> = sqlx::query_as(
        "SELECT stage, schema_version, result FROM analysis_snapshot_results
         WHERE snapshot_id = $1 ORDER BY stage",
    )
    .bind(snapshot_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let results = rows
        .into_iter()
        .map(|(stage, schema_version, Json(result))| StageResult {
            stage,
            schema_version,
            result,
        })
        .collect();
    Ok(Some(Published {
        snapshot_id,
        target_sha,
        analyzer_version,
        config_hash,
        results,
    }))
}

/// 활성이 아닌 상태(정지·연결 해제·삭제 중·삭제됨)로 `after`보다 오래 있었던 프로젝트의
/// snapshot을 지운다(결과와 게시 포인터는 cascade). 차단 시작 시각 `blocked_since`는 상태
/// 전이와 같은 트랜잭션에서 DB trigger가 기록하고 재활성화 때 지우므로, 차단 상태끼리의
/// 전이는 기한을 늘리지 않고 재활성화 뒤의 재차단은 새 기한을 시작한다. 한 문장이라 여러
/// worker가 함께 돌려도 안전하다.
pub async fn purge_blocked(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM analysis_snapshots s USING analysis_publications a, projects p
         WHERE s.project_id = a.project_id AND p.id = a.project_id
           AND p.connection_state <> 'active'
           AND a.blocked_since < now() - make_interval(secs => $1)",
    )
    .bind(after.as_secs_f64())
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
