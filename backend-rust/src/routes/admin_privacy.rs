use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, Method},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

use super::admin_auth;

#[derive(Deserialize)]
pub struct PrivacyExportQuery {
    email: String,
}

#[derive(Serialize)]
pub struct PrivacyExportResponse {
    data: Value,
}

#[derive(Deserialize)]
pub struct PrivacyAnonymizePayload {
    email: String,
    confirm: bool,
}

#[derive(Deserialize)]
pub struct PrivacyRetentionPayload {
    comment_pii_days: Option<i64>,
    friend_apply_pii_days: Option<i64>,
    mail_log_days: Option<i64>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Serialize)]
pub struct PrivacyActionResponse {
    success: bool,
    dry_run: bool,
    comments: u64,
    friend_applications: u64,
    mail_logs: u64,
}

pub async fn export_by_email(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<PrivacyExportQuery>,
) -> AppResult<Json<PrivacyExportResponse>> {
    require_super_admin(&state, &method, &headers).await?;
    let email = normalize_email(&query.email)?;
    let comments = query_json_rows(
        &state,
        r#"
        SELECT id, parent_id, target_type, target_id, content, nickname, email, website,
               like_count, status, is_admin, ip, create_time, update_time
        FROM comment WHERE LOWER(email) = LOWER($1) ORDER BY id ASC
        "#,
        &email,
    )
    .await?;
    let friend_applications = query_json_rows(
        &state,
        r#"
        SELECT id, site_title, site_url, site_description, site_icon, contact,
               status::text AS status, ip, user_agent, create_time, update_time
        FROM friend_apply WHERE LOWER(contact) = LOWER($1) ORDER BY id ASC
        "#,
        &email,
    )
    .await?;
    let mail_logs = query_json_rows(
        &state,
        r#"
        SELECT id, category, template_key, to_email, subject, body, status::text AS status,
               error_message, trigger_comment_id, created_at, sent_at
        FROM mail_log WHERE LOWER(to_email) = LOWER($1) ORDER BY id ASC
        "#,
        &email,
    )
    .await?;
    Ok(Json(PrivacyExportResponse {
        data: json!({
            "subject": email,
            "exported_at": Utc::now().to_rfc3339(),
            "comments": comments,
            "friend_applications": friend_applications,
            "mail_logs": mail_logs
        }),
    }))
}

pub async fn anonymize_by_email(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<PrivacyAnonymizePayload>,
) -> AppResult<Json<PrivacyActionResponse>> {
    require_super_admin(&state, &method, &headers).await?;
    if !payload.confirm {
        return Err(AppError::Conflict(
            "confirm=true is required to anonymize personal data".to_string(),
        ));
    }
    let email = normalize_email(&payload.email)?;
    let anonymous_name = format!(
        "anonymous-{}",
        &hex::encode(Sha256::digest(email.as_bytes()))[..12]
    );
    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin privacy transaction: {error}"))
    })?;
    let comments = sqlx::query(
        "UPDATE comment SET nickname = $2, email = NULL, website = NULL, ip = NULL WHERE LOWER(email) = LOWER($1)",
    )
    .bind(&email)
    .bind(anonymous_name)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to anonymize comments: {error}")))?
    .rows_affected();
    let friend_applications = sqlx::query(
        "UPDATE friend_apply SET contact = NULL, ip = NULL, user_agent = NULL WHERE LOWER(contact) = LOWER($1)",
    )
    .bind(&email)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to anonymize friend applications: {error}")))?
    .rows_affected();
    let mail_logs = sqlx::query(
        "UPDATE mail_log SET to_email = 'redacted@invalid', subject = '[redacted]', body = '[redacted]', error_message = NULL WHERE LOWER(to_email) = LOWER($1)",
    )
    .bind(&email)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to anonymize mail logs: {error}")))?
    .rows_affected();
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit privacy transaction: {error}"))
    })?;
    state.runtime_cache.delete_prefix("comments:").await;
    Ok(Json(PrivacyActionResponse {
        success: true,
        dry_run: false,
        comments,
        friend_applications,
        mail_logs,
    }))
}

