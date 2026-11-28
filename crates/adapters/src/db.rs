//! PostgreSQL access: pool creation, embedded migrations and a liveness query.
//!
//! Queries use SQLx compile-time checked macros. Metadata for offline builds is
//! committed in the workspace `.sqlx/` directory; regenerate it with
//! `scripts/sqlx-prepare.sh` after changing a query or the schema.

use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;

pub use sqlx::postgres::PgPool;

/// Migrations embedded from `crates/adapters/migrations` at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!();

/// Pool limits. Callers pass explicit values from configuration.
#[derive(Debug, Clone, Copy)]
pub struct PoolSettings {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
}

impl Default for PoolSettings {
    fn default() -> Self {
        Self {
            max_connections: 10,
            acquire_timeout: Duration::from_secs(5),
        }
    }
}

/// Connects to PostgreSQL. The URL is never logged or included in errors by this crate.
pub async fn connect(url: &str, settings: PoolSettings) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .acquire_timeout(settings.acquire_timeout)
        .connect(url)
        .await
}

/// Applies pending migrations. Already-applied migrations whose checksum changed fail.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    MIGRATOR.run(pool).await
}

/// Round-trips one query; used by readiness checks.
pub async fn ping(pool: &PgPool) -> Result<(), sqlx::Error> {
    let one = sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
        .fetch_one(pool)
        .await?;
    debug_assert_eq!(one, 1);
    Ok(())
}
