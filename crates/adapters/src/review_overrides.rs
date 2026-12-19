//! Analysis Review override 저장(#301). 추가만 하고, 읽기·쓰기 모두 현재 접근 가능한
//! 프로젝트의 멤버만 할 수 있다(`projects::read_project`와 같은 조건).
//! 후보에 대한 검사(`analysis::review::validate`)는 snapshot 후보를 가진 호출자가 먼저 한다.

use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::{Json, Uuid};
use unfolding_domain::analysis::review::{Decision, Override};

use crate::projects::read_project;

const INSERT: &str =
    "INSERT INTO review_overrides (project_id, author_id, target, seen_name, decision)
     VALUES ($1, $2, $3, $4, $5)";
const LIST: &str = "SELECT target, seen_name, decision FROM review_overrides
     WHERE project_id = $1 ORDER BY id";

type Row = (String, String, Json<Decision>);

/// 기록을 하나 더한다. 접근할 수 없는 프로젝트면 `false`이고 아무것도 쓰지 않는다.
pub async fn append(
    pool: &PgPool,
    user_id: Uuid,
    project_id: Uuid,
    value: &Override,
) -> Result<bool, sqlx::Error> {
    if read_project(pool, user_id, project_id).await?.is_none() {
        return Ok(false);
    }
    sqlx::query(INSERT)
        .bind(project_id)
        .bind(user_id)
        .bind(&value.target)
        .bind(&value.seen_name)
        .bind(Json(&value.decision))
        .execute(pool)
        .await?;
    Ok(true)
}

/// 기록 순서대로 돌려준다. 접근할 수 없는 프로젝트면 `None`이다.
pub async fn list(
    pool: &PgPool,
    user_id: Uuid,
    project_id: Uuid,
) -> Result<Option<Vec<Override>>, sqlx::Error> {
    if read_project(pool, user_id, project_id).await?.is_none() {
        return Ok(None);
    }
    let rows: Vec<Row> = sqlx::query_as(LIST)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
    let overrides = rows
        .into_iter()
        .map(|(target, seen_name, Json(decision))| Override {
            target,
            seen_name,
            decision,
        })
        .collect();
    Ok(Some(overrides))
}

/// 차단된(활성이 아닌) 프로젝트의 검토 override(소스 파생 `seen_name` 포함)를 지운다(#560, #101 기한). 기한은 게시 snapshot과 같은
/// 차단 시계(`analysis_publications.blocked_since`)를 쓰고 `learning_paths::purge_blocked`와
/// 같은 규칙이다: 차단이 `after`보다 오래되었거나 게시가 이미 지워졌으면 지운다. 활성·재활성
/// 프로젝트와 기한 전 차단은 건드리지 않는다. 차단인데 시계가 비어 있는 게시는 지우지 않는다.
/// 한 문장이라 여러 worker가 함께 돌려도 안전하다.
pub async fn purge_blocked(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM review_overrides t USING projects p
         WHERE p.id = t.project_id AND p.connection_state <> 'active'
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
