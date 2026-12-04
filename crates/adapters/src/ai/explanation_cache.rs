//! 공용 개념 설명 캐시의 Postgres 저장소(#51). 모든 사용자가 공유한다.

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::types::Json;
use unfolding_domain::learning::explanation::{
    CacheError, Explanation, ExplanationCache, ExplanationKey,
};

const GET: &str = "SELECT explanation FROM concept_explanations WHERE key_hash = $1";
const PUT: &str =
    "INSERT INTO concept_explanations (key_hash, concept_id, catalog_version, explanation)
     VALUES ($1, $2, $3, $4)
     ON CONFLICT (key_hash) DO UPDATE SET explanation = EXCLUDED.explanation, created_at = now()";

pub struct PgExplanationCache {
    pool: PgPool,
}

fn unavailable<E>(_: E) -> CacheError {
    CacheError
}

/// JSON 배열로 직렬화해 필드 경계가 섞이지 않게 한다.
fn key_hash(key: &ExplanationKey) -> Result<[u8; 32], CacheError> {
    let fields = (
        &key.concept_id,
        key.catalog_version,
        key.major_version,
        key.version,
        &key.model,
        key.enable_thinking,
    );
    let bytes = serde_json::to_vec(&fields).map_err(unavailable)?;
    Ok(Sha256::digest(bytes).into())
}

impl PgExplanationCache {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl ExplanationCache for PgExplanationCache {
    async fn get(&self, key: &ExplanationKey) -> Result<Option<Explanation>, CacheError> {
        let hash = key_hash(key)?;
        let row: Option<(Json<Explanation>,)> = sqlx::query_as(GET)
            .bind(hash.as_slice())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(row.map(|(Json(explanation),)| explanation))
    }

    async fn put(&self, key: &ExplanationKey, value: &Explanation) -> Result<(), CacheError> {
        let hash = key_hash(key)?;
        let catalog_version = i32::try_from(key.catalog_version).map_err(unavailable)?;
        sqlx::query(PUT)
            .bind(hash.as_slice())
            .bind(&key.concept_id)
            .bind(catalog_version)
            .bind(Json(value))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }
}
