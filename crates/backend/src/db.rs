use crate::error::AppError;
use sqlx::mysql::{MySqlPool, MySqlPoolOptions};
use std::time::Duration;

pub async fn init_db(database_url: &str) -> Result<MySqlPool, AppError> {
    tracing::info!("Connecting to MySQL database...");

    let pool = MySqlPoolOptions::new()
        .max_connections(10)
        .min_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(600))
        .connect(database_url)
        .await
        .map_err(AppError::Database)?;

    tracing::info!("Running database migrations...");
    sqlx::migrate!("../../migrations")
        .run(&pool)
        .await
        .map_err(AppError::Migration)?;

    tracing::info!("Database migrations applied successfully.");
    Ok(pool)
}
