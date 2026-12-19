//! Analysis Review 읽기(#301): 현재 게시 snapshot의 후보와 프로젝트의 override.
//! 호출자가 고정한 generation으로 `guard_project`를 거친다(차단되면 `None`/`Fenced`).
//! 쓰기(`append`)는 같은 트랜잭션에서 프로젝트별 잠금을 잡고 현재 후보로 검증한 뒤 추가한다.
//! 이름·메모 원문은 어디에도 기록하지 않는다.

use sqlx::types::{Json, Uuid};
use sqlx::{PgPool, Postgres, Transaction};
use unfolding_domain::analysis::review::{
    Candidate, CandidateKind, Decision, EvidenceLevel, Override, OverrideError, validate,
};

use crate::learning_paths::guarded;

/// 읽기 결과. 게시가 아직 없으면 `snapshot`은 `None`이고 후보는 비어 있다. override는
/// 후보와 상관없이 항상 돌려준다(사라진 대상도 지우지 않는다).
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewData {
    pub snapshot: Option<(Uuid, String)>,
    pub candidates: Vec<Candidate>,
    pub overrides: Vec<Override>,
}

pub(crate) fn kind_text(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Feature => "feature",
        CandidateKind::Technology => "technology",
    }
}

pub(crate) fn evidence_text(level: EvidenceLevel) -> &'static str {
    match level {
        EvidenceLevel::Direct => "direct",
        EvidenceLevel::Partial => "partial",
        EvidenceLevel::Insufficient => "insufficient",
    }
}

type CandidateRow = (String, String, String, String, i32);

pub(crate) async fn candidates(
    tx: &mut Transaction<'static, Postgres>,
    project_id: Uuid,
) -> Result<Option<(Uuid, String, Vec<Candidate>)>, sqlx::Error> {
    let head: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT s.id, s.target_sha FROM analysis_publications a
         JOIN analysis_snapshots s ON s.id = a.snapshot_id WHERE a.project_id = $1",
    )
    .bind(project_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((snapshot_id, sha)) = head else {
        return Ok(None);
    };
    // Byte order of the id, independent of the database collation.
    let rows: Vec<CandidateRow> = sqlx::query_as(
        "SELECT candidate_id, kind, name, evidence, \"references\" FROM analysis_candidates
         WHERE snapshot_id = $1 ORDER BY candidate_id COLLATE \"C\"",
    )
    .bind(snapshot_id)
    .fetch_all(&mut **tx)
    .await?;
    let bad = || sqlx::Error::Protocol("invalid analysis_candidates row".into());
    let list = rows
        .into_iter()
        .map(|(id, kind, name, evidence, references)| {
            let kind = serde_json::from_value(kind.into()).map_err(|_| bad())?;
            let evidence = serde_json::from_value(evidence.into()).map_err(|_| bad())?;
            let references = u32::try_from(references).map_err(|_| bad())?;
            Ok(Candidate {
                id,
                kind,
                name,
                evidence,
                references,
            })
        })
        .collect::<Result<_, sqlx::Error>>()?;
    Ok(Some((snapshot_id, sha, list)))
}

async fn overrides(
    tx: &mut Transaction<'static, Postgres>,
    project_id: Uuid,
) -> Result<Vec<Override>, sqlx::Error> {
    let rows: Vec<(String, String, Json<Decision>)> = sqlx::query_as(
        "SELECT target, seen_name, decision FROM review_overrides
         WHERE project_id = $1 ORDER BY id",
    )
    .bind(project_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(target, seen_name, Json(decision))| Override {
            target,
            seen_name,
            decision,
        })
        .collect())
}

/// 현재 게시 snapshot의 후보와 프로젝트의 override(기록 순서). 가드에 막히면 `None`이다.
pub async fn read(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
) -> Result<Option<ReviewData>, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(None);
    };
    let head = candidates(&mut tx, project_id).await?;
    let overrides = overrides(&mut tx, project_id).await?;
    tx.commit().await?;
    let (snapshot, candidates) = match head {
        Some((id, sha, list)) => (Some((id, sha)), list),
        None => (None, Vec::new()),
    };
    Ok(Some(ReviewData {
        snapshot,
        candidates,
        overrides,
    }))
}

