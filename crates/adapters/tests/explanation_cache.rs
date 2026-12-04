//! 공용 개념 설명 캐시를 실제 Postgres에서 확인한다(#51).

use sqlx::PgPool;
use unfolding_adapters::ai::explanation_cache::PgExplanationCache;
use unfolding_domain::learning::explanation::*;

fn key(major: Option<u32>) -> ExplanationKey {
    ExplanationKey {
        concept_id: "react.effects".into(),
        catalog_version: 1,
        major_version: major,
        version: EXPLANATION_VERSION,
        model: "model".into(),
        enable_thinking: false,
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn stores_one_shared_entry_per_key(pool: PgPool) {
    let cache = PgExplanationCache::new(pool.clone());
    let first = Explanation {
        summary: "s".into(),
        body: "b".into(),
        key_points: vec!["p".into()],
    };
    assert_eq!(cache.get(&key(Some(18))).await.unwrap(), None);
    cache.put(&key(Some(18)), &first).await.unwrap();
    assert_eq!(
        cache.get(&key(Some(18))).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(cache.get(&key(None)).await.unwrap(), None);

    let second = Explanation {
        body: "b2".into(),
        ..first
    };
    cache.put(&key(Some(18)), &second).await.unwrap();
    assert_eq!(cache.get(&key(Some(18))).await.unwrap(), Some(second));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM concept_explanations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}
