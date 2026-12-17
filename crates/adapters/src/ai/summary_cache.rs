//! 파일 요약 캐시의 Postgres 저장소(#42). 요약은 암호화해서만 저장하고,
//! 오류에는 내용이나 식별자를 담지 않는다.
//! 행은 `projects`를 FK로 가리켜 Project가 지워지면 함께 지워진다(#379). 그래서 `Scope::project`는
//! `projects.id`여야 하고, UUID가 아니면 저장하지 않고 `CacheError`를 낸다.

use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::analysis::interpretation::summary::{CacheError, SummaryCache, SummaryKey};
use unfolding_domain::credentials::{CredentialCipher, CredentialError, SealedCredential};

pub struct PgSummaryCache<'a> {
    pool: PgPool,
    cipher: &'a dyn CredentialCipher,
}

fn unavailable<E>(_: E) -> CacheError {
    CacheError
}

/// JSON 배열로 직렬화해 필드 경계가 섞이지 않게 한다. project는 정규 UUID 문자열로 바꿔
/// 대문자·중괄호 표기가 같은 Project의 다른 키가 되지 않게 한다.
fn key_hash(key: &SummaryKey) -> Result<[u8; 32], CacheError> {
    let project = Uuid::parse_str(&key.project)
        .map_err(unavailable)?
        .to_string();
    let fields = (
        &project,
        key.access_generation,
        &key.blob_sha,
        &key.path,
        key.input_sha256,
        key.version,
        &key.model,
        key.enable_thinking,
    );
    let bytes = serde_json::to_vec(&fields).map_err(unavailable)?;
    Ok(Sha256::digest(bytes).into())
}

fn context(key_hash: &[u8]) -> Vec<u8> {
    [b"file-summary:".as_slice(), key_hash].concat()
}

impl<'a> PgSummaryCache<'a> {
    pub fn new(pool: PgPool, cipher: &'a dyn CredentialCipher) -> Self {
        Self { pool, cipher }
    }

    /// project의 요약을 모두 지우고 지운 수를 돌려준다. Project 행 삭제는 FK cascade로 지우므로,
    /// 행을 남기는 상태 전이(`deleting`·`deleted`)에서 쓴다.
    pub async fn delete_project(&self, project: Uuid) -> Result<u64, CacheError> {
        sqlx::query("DELETE FROM file_summaries WHERE project = $1")
            .bind(project)
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected())
            .map_err(unavailable)
    }
}

impl SummaryCache for PgSummaryCache<'_> {
    async fn get(&self, key: &SummaryKey) -> Result<Option<String>, CacheError> {
        let hash = key_hash(key)?;
        let row: Option<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
            "SELECT key_id, wrapped_key, ciphertext FROM file_summaries WHERE key_hash = $1",
        )
        .bind(hash.as_slice())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some((key_id, wrapped_key, ciphertext)) = row else {
            return Ok(None);
        };
        let sealed = SealedCredential {
            key_id,
            wrapped_key,
            ciphertext,
        };
        let plain = match self.cipher.open(&sealed, &context(&hash)) {
            Ok(plain) => plain,
            // 폐기한 마스터 키의 행이 분석을 계속 막지 않게 다시 요약해 덮어쓴다.
            Err(CredentialError::UnknownKey(_)) => return Ok(None),
            // 변조 같은 그 밖의 실패는 미스로 숨기지 않는다.
            Err(_) => return Err(CacheError),
        };
        String::from_utf8(plain).map(Some).map_err(unavailable)
    }

    async fn put(&self, key: SummaryKey, summary: String) -> Result<(), CacheError> {
        let hash = key_hash(&key)?;
        let project = Uuid::parse_str(&key.project).map_err(unavailable)?;
        let sealed = self
            .cipher
            .seal(summary.as_bytes(), &context(&hash))
            .map_err(unavailable)?;
        sqlx::query(
            "INSERT INTO file_summaries (key_hash, project, key_id, wrapped_key, ciphertext)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (key_hash) DO UPDATE
             SET key_id = EXCLUDED.key_id, wrapped_key = EXCLUDED.wrapped_key,
                 ciphertext = EXCLUDED.ciphertext, created_at = now()",
        )
        .bind(hash.as_slice())
        .bind(project)
        .bind(sealed.key_id)
        .bind(sealed.wrapped_key)
        .bind(sealed.ciphertext)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }
}

/// 차단된(활성이 아닌) 프로젝트의 파일 요약 캐시를 지운다(#560, #101 기한). 기한은 게시 snapshot과 같은
/// 차단 시계(`analysis_publications.blocked_since`)를 쓰고 `learning_paths::purge_blocked`와
/// 같은 규칙이다: 차단이 `after`보다 오래되었거나 게시가 이미 지워졌으면 지운다. 활성·재활성
/// 프로젝트와 기한 전 차단은 건드리지 않는다. 차단인데 시계가 비어 있는 게시는 지우지 않는다.
/// 한 문장이라 여러 worker가 함께 돌려도 안전하다.
pub async fn purge_blocked(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM file_summaries t USING projects p
         WHERE p.id = t.project AND p.connection_state <> 'active'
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
