use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    background_job_repository::{self, BackgroundJobItem},
    background_job_service,
    error::{AppError, AppResult},
    state::AppState,
};

use super::admin_auth;

#[derive(Deserialize)]
pub struct BackgroundJobQuery {
    status: Option<String>,
    limit: Option<i64>,
}

#[derive(Serialize)]
pub struct BackgroundJobListResponse {
    data: Vec<BackgroundJobItem>,
}

#[derive(Serialize)]
pub struct BackgroundJobDetailResponse {
    data: BackgroundJobItem,
}

pub async fn list_jobs(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<BackgroundJobQuery>,
) -> AppResult<Json<BackgroundJobListResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let status = query.status.unwrap_or_default().trim().to_ascii_lowercase();
    if !status.is_empty()
        && !matches!(
            status.as_str(),
            "queued" | "running" | "succeeded" | "failed" | "cancelled"
        )
    {
        return Err(AppError::Unprocessable(crate::i18n::current_message(
            "job.invalid_status",
        )));
    }
    let requested_by = if principal.role == "super_admin" || principal.role == "operator" {
        None
    } else {
        Some(principal.account.as_str())
    };
    let data = background_job_repository::list(
        &state.db_pool,
        &status,
        requested_by,
        query.limit.unwrap_or(100).clamp(1, 500),
    )
    .await?;
    Ok(Json(BackgroundJobListResponse { data }))
}

pub async fn get_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(job_id): Path<Uuid>,
) -> AppResult<Json<BackgroundJobDetailResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let data = background_job_repository::get(&state.db_pool, job_id).await?;
    authorize_job(&principal.role, &principal.account, &data)?;
    Ok(Json(BackgroundJobDetailResponse { data }))
}

pub async fn cancel_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(job_id): Path<Uuid>,
) -> AppResult<Json<BackgroundJobDetailResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let existing = background_job_repository::get(&state.db_pool, job_id).await?;
    authorize_job(&principal.role, &principal.account, &existing)?;
    let data = background_job_service::cancel(&state, job_id).await?;
    Ok(Json(BackgroundJobDetailResponse { data }))
}

fn authorize_job(role: &str, account: &str, job: &BackgroundJobItem) -> AppResult<()> {
    if role != "super_admin" && role != "operator" && job.requested_by != account {
        return Err(AppError::Forbidden(crate::i18n::current_message(
            "job.forbidden",
        )));
    }
    Ok(())
}
