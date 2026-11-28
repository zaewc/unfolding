//! Applies the embedded migrations to `DATABASE_URL`, through the same
//! `db::migrate` path the services use (records `_sqlx_migrations` checksums).
//!
//! `DATABASE_URL=postgres://... cargo run -p unfolding-adapters --example migrate`

use unfolding_adapters::db;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set")?;
    let pool = db::connect(&url, db::PoolSettings::default()).await?;
    db::migrate(&pool).await?;
    println!("migrations applied: {}", db::MIGRATOR.iter().count());
    Ok(())
}