/// `append`의 결과. `Fenced`는 가드에 막혀 아무것도 쓰지 않았다는 뜻이다.
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    Fenced,
    Rejected(OverrideError),
    Saved(ReviewData),
}

/// 판정 하나를 추가한다. 가드 뒤 프로젝트별 advisory 잠금으로 쓰기를 직렬화하므로, 동시에
/// 들어온 병합이 서로를 보지 못해 순환을 만들 수 없다. 대상·병합 대상은 현재 게시 snapshot의
/// 후보여야 한다. 거부되면 아무것도 쓰지 않는다. 저장 뒤의 읽기 결과를 돌려준다.
pub async fn append(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    value: &Override,
) -> Result<Written, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(Written::Fenced);
    };
    // `FOR SHARE` of the guard does not exclude other writers; this lock does. It is
    // taken after the guard everywhere, so no lock cycle with the Project row.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 301))")
        .bind(project_id.to_string())
        .execute(&mut *tx)
        .await?;
    let head = candidates(&mut tx, project_id).await?;
    let mut existing = overrides(&mut tx, project_id).await?;
    let (snapshot, candidates) = match head {
        Some((id, sha, list)) => (Some((id, sha)), list),
        None => (None, Vec::new()),
    };
    if let Err(error) = validate(&candidates, &existing, value) {
        return Ok(Written::Rejected(error));
    }
    sqlx::query(
        "INSERT INTO review_overrides (project_id, author_id, target, seen_name, decision)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(project_id)
    .bind(owner_id)
    .bind(&value.target)
    .bind(&value.seen_name)
    .bind(Json(&value.decision))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    existing.push(value.clone());
    Ok(Written::Saved(ReviewData {
        snapshot,
        candidates,
        overrides: existing,
    }))
}

/// 기능 후보 하나의 흐름 읽기(#272, contracts/code-flow.md). 이름과 `detail`은 기록하지 않는다.
#[derive(Clone, PartialEq)]
pub struct FeatureFlow {
    pub snapshot_id: Uuid,
    pub target_sha: String,
    /// 프로젝트의 현재 게시 snapshot인지.
    pub current: bool,
    pub name: String,
    pub evidence: EvidenceLevel,
    pub detail: serde_json::Value,
}

/// 게시 snapshot(`snapshot`이 없으면 현재 게시)의 기능 후보 `candidate_id`. 가드에 막히면 `None`,
/// 게시가 없거나 그 프로젝트의 snapshot·기능 후보가 아니면 `Some(None)`이다.
pub async fn feature_flow(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    candidate_id: &str,
    snapshot: Option<Uuid>,
) -> Result<Option<Option<FeatureFlow>>, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(None);
    };
    type Row = (Uuid, String, bool, String, String, Json<serde_json::Value>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.target_sha, s.id = a.snapshot_id, c.name, c.evidence, c.detail
         FROM analysis_publications a
         JOIN analysis_snapshots s
           ON s.project_id = a.project_id AND s.id = COALESCE($2, a.snapshot_id)
         JOIN analysis_candidates c ON c.snapshot_id = s.id
         WHERE a.project_id = $1 AND c.candidate_id = $3 AND c.kind = 'feature'",
    )
    .bind(project_id)
    .bind(snapshot)
    .bind(candidate_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some((snapshot_id, target_sha, current, name, evidence, Json(detail))) = row else {
        return Ok(Some(None));
    };
    let evidence = serde_json::from_value(evidence.into())
        .map_err(|_| sqlx::Error::Protocol("invalid analysis_candidates row".into()))?;
    Ok(Some(Some(FeatureFlow {
        snapshot_id,
        target_sha,
        current,
        name,
        evidence,
        detail,
    })))
}
