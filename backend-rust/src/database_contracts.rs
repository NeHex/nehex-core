#![allow(dead_code)]

use chrono::NaiveDateTime;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

// These queries are compiled only in CI after migrations have been applied to a
// real PostgreSQL database. They keep critical repository/table contracts tied
// to the schema without making ordinary local builds require DATABASE_URL.
pub async fn verify_background_job_contract(pool: &PgPool, job_id: Uuid) -> sqlx::Result<()> {
    let _ = sqlx::query!(
        r#"
        SELECT id, job_type, status, requested_by, progress, result, error_message,
               attempt_count, max_attempts, created_at, started_at, finished_at
        FROM background_job
        WHERE id = $1
        "#,
        job_id
    )
    .fetch_optional(pool)
    .await?;

    let result: Option<Value> = None;
    sqlx::query!(
        r#"
        UPDATE background_job
        SET status = 'succeeded', progress = 100, result = $2,
            error_message = NULL, finished_at = CURRENT_TIMESTAMP
        WHERE id = $1 AND status = 'running'
        "#,
        job_id,
        result
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn verify_media_contract(pool: &PgPool, media_id: i64) -> sqlx::Result<()> {
    let _ = sqlx::query!(
        r#"
        SELECT id, folder_id, provider, storage_key, url, file_name,
               content_type, size_bytes, is_public, create_time
        FROM media_image
        WHERE id = $1
        "#,
        media_id
    )
    .fetch_optional(pool)
    .await?;

    sqlx::query!(
        "UPDATE media_image SET is_public = $2 WHERE id = $1",
        media_id,
        false
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn verify_setting_contract(pool: &PgPool, key: &str) -> sqlx::Result<()> {
    let _ = sqlx::query!(
        r#"
        SELECT setting_key, setting_type::text AS setting_type, setting_content,
               description, updated_at, created_at
        FROM settings
        WHERE setting_key = $1
        "#,
        key
    )
    .fetch_optional(pool)
    .await?;

    let _: Option<NaiveDateTime> = sqlx::query_scalar!(
        "SELECT updated_at FROM settings WHERE setting_key = $1",
        key
    )
    .fetch_optional(pool)
    .await?;
    Ok(())
}
