//! 학습 경로와 레슨 진척 저장(#434). 레슨 본문(#52)과 코드 발췌는 두지 않는다.
//!
//! 경로는 게시 snapshot 하나에 묶여 불변이고 snapshot과 함께 지워진다. 진척은
//! 사용자·프로젝트·개념 키별 `LessonProgress`라 snapshot이 바뀌어도 남고, 기능·기술 경로가
//! 공유한다(domain-model.md 불변 조건 4·5). 모든 읽기·쓰기는 `projects::guard_project`가 잡은
//! share lock 아래 한 트랜잭션에서 하므로, 그 사이 차단(generation 증가)이 끼면 아무것도
//! 읽거나 쓰지 않는다. 오류에는 ID·개념 키를 싣지 않는다.

use std::collections::BTreeMap;
use std::time::Duration;

use sqlx::types::{Json, Uuid};
use sqlx::{PgPool, Postgres, Transaction};
use unfolding_domain::learning::mastery::{LessonProgress, Stage, TransitionError};
use unfolding_domain::learning::path::{FeaturePath, TechnologyPath};

use crate::projects::guard_project;

/// 한 프로젝트의 현재 경로와 세션 사용자의 진척.
#[derive(Debug, Clone, PartialEq)]
pub struct Learning {
    /// 현재 게시 snapshot과 그 SHA. 게시가 없으면 `None`이고 경로도 비어 있다.
    pub snapshot: Option<(Uuid, String)>,
    /// `subject` 오름차순.
    pub features: Vec<FeaturePath>,
    /// `subject` 오름차순.
    pub technologies: Vec<TechnologyPath>,
    /// 개념 키별 진척.
    pub progress: BTreeMap<String, LessonProgress>,
}

/// 진척 기록 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum Recorded {
    Saved(LessonProgress),
    /// 도메인 전이가 거부했다. 아무것도 쓰지 않았다.
    Rejected(TransitionError),
    /// 현재 게시 경로에 없는 개념이다. 아무것도 쓰지 않았다.
    UnknownConcept,
    /// 프로젝트가 차단되었거나 generation이 바뀌었거나 소유자가 아니다.
    Fenced,
}

pub(crate) async fn guarded(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
) -> Result<Option<Transaction<'static, Postgres>>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    Ok(guard_project(&mut tx, owner_id, project_id, generation)
        .await?
        .map(|_| tx))
}

/// snapshot 하나에서 만든 경로를 저장한다. 그 snapshot의 경로가 이미 있으면 불변이므로
/// 다시 쓰지 않는다. `false`는 가드에 막혀 아무것도 쓰지 않았다는 뜻이다. snapshot은 같은
/// 프로젝트의 것이어야 한다(FK).
pub async fn save_paths(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    snapshot_id: Uuid,
    features: &[FeaturePath],
    technologies: &[TechnologyPath],
) -> Result<bool, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(false);
    };
    let sql = "SELECT EXISTS (SELECT 1 FROM learning_paths WHERE snapshot_id = $1)";
    let exists: bool = sqlx::query_scalar(sql)
        .bind(snapshot_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        let rows = features
            .iter()
            .map(|p| ("feature", &p.feature_id, serde_json::to_value(p)))
            .chain(
                technologies
                    .iter()
                    .map(|p| ("technology", &p.technology, serde_json::to_value(p))),
            );
        for (kind, subject, path) in rows {
            let path = path.map_err(|_| sqlx::Error::Protocol("invalid learning path".into()))?;
            sqlx::query(
                "INSERT INTO learning_paths (snapshot_id, project_id, kind, subject, path)
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
            )
            .bind(snapshot_id)
            .bind(project_id)
            .bind(kind)
            .bind(subject)
            .bind(Json(path))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}

fn stage_text(stage: Stage) -> &'static str {
    match stage {
        Stage::NotStarted => "not_started",
        Stage::Learning => "learning",
        Stage::Practiced => "practiced",
        Stage::Verified => "verified",
    }
}

fn restore(
    (stage, version, last_verified): (String, Option<String>, Option<String>),
) -> Result<LessonProgress, sqlx::Error> {
    let stage = match stage.as_str() {
        "not_started" => Stage::NotStarted,
        "learning" => Stage::Learning,
        "practiced" => Stage::Practiced,
        "verified" => Stage::Verified,
        _ => return Err(sqlx::Error::Protocol("invalid lesson_progress row".into())),
    };
    LessonProgress::restore(stage, version, last_verified)
        .ok_or_else(|| sqlx::Error::Protocol("invalid lesson_progress row".into()))
}

/// snapshot 하나의 기능·기술 경로. 각각 `subject` 오름차순이다.
pub(crate) async fn paths_in(
    tx: &mut Transaction<'static, Postgres>,
    snapshot_id: Uuid,
) -> Result<(Vec<FeaturePath>, Vec<TechnologyPath>), sqlx::Error> {
    let mut features = Vec::new();
    let mut technologies = Vec::new();
    let rows: Vec<(String, Json<serde_json::Value>)> = sqlx::query_as(
        "SELECT kind, path FROM learning_paths WHERE snapshot_id = $1 ORDER BY kind, subject",
    )
    .bind(snapshot_id)
    .fetch_all(&mut **tx)
    .await?;
    for (kind, Json(path)) in rows {
        // 값을 되울리는 serde 메시지는 싣지 않는다.
        let decode =
            |_: serde_json::Error| sqlx::Error::Protocol("invalid learning_paths row".into());
        if kind == "feature" {
            features.push(serde_json::from_value(path).map_err(decode)?);
        } else {
            technologies.push(serde_json::from_value(path).map_err(decode)?);
        }
    }
    Ok((features, technologies))
}

