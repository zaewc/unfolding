//! Applies the embedded migrations to `UNFOLDING_DATABASE_URL` (the name the API
//! and worker read), falling back to `DATABASE_URL` (CI and sqlx tooling), through the same
//! `db::migrate` path the services use (records `_sqlx_migrations` checksums).
//!
//! `UNFOLDING_DATABASE_URL=postgres://... cargo run -p unfolding-adapters --example migrate`

use unfolding_adapters::db;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("UNFOLDING_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .map_err(|_| "set UNFOLDING_DATABASE_URL (or DATABASE_URL)")?;
    let pool = db::connect(&url, db::PoolSettings::default()).await?;
    db::migrate(&pool).await?;
    println!("migrations applied: {}", db::MIGRATOR.iter().count());
    Ok(())
}