pub async fn apply_retention(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<PrivacyRetentionPayload>,
) -> AppResult<Json<PrivacyActionResponse>> {
    require_super_admin(&state, &method, &headers).await?;
    let comment_days = validate_retention_days(payload.comment_pii_days, "comment_pii_days")?;
    let friend_days =
        validate_retention_days(payload.friend_apply_pii_days, "friend_apply_pii_days")?;
    let mail_days = validate_retention_days(payload.mail_log_days, "mail_log_days")?;
    if comment_days.is_none() && friend_days.is_none() && mail_days.is_none() {
        return Err(AppError::Unprocessable(
            "At least one retention period is required".to_string(),
        ));
    }

    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin retention transaction: {error}"))
    })?;
    let comments = retention_count_or_update(
        &mut tx,
        "comment",
        "create_time",
        comment_days,
        payload.dry_run,
        "email = NULL, website = NULL, ip = NULL",
    )
    .await?;
    let friend_applications = retention_count_or_update(
        &mut tx,
        "friend_apply",
        "create_time",
        friend_days,
        payload.dry_run,
        "contact = NULL, ip = NULL, user_agent = NULL",
    )
    .await?;
    let mail_logs = if let Some(days) = mail_days {
        let sql = if payload.dry_run {
            "SELECT COUNT(*)::bigint FROM mail_log WHERE created_at < CURRENT_TIMESTAMP - ($1::bigint * INTERVAL '1 day')"
        } else {
            "WITH removed AS (DELETE FROM mail_log WHERE created_at < CURRENT_TIMESTAMP - ($1::bigint * INTERVAL '1 day') RETURNING 1) SELECT COUNT(*)::bigint FROM removed"
        };
        sqlx::query_scalar::<_, i64>(sql)
            .bind(days)
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to apply mail retention: {error}"))
            })?
            .max(0) as u64
    } else {
        0
    };
    if payload.dry_run {
        tx.rollback().await.map_err(|error| {
            AppError::internal(format!("Failed to rollback retention preview: {error}"))
        })?;
    } else {
        tx.commit().await.map_err(|error| {
            AppError::internal(format!("Failed to commit retention transaction: {error}"))
        })?;
        state.runtime_cache.delete_prefix("comments:").await;
    }
    Ok(Json(PrivacyActionResponse {
        success: true,
        dry_run: payload.dry_run,
        comments,
        friend_applications,
        mail_logs,
    }))
}

async fn require_super_admin(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
) -> AppResult<()> {
    let principal = admin_auth::require_admin_principal(state, method, headers).await?;
    if principal.role != "super_admin" {
        return Err(AppError::Forbidden(
            "Only super_admin can manage privacy data".to_string(),
        ));
    }
    Ok(())
}

async fn query_json_rows(state: &AppState, sql: &str, email: &str) -> AppResult<Value> {
    let wrapped =
        format!("SELECT COALESCE(json_agg(row_data), '[]'::json)::text FROM ({sql}) row_data");
    let raw = sqlx::query_scalar::<_, Option<String>>(&wrapped)
        .bind(email)
        .fetch_one(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to export privacy data: {error}")))?
        .unwrap_or_else(|| "[]".to_string());
    serde_json::from_str(&raw)
        .map_err(|error| AppError::internal(format!("Failed to encode privacy export: {error}")))
}

async fn retention_count_or_update(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    table: &str,
    time_column: &str,
    days: Option<i64>,
    dry_run: bool,
    assignments: &str,
) -> AppResult<u64> {
    let Some(days) = days else {
        return Ok(0);
    };
    let sql = if dry_run {
        format!(
            "SELECT COUNT(*)::bigint FROM {table} WHERE {time_column} < CURRENT_TIMESTAMP - ($1::bigint * INTERVAL '1 day')"
        )
    } else {
        format!(
            "WITH changed AS (UPDATE {table} SET {assignments} WHERE {time_column} < CURRENT_TIMESTAMP - ($1::bigint * INTERVAL '1 day') RETURNING 1) SELECT COUNT(*)::bigint FROM changed"
        )
    };
    let count = sqlx::query_scalar::<_, i64>(&sql)
        .bind(days)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| {
            AppError::internal(format!("Failed to apply retention policy: {error}"))
        })?;
    Ok(count.max(0) as u64)
}

fn normalize_email(value: &str) -> AppResult<String> {
    let email = value.trim().to_ascii_lowercase();
    if email.is_empty() || email.len() > 255 || !email.contains('@') {
        return Err(AppError::Unprocessable("Invalid email address".to_string()));
    }
    Ok(email)
}

fn validate_retention_days(value: Option<i64>, field: &str) -> AppResult<Option<i64>> {
    match value {
        Some(days) if (1..=3650).contains(&days) => Ok(Some(days)),
        Some(_) => Err(AppError::Unprocessable(format!(
            "{field} must be between 1 and 3650"
        ))),
        None => Ok(None),
    }
}
