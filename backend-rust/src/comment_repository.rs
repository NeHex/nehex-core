use chrono::NaiveDateTime;
use sqlx::PgPool;

use crate::error::{AppError, AppResult};

#[derive(sqlx::FromRow)]
pub struct CommentRow {
    pub id: i64,
    pub parent_id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub content: String,
    pub nickname: String,
    pub email: Option<String>,
    pub website: Option<String>,
    pub like_count: i64,
    pub status: i64,
    pub is_admin: i64,
    pub ip: Option<String>,
    pub create_time: NaiveDateTime,
    pub update_time: NaiveDateTime,
}

pub struct NewComment<'a> {
    pub parent_id: i64,
    pub target_type: &'a str,
    pub target_id: i64,
    pub content: &'a str,
    pub nickname: &'a str,
    pub email: Option<&'a str>,
    pub website: Option<&'a str>,
    pub is_admin: bool,
    pub ip: Option<&'a str>,
}

const COMMENT_COLUMNS: &str = r#"
    id::bigint AS id,
    parent_id::bigint AS parent_id,
    target_type,
    target_id::bigint AS target_id,
    content,
    nickname,
    email,
    website,
    like_count::bigint AS like_count,
    status::bigint AS status,
    is_admin::bigint AS is_admin,
    ip,
    create_time,
    update_time
"#;

pub async fn list(
    pool: &PgPool,
    target_type: &str,
    target_id: i64,
    status: i64,
) -> AppResult<Vec<CommentRow>> {
    sqlx::query_as::<_, CommentRow>(&format!(
        "SELECT {COMMENT_COLUMNS} FROM comment \
         WHERE target_type = $1 AND target_id = $2 AND status = $3 \
         ORDER BY create_time ASC, id ASC"
    ))
    .bind(target_type)
    .bind(target_id)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list comments: {error}")))
}

pub async fn insert(pool: &PgPool, comment: NewComment<'_>) -> AppResult<CommentRow> {
    sqlx::query_as::<_, CommentRow>(&format!(
        r#"
        INSERT INTO comment (
            parent_id, target_type, target_id, content, nickname,
            email, website, is_admin, ip
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING {COMMENT_COLUMNS}
        "#
    ))
    .bind(comment.parent_id)
    .bind(comment.target_type)
    .bind(comment.target_id)
    .bind(comment.content)
    .bind(comment.nickname)
    .bind(comment.email)
    .bind(comment.website)
    .bind(if comment.is_admin { 1_i64 } else { 0_i64 })
    .bind(comment.ip)
    .fetch_one(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to create comment: {error}")))
}

pub async fn like_published(pool: &PgPool, comment_id: i64) -> AppResult<Option<CommentRow>> {
    let mut tx = pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to start comment like transaction: {error}"))
    })?;
    let updated =
        sqlx::query("UPDATE comment SET like_count = like_count + 1 WHERE id = $1 AND status = 1")
            .bind(comment_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| AppError::internal(format!("Failed to like comment: {error}")))?;
    if updated.rows_affected() == 0 {
        tx.rollback().await.map_err(|error| {
            AppError::internal(format!("Failed to close comment like transaction: {error}"))
        })?;
        return Ok(None);
    }

    let row = sqlx::query_as::<_, CommentRow>(&format!(
        "SELECT {COMMENT_COLUMNS} FROM comment WHERE id = $1 AND status = 1 LIMIT 1"
    ))
    .bind(comment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to query liked comment: {error}")))?;
    tx.commit().await.map_err(|error| {
        AppError::internal(format!(
            "Failed to commit comment like transaction: {error}"
        ))
    })?;
    Ok(row)
}

pub async fn parent_exists(
    pool: &PgPool,
    parent_id: i64,
    target_type: &str,
    target_id: i64,
) -> AppResult<bool> {
    sqlx::query_scalar::<_, i64>(
        "SELECT id::bigint FROM comment \
         WHERE id = $1 AND target_type = $2 AND target_id = $3 LIMIT 1",
    )
    .bind(parent_id)
    .bind(target_type)
    .bind(target_id)
    .fetch_optional(pool)
    .await
    .map(|row| row.is_some())
    .map_err(|error| AppError::internal(format!("Failed to validate parent comment: {error}")))
}

pub async fn count_recent_by_ip(pool: &PgPool, ip: &str, cutoff: NaiveDateTime) -> AppResult<i64> {
    sqlx::query_scalar("SELECT COUNT(id) FROM comment WHERE ip = $1 AND create_time >= $2")
        .bind(ip)
        .bind(cutoff)
        .fetch_one(pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to check comment rate limit: {error}")))
}

pub async fn duplicate_exists(
    pool: &PgPool,
    comment: &NewComment<'_>,
    cutoff: NaiveDateTime,
) -> AppResult<bool> {
    let row = if let Some(ip) = comment.ip {
        sqlx::query_scalar::<_, i64>(
            r#"
            SELECT id::bigint FROM comment
            WHERE target_type = $1 AND target_id = $2 AND parent_id = $3
              AND nickname = $4 AND content = $5 AND create_time >= $6 AND ip = $7
            ORDER BY id DESC LIMIT 1
            "#,
        )
        .bind(comment.target_type)
        .bind(comment.target_id)
        .bind(comment.parent_id)
        .bind(comment.nickname)
        .bind(comment.content)
        .bind(cutoff)
        .bind(ip)
        .fetch_optional(pool)
        .await
    } else {
        sqlx::query_scalar::<_, i64>(
            r#"
            SELECT id::bigint FROM comment
            WHERE target_type = $1 AND target_id = $2 AND parent_id = $3
              AND nickname = $4 AND content = $5 AND create_time >= $6
            ORDER BY id DESC LIMIT 1
            "#,
        )
        .bind(comment.target_type)
        .bind(comment.target_id)
        .bind(comment.parent_id)
        .bind(comment.nickname)
        .bind(comment.content)
        .bind(cutoff)
        .fetch_optional(pool)
        .await
    };
    row.map(|value| value.is_some())
        .map_err(|error| AppError::internal(format!("Failed to check duplicate comment: {error}")))
}
