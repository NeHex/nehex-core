use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{AppError, AppResult};

#[derive(sqlx::FromRow, Serialize)]
pub struct BackgroundJobItem {
    pub id: Uuid,
    pub job_type: String,
    pub status: String,
    pub requested_by: String,
    pub progress: i16,
    pub result: Option<Value>,
    pub error_message: Option<String>,
    pub attempt_count: i16,
    pub max_attempts: i16,
    pub created_at: NaiveDateTime,
    pub started_at: Option<NaiveDateTime>,
    pub finished_at: Option<NaiveDateTime>,
}

const JOB_SELECT: &str = r#"
    SELECT id, job_type, status, requested_by, progress, result, error_message,
           attempt_count, max_attempts, created_at, started_at, finished_at
    FROM background_job
"#;

pub async fn recover_interrupted(pool: &PgPool) -> AppResult<u64> {
    sqlx::query(
        r#"
        UPDATE background_job
        SET status = 'failed', progress = 100,
            error_message = 'Application restarted before this job completed; submit it again',
            finished_at = CURRENT_TIMESTAMP
        WHERE status IN ('queued', 'running')
        "#,
    )
    .execute(pool)
    .await
    .map(|result| result.rows_affected())
    .map_err(|error| {
        AppError::internal(format!(
            "Failed to recover interrupted background jobs: {error}"
        ))
    })
}

pub async fn list(
    pool: &PgPool,
    status: &str,
    requested_by: Option<&str>,
    limit: i64,
) -> AppResult<Vec<BackgroundJobItem>> {
    let result = if let Some(requested_by) = requested_by {
        sqlx::query_as::<_, BackgroundJobItem>(&format!(
            "{JOB_SELECT} WHERE requested_by = $1 AND ($2 = '' OR status = $2) ORDER BY created_at DESC, id DESC LIMIT $3"
        ))
        .bind(requested_by)
        .bind(status)
        .bind(limit)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as::<_, BackgroundJobItem>(&format!(
            "{JOB_SELECT} WHERE ($1 = '' OR status = $1) ORDER BY created_at DESC, id DESC LIMIT $2"
        ))
        .bind(status)
        .bind(limit)
        .fetch_all(pool)
        .await
    };
    result.map_err(|error| AppError::internal(format!("Failed to list background jobs: {error}")))
}

pub async fn get(pool: &PgPool, job_id: Uuid) -> AppResult<BackgroundJobItem> {
    sqlx::query_as::<_, BackgroundJobItem>(&format!("{JOB_SELECT} WHERE id = $1"))
        .bind(job_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to get background job: {error}")))?
        .ok_or_else(|| AppError::not_found(crate::i18n::current_message("job.not_found")))
}

pub async fn insert(
    pool: &PgPool,
    job_id: Uuid,
    job_type: &str,
    requested_by: &str,
    max_attempts: i16,
    dedupe_key: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO background_job (id, job_type, requested_by, max_attempts, dedupe_key) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(job_id)
    .bind(job_type)
    .bind(requested_by)
    .bind(max_attempts)
    .bind(dedupe_key)
    .execute(pool)
    .await
    .map(|_| ())
}

pub async fn find_active_by_dedupe(pool: &PgPool, dedupe_key: &str) -> AppResult<Option<Uuid>> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM background_job WHERE dedupe_key = $1 AND status IN ('queued', 'running') ORDER BY created_at DESC LIMIT 1",
    )
    .bind(dedupe_key)
    .fetch_optional(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to resolve duplicate background job: {error}")))
}

pub async fn cancel(pool: &PgPool, job_id: Uuid) -> AppResult<bool> {
    sqlx::query(
        r#"
        UPDATE background_job
        SET status = 'cancelled', progress = 100,
            error_message = 'Cancelled by administrator', finished_at = CURRENT_TIMESTAMP
        WHERE id = $1 AND status IN ('queued', 'running')
        "#,
    )
    .bind(job_id)
    .execute(pool)
    .await
    .map(|result| result.rows_affected() > 0)
    .map_err(|error| AppError::internal(format!("Failed to cancel background job: {error}")))
}

pub async fn mark_running(pool: &PgPool, job_id: Uuid, attempt: i16) -> AppResult<()> {
    execute_update(
        sqlx::query("UPDATE background_job SET status = 'running', progress = 5, attempt_count = $2, error_message = NULL, started_at = COALESCE(started_at, CURRENT_TIMESTAMP) WHERE id = $1 AND status IN ('queued', 'running')")
            .bind(job_id)
            .bind(attempt),
        pool,
        "start",
    )
    .await
}

pub async fn mark_succeeded(pool: &PgPool, job_id: Uuid, result: Value) -> AppResult<()> {
    execute_update(
        sqlx::query("UPDATE background_job SET status = 'succeeded', progress = 100, result = $2, error_message = NULL, finished_at = CURRENT_TIMESTAMP WHERE id = $1 AND status = 'running'")
            .bind(job_id)
            .bind(result),
        pool,
        "finish",
    )
    .await
}

pub async fn mark_failed(pool: &PgPool, job_id: Uuid, message: &str) -> AppResult<()> {
    execute_update(
        sqlx::query("UPDATE background_job SET status = 'failed', progress = 100, error_message = $2, finished_at = CURRENT_TIMESTAMP WHERE id = $1 AND status = 'running'")
            .bind(job_id)
            .bind(truncate_message(message)),
        pool,
        "fail",
    )
    .await
}

pub async fn mark_retrying(
    pool: &PgPool,
    job_id: Uuid,
    message: &str,
    attempt: i16,
    max_attempts: i16,
) -> AppResult<()> {
    execute_update(
        sqlx::query("UPDATE background_job SET progress = LEAST(90, $3 * 90 / $4), error_message = $2 WHERE id = $1 AND status = 'running'")
            .bind(job_id)
            .bind(truncate_message(message))
            .bind(attempt)
            .bind(max_attempts),
        pool,
        "retry",
    )
    .await
}

async fn execute_update<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    pool: &PgPool,
    action: &str,
) -> AppResult<()> {
    query
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|error| AppError::internal(format!("Failed to {action} background job: {error}")))
}

fn truncate_message(message: &str) -> String {
    message.chars().take(4000).collect()
}
