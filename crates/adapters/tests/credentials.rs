use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::credential_store::{delete, load, rewrap_all, save};

const TOKEN: &str = "gho_test_token_0123456789";

fn cipher(primary: &str, ids: &[(&str, u8)]) -> EnvelopeCipher {
    EnvelopeCipher::new(
        primary,
        ids.iter()
            .map(|(i, b)| ((*i).to_owned(), [*b; 32]))
            .collect(),
    )
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn save_load_rotate_and_disconnect(pool: PgPool) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let old = cipher("k1", &[("k1", 1)]);
    save(&pool, &old, user, TOKEN).await.unwrap();

    // A raw dump of the row never contains the token.
    let dump: (Vec<u8>, Vec<u8>, String) =
        sqlx::query_as("SELECT wrapped_key, ciphertext, key_id FROM github_credentials")
            .fetch_one(&pool)
            .await
            .unwrap();
    let all = [dump.0.as_slice(), dump.1.as_slice(), dump.2.as_bytes()].concat();
    assert!(!all.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes()));

    assert_eq!(
        load(&pool, &old, user).await.unwrap().as_deref(),
        Some(TOKEN)
    );

    let new = cipher("k2", &[("k1", 1), ("k2", 2)]);
    assert_eq!(rewrap_all(&pool, &new, 10).await.unwrap(), 1);
    assert_eq!(rewrap_all(&pool, &new, 10).await.unwrap(), 0);
    let only_new = cipher("k2", &[("k2", 2)]);
    assert_eq!(
        load(&pool, &only_new, user).await.unwrap().as_deref(),
        Some(TOKEN)
    );

    assert!(delete(&pool, user).await.unwrap());
    assert!(!delete(&pool, user).await.unwrap());
    assert_eq!(load(&pool, &only_new, user).await.unwrap(), None);
}
