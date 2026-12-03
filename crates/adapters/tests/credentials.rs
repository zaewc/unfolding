use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::credential_store::{delete, load, rewrap_all, save};
use unfolding_domain::credentials::{CredentialCipher, CredentialError, SealedCredential};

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

// Pause after reading and rewrapping the old row, before its compare-and-set.
struct PausingCipher {
    inner: EnvelopeCipher,
    ready: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    resume: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl CredentialCipher for PausingCipher {
    fn primary_key_id(&self) -> &str {
        self.inner.primary_key_id()
    }

    fn seal(&self, plain: &[u8], context: &[u8]) -> Result<SealedCredential, CredentialError> {
        self.inner.seal(plain, context)
    }

    fn open(&self, sealed: &SealedCredential, context: &[u8]) -> Result<Vec<u8>, CredentialError> {
        self.inner.open(sealed, context)
    }

    fn rewrap(
        &self,
        sealed: &SealedCredential,
        context: &[u8],
    ) -> Result<SealedCredential, CredentialError> {
        let next = self.inner.rewrap(sealed, context)?;
        self.ready.lock().unwrap().take().unwrap().send(()).unwrap();
        self.resume
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        Ok(next)
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn rotation_cannot_overwrite_a_concurrent_save_using_the_same_old_key(pool: PgPool) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let old = cipher("k1", &[("k1", 1)]);
    save(&pool, &old, user, TOKEN).await.unwrap();
    let (ready, reached) = tokio::sync::oneshot::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    let paused = PausingCipher {
        inner: cipher("k2", &[("k1", 1), ("k2", 2)]),
        ready: std::sync::Mutex::new(Some(ready)),
        resume: std::sync::Mutex::new(wait),
    };
    let rotation_pool = pool.clone();
    let runtime = tokio::runtime::Handle::current();
    let rotation = tokio::task::spawn_blocking(move || {
        runtime.block_on(rewrap_all(&rotation_pool, &paused, 10))
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), reached)
        .await
        .unwrap()
        .unwrap();
    // An old-key writer remains alive during a rolling rotation.
    let replacement = "synthetic-replacement-token";
    save(&pool, &old, user, replacement).await.unwrap();
    let ciphertext: Vec<u8> =
        sqlx::query_scalar("SELECT ciphertext FROM github_credentials WHERE user_id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .unwrap();
    resume.send(()).unwrap();
    let moved = rotation.await.unwrap().unwrap();
    let new = cipher("k2", &[("k1", 1), ("k2", 2)]);
    assert_eq!(
        load(&pool, &new, user).await.unwrap().as_deref(),
        Some(replacement)
    );
    assert_eq!(moved, 0, "a concurrently replaced row must be skipped");
    assert_eq!(rewrap_all(&pool, &new, 10).await.unwrap(), 1);
    let only_new = cipher("k2", &[("k2", 2)]);
    assert_eq!(
        load(&pool, &only_new, user).await.unwrap().as_deref(),
        Some(replacement)
    );
    let after: Vec<u8> =
        sqlx::query_scalar("SELECT ciphertext FROM github_credentials WHERE user_id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, ciphertext, "rotation only rewraps the data key");
}