/// 현재 게시 snapshot의 경로와 세션 사용자의 진척. 가드에 막히면 `None`이다.
pub async fn read(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
) -> Result<Option<Learning>, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(None);
    };
    let snapshot: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT s.id, s.target_sha FROM analysis_publications a
         JOIN analysis_snapshots s ON s.id = a.snapshot_id WHERE a.project_id = $1",
    )
    .bind(project_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (features, technologies) = match &snapshot {
        Some((snapshot_id, _)) => paths_in(&mut tx, *snapshot_id).await?,
        None => (Vec::new(), Vec::new()),
    };
    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT concept, stage, version, last_verified FROM lesson_progress
         WHERE project_id = $1 AND user_id = $2",
    )
    .bind(project_id)
    .bind(owner_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let progress = rows
        .into_iter()
        .map(|(concept, stage, version, last)| Ok((concept, restore((stage, version, last))?)))
        .collect::<Result<_, sqlx::Error>>()?;
    Ok(Some(Learning {
        snapshot,
        features,
        technologies,
        progress,
    }))
}

/// 세션 사용자의 개념 하나의 진척을 `change`로 바꿔 저장한다. 행을 잠그고 읽어 같은
/// 개념의 동시 기록이 서로 덮지 않는다. 개념은 현재 게시 경로 중 하나에 있어야 한다.
/// 검증 기록(`last_verified`)은 도메인 전이가 지우지 않으므로 새 레슨 버전에서도 남는다.
pub async fn record(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    concept: &str,
    change: impl FnOnce(&mut LessonProgress) -> Result<(), TransitionError>,
) -> Result<Recorded, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(Recorded::Fenced);
    };
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM learning_paths p
         JOIN analysis_publications a ON a.snapshot_id = p.snapshot_id
         WHERE a.project_id = $1
           AND p.path->'modules' @> jsonb_build_array(jsonb_build_object('concept', $2::text)))",
    )
    .bind(project_id)
    .bind(concept)
    .fetch_one(&mut *tx)
    .await?;
    if !known {
        return Ok(Recorded::UnknownConcept);
    }
    // 첫 기록끼리도 덮지 않도록 빈 행을 먼저 만들고 잠근다. 전이가 거부되면 롤백된다.
    sqlx::query(
        "INSERT INTO lesson_progress (project_id, user_id, concept, stage)
         VALUES ($1, $2, $3, 'not_started') ON CONFLICT DO NOTHING",
    )
    .bind(project_id)
    .bind(owner_id)
    .bind(concept)
    .execute(&mut *tx)
    .await?;
    let row: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT stage, version, last_verified FROM lesson_progress
         WHERE project_id = $1 AND user_id = $2 AND concept = $3 FOR UPDATE",
    )
    .bind(project_id)
    .bind(owner_id)
    .bind(concept)
    .fetch_one(&mut *tx)
    .await?;
    let mut progress = restore(row)?;
    if let Err(error) = change(&mut progress) {
        return Ok(Recorded::Rejected(error));
    }
    sqlx::query(
        "UPDATE lesson_progress SET stage = $4, version = $5, last_verified = $6,
             updated_at = now()
         WHERE project_id = $1 AND user_id = $2 AND concept = $3",
    )
    .bind(project_id)
    .bind(owner_id)
    .bind(concept)
    .bind(stage_text(progress.stage()))
    .bind(progress.version())
    .bind(progress.last_verified())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Recorded::Saved(progress))
}

/// 차단된(활성이 아닌) 프로젝트의 진척을 지운다. 기한은 게시 snapshot과 같은 차단 시계
/// (`analysis_publications.blocked_since`, #101)를 쓴다: 차단이 `after`보다 오래되었거나
/// 게시가 이미 지워졌으면 지운다. 진척은 게시 경로의 개념에만 기록되므로 게시 없이 남은
/// 진척은 갈 곳이 없다. 차단 상태인데 `blocked_since`가 비어 있는 게시는 trigger상 생기지
/// 않으므로(게시는 활성에서만 하고 차단 전이가 시계를 시작한다) 지우지 않는 쪽으로 둔다. 경로 행은 snapshot cascade로 지워진다. 한 문장이라 여러 worker가
/// 함께 돌려도 안전하다.
pub async fn purge_blocked(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM lesson_progress l USING projects p
         WHERE p.id = l.project_id AND p.connection_state <> 'active'
           AND NOT EXISTS (SELECT 1 FROM analysis_publications a
               WHERE a.project_id = p.id
                 AND (a.blocked_since IS NULL
                      OR a.blocked_since >= now() - make_interval(secs => $1)))",
    )
    .bind(after.as_secs_f64())
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
