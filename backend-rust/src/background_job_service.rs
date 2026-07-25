use std::{future::Future, pin::Pin, time::Duration};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    background_job_repository::{self, BackgroundJobItem},
    error::{AppError, AppResult},
    state::AppState,
};

pub type JobFuture = Pin<Box<dyn Future<Output = AppResult<Value>> + Send + 'static>>;

#[derive(Default)]
pub struct JobOptions {
    pub max_attempts: i16,
    pub dedupe_key: Option<String>,
}

#[derive(Serialize)]
pub struct BackgroundJobCreatedResponse {
    pub data: BackgroundJobCreatedData,
}

#[derive(Serialize)]
pub struct BackgroundJobCreatedData {
    pub id: Uuid,
    pub status: &'static str,
}

pub fn created_response(job_id: Uuid) -> BackgroundJobCreatedResponse {
    BackgroundJobCreatedResponse {
        data: BackgroundJobCreatedData {
            id: job_id,
            status: "queued",
        },
    }
}

pub async fn recover_interrupted_jobs(state: &AppState) -> AppResult<u64> {
    background_job_repository::recover_interrupted(&state.db_pool).await
}

pub async fn cancel(state: &AppState, job_id: Uuid) -> AppResult<BackgroundJobItem> {
    let existing = background_job_repository::get(&state.db_pool, job_id).await?;
    if !background_job_repository::cancel(&state.db_pool, job_id).await? {
        return Err(AppError::Conflict(format!(
            "Background job is already {}",
            existing.status
        )));
    }
    if let Some(handle) = state.background_job_handles.lock().await.remove(&job_id) {
        handle.abort();
    }
    background_job_repository::get(&state.db_pool, job_id).await
}

pub async fn spawn<F>(
    state: &AppState,
    job_type: &str,
    requested_by: &str,
    options: JobOptions,
    task: F,
) -> AppResult<Uuid>
where
    F: Fn(AppState) -> JobFuture + Send + Sync + 'static,
{
    let job_id = Uuid::new_v4();
    let max_attempts = options.max_attempts.clamp(1, 10);
    let dedupe_key = options
        .dedupe_key
        .map(|value| value.trim().chars().take(255).collect::<String>())
        .filter(|value| !value.is_empty());
    if let Err(error) = background_job_repository::insert(
        &state.db_pool,
        job_id,
        job_type,
        requested_by,
        max_attempts,
        dedupe_key.as_deref(),
    )
    .await
    {
        if let (Some(dedupe_key), sqlx::Error::Database(database_error)) = (&dedupe_key, &error)
            && database_error.code().as_deref() == Some("23505")
            && let Some(existing_id) =
                background_job_repository::find_active_by_dedupe(&state.db_pool, dedupe_key).await?
        {
            return Ok(existing_id);
        }
        return Err(AppError::internal(format!(
            "Failed to create background job: {error}"
        )));
    }

    let task_state = state.clone();
    let tracker = state.background_tasks.clone();
    let handles = state.background_job_handles.clone();
    let (start_tx, start_rx) = tokio::sync::oneshot::channel::<()>();
    let join_handle = tracker.spawn(async move {
        let _ = start_rx.await;
        for attempt in 1..=max_attempts {
            if let Err(error) =
                background_job_repository::mark_running(&task_state.db_pool, job_id, attempt).await
            {
                tracing::error!(job_id = %job_id, error = %error, "failed to start background job");
                break;
            }
            match task(task_state.clone()).await {
                Ok(result) => {
                    if let Err(error) = background_job_repository::mark_succeeded(
                        &task_state.db_pool,
                        job_id,
                        result,
                    )
                    .await
                    {
                        tracing::error!(job_id = %job_id, error = %error, "failed to finish background job");
                    }
                    break;
                }
                Err(error) if error.is_retryable() && attempt < max_attempts => {
                    if let Err(store_error) = background_job_repository::mark_retrying(
                        &task_state.db_pool,
                        job_id,
                        &error.to_string(),
                        attempt,
                        max_attempts,
                    )
                    .await
                    {
                        tracing::error!(job_id = %job_id, error = %store_error, "failed to record background job retry");
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(1_u64 << (attempt - 1))).await;
                }
                Err(error) => {
                    if let Err(store_error) = background_job_repository::mark_failed(
                        &task_state.db_pool,
                        job_id,
                        &error.to_string(),
                    )
                    .await
                    {
                        tracing::error!(job_id = %job_id, error = %store_error, "failed to record background job failure");
                    }
                    break;
                }
            }
        }
        handles.lock().await.remove(&job_id);
    });
    state
        .background_job_handles
        .lock()
        .await
        .insert(job_id, join_handle.abort_handle());
    let _ = start_tx.send(());
    Ok(job_id)
}
