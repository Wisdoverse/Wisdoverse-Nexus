//! Database connection and schema bootstrap.
//!
//! This module owns database infrastructure shared by gateway adapters.
//! Domain-facing repository ports live in their bounded-context modules.

#[cfg(feature = "multi-tenant")]
pub mod models;

#[cfg(feature = "persistence-sqlx")]
use sqlx::{migrate::Migrator, postgres::PgPoolOptions, PgPool};
use thiserror::Error;

/// Database connection pool type used by gateway persistence.
#[cfg(feature = "persistence-sqlx")]
pub type DatabasePool = PgPool;

/// Placeholder pool type when SQLx persistence is disabled.
#[cfg(not(feature = "persistence-sqlx"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct DatabasePool;

/// Error type returned by database infrastructure operations.
#[derive(Debug, Error)]
pub enum RepositoryError {
    /// Database query failed.
    #[cfg(feature = "persistence-sqlx")]
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Database migration failed.
    #[cfg(feature = "persistence-sqlx")]
    #[error("database migration failed: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// SQLx persistence feature is disabled.
    #[error("persistence-sqlx feature is disabled")]
    SqlxDisabled,
}

/// Create a PostgreSQL connection pool for gateway persistence.
#[cfg(feature = "persistence-sqlx")]
pub async fn init_pool(database_url: &str) -> Result<DatabasePool, RepositoryError> {
    Ok(PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET synchronous_commit = on")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect(database_url)
        .await?)
}

/// Create a PostgreSQL connection pool for gateway persistence.
#[cfg(not(feature = "persistence-sqlx"))]
pub async fn init_pool(_database_url: &str) -> Result<DatabasePool, RepositoryError> {
    Err(RepositoryError::SqlxDisabled)
}

#[cfg(feature = "persistence-sqlx")]
static GATEWAY_MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// Apply the gateway's versioned migrations before serving traffic.
#[cfg(feature = "persistence-sqlx")]
pub async fn initialize_schema(pool: &DatabasePool) -> Result<(), RepositoryError> {
    let legacy_plaintext =
        std::env::var("NEXIS_POSTGRES_LEGACY_PLAINTEXT").is_ok_and(|value| value == "1");
    initialize_schema_with_legacy_plaintext(pool, legacy_plaintext).await
}

#[cfg(feature = "persistence-sqlx")]
async fn initialize_schema_with_legacy_plaintext(
    pool: &DatabasePool,
    legacy_plaintext: bool,
) -> Result<(), RepositoryError> {
    let mut connection = pool.acquire().await?;
    // Close the session to clear its migration settings and any locks after failure.
    connection.close_on_drop();
    sqlx::query("SELECT set_config('nexis.legacy_plaintext', $1, false)")
        .bind(if legacy_plaintext { "on" } else { "off" })
        .execute(&mut *connection)
        .await?;
    GATEWAY_MIGRATIONS.run(&mut *connection).await?;
    Ok(())
}

/// Apply the gateway's versioned migrations before serving traffic.
#[cfg(not(feature = "persistence-sqlx"))]
pub async fn initialize_schema(_pool: &DatabasePool) -> Result<(), RepositoryError> {
    Err(RepositoryError::SqlxDisabled)
}

#[cfg(all(test, feature = "persistence-sqlx"))]
mod tests;
