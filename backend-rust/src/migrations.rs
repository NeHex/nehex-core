use sqlx::{PgPool, migrate::Migrator};

use crate::error::{AppError, AppResult};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub fn latest_version() -> i64 {
    MIGRATOR
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SchemaStatus {
    Empty,
    Current,
    Pending,
    Dirty,
}

pub async fn status(pool: &PgPool) -> AppResult<SchemaStatus> {
    let public_tables = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM information_schema.tables WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations'",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to inspect schema tables: {error}")))?;

    let migration_table_exists =
        sqlx::query_scalar::<_, bool>("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(pool)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to inspect migration state: {error}"))
            })?;

    if !migration_table_exists {
        return Ok(if public_tables == 0 {
            SchemaStatus::Empty
        } else {
            SchemaStatus::Pending
        });
    }

    let dirty = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE success = FALSE)",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to inspect failed migrations: {error}")))?;
    if dirty {
        return Ok(SchemaStatus::Dirty);
    }

    let latest_applied = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(version)::bigint FROM _sqlx_migrations WHERE success = TRUE",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to inspect applied migrations: {error}")))?
    .unwrap_or(0);
    let latest_embedded = latest_version();

    Ok(if latest_applied >= latest_embedded {
        SchemaStatus::Current
    } else {
        SchemaStatus::Pending
    })
}

pub async fn run(pool: &PgPool) -> AppResult<()> {
    MIGRATOR
        .run(pool)
        .await
        .map_err(|error| AppError::internal(format!("Database migration failed: {error}")))
}

pub async fn require_current(pool: &PgPool) -> AppResult<()> {
    match status(pool).await? {
        SchemaStatus::Current | SchemaStatus::Empty => Ok(()),
        SchemaStatus::Pending => Err(AppError::ServiceUnavailable(
            "Database migrations are pending. Run `backend-rust migrate` before starting the service."
                .to_string(),
        )),
        SchemaStatus::Dirty => Err(AppError::ServiceUnavailable(
            "Database migration state is dirty and requires operator intervention.".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::latest_version;

    #[test]
    fn embeds_latest_migration() {
        assert!(latest_version() >= 202607220008);
    }
}
