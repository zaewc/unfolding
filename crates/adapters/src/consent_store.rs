//! Postgres implementation of the consent port (#252). Append-only: this module
//! only INSERTs and SELECTs `consent_records`. Writers take a row lock on the
//! user so concurrent grants and withdrawals for one user are serialized.
//! Errors never carry scope values or user ids.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::consent::{
    Attestations, ConsentError, ConsentItem, ConsentStore, ItemState, Snapshot, valid_scope,
};

use crate::ai_provider_deletion::{self, Trigger};

#[derive(Clone)]
pub struct PgConsentStore {
    pool: PgPool,
}

impl PgConsentStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl std::fmt::Debug for PgConsentStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PgConsentStore")
    }
}

fn unavailable(_: sqlx::Error) -> ConsentError {
    ConsentError::Unavailable
}

pub(crate) async fn load(
    conn: &mut sqlx::PgConnection,
    user: Uuid,
) -> Result<Snapshot, ConsentError> {
    let rows: Vec<(String, String, i32, i32, String, bool, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (item) item, action, consent_revision, notice_version, scope,
                third_party_attested_at IS NOT NULL, age_14_plus_attested_at IS NOT NULL
         FROM consent_records WHERE user_id = $1 ORDER BY item, seq DESC",
    )
    .bind(user)
    .fetch_all(&mut *conn)
    .await
    .map_err(unavailable)?;
    let generation: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE user_id = $1 AND action = 'withdrawn'",
    )
    .bind(user)
    .fetch_one(&mut *conn)
    .await
    .map_err(unavailable)?;
    let states = rows.into_iter().filter_map(
        |(item, action, revision, notice, scope, third_party, age)| {
            Some((
                ConsentItem::parse(&item)?,
                ItemState {
                    granted: action == "granted",
                    revision,
                    notice_version: notice,
                    scope,
                    third_party_attested: third_party,
                    age_14_plus_attested: age,
                },
            ))
        },
    );
    Ok(Snapshot::new(states, generation))
}

/// Locks the user row; fails when the user does not exist.
pub(crate) async fn lock_user(
    conn: &mut sqlx::PgConnection,
    user: Uuid,
) -> Result<(), ConsentError> {
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user)
        .fetch_optional(&mut *conn)
        .await
        .map_err(unavailable)?
        .map(|_| ())
        .ok_or(ConsentError::Unavailable)
}

async fn append(
    conn: &mut sqlx::PgConnection,
    user: Uuid,
    item: ConsentItem,
    action: &str,
    state: &ItemState,
) -> Result<(), ConsentError> {
    sqlx::query(
        "INSERT INTO consent_records
             (user_id, item, action, consent_revision, notice_version, scope,
              third_party_attested_at, age_14_plus_attested_at)
         VALUES ($1, $2, $3, $4, $5, $6,
                 CASE WHEN $7 THEN now() END, CASE WHEN $8 THEN now() END)",
    )
    .bind(user)
    .bind(item.as_str())
    .bind(action)
    .bind(state.revision)
    .bind(state.notice_version)
    .bind(&state.scope)
    // Only a grant carries attestations; a withdrawal never does.
    .bind(action == "granted" && state.third_party_attested)
    .bind(action == "granted" && state.age_14_plus_attested)
    .execute(&mut *conn)
    .await
    .map(|_| ())
    .map_err(unavailable)
}

impl ConsentStore for PgConsentStore {
    type UserId = Uuid;

    async fn snapshot(&self, user: Uuid) -> Result<Snapshot, ConsentError> {
        let mut conn = self.pool.acquire().await.map_err(unavailable)?;
        load(&mut conn, user).await
    }

    async fn grant_attested(
        &self,
        user: Uuid,
        item: ConsentItem,
        scope: &str,
        notice_version: i32,
        attestations: Attestations,
    ) -> Result<Snapshot, ConsentError> {
        if !valid_scope(scope) || notice_version < 1 {
            return Err(ConsentError::Invalid);
        }
        let required = item.required_attestations();
        if !attestations.covers(required) {
            return Err(ConsentError::AttestationRequired);
        }
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        lock_user(&mut tx, user).await?;
        let current = load(&mut tx, user).await?;
        if item.prerequisite().is_some_and(|p| !current.is_granted(p)) {
            return Err(ConsentError::PrerequisiteMissing);
        }
        let previous = current.state(item);
        let revision = match previous {
            None => 1,
            Some(p) if p.scope == scope => p.revision,
            Some(p) => p.revision + 1,
        };
        // A record without the required attestations (storage before #304) is not
        // "unchanged": the same-scope re-grant appends a row with the same
        // revision that carries them.
        let unchanged = previous.is_some_and(|p| {
            p.granted
                && p.revision == revision
                && p.notice_version == notice_version
                && (Attestations {
                    third_party: p.third_party_attested,
                    age_14_plus: p.age_14_plus_attested,
                })
                .covers(required)
        });
        if !unchanged {
            let state = ItemState {
                granted: true,
                revision,
                notice_version,
                scope: scope.to_owned(),
                third_party_attested: required.third_party,
                age_14_plus_attested: required.age_14_plus,
            };
            append(&mut tx, user, item, "granted", &state).await?;
        }
        let snapshot = load(&mut tx, user).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(snapshot)
    }

    async fn withdraw(&self, user: Uuid, item: ConsentItem) -> Result<Snapshot, ConsentError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        lock_user(&mut tx, user).await?;
        let current = load(&mut tx, user).await?;
        for dependent in item.with_dependents() {
            if let Some(state) = current.state(*dependent).filter(|s| s.granted) {
                append(&mut tx, user, *dependent, "withdrawn", state).await?;
                if *dependent == ConsentItem::AiCode {
                    // Code already sent must be asked back from the provider (#587).
                    ai_provider_deletion::record(&mut tx, user, None, Trigger::AiCodeWithdrawn)
                        .await
                        .map_err(unavailable)?;
                }
            }
        }
        if item == ConsentItem::Storage {
            // Withdrawing storage consent deletes the stored bytes in the same
            // transaction, so no document outlives the withdrawal (#257).
            sqlx::query("DELETE FROM document_versions WHERE user_id = $1")
                .bind(user)
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        }
        if item == ConsentItem::Analysis {
            // Parsed text exists only while analysis consent holds (#291).
            crate::document_parse_store::on_analysis_withdrawn(&mut tx, user)
                .await
                .map_err(unavailable)?;
        }
        let snapshot = load(&mut tx, user).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(snapshot)
    }
}
