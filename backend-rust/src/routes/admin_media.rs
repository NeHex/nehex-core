use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{HeaderMap, Method},
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use tokio::time::{Duration, timeout};

use crate::{
    background_job_service,
    error::{AppError, AppResult},
    state::AppState,
    storage_local,
};

use super::admin_auth;

#[derive(Serialize)]
pub struct AdminActionResponse {
    success: bool,
    message: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct MediaFolderItem {
    id: i64,
    name: String,
    image_count: i64,
    create_time: NaiveDateTime,
    update_time: NaiveDateTime,
}

#[derive(sqlx::FromRow, Serialize)]
struct MediaImageItem {
    id: i64,
    folder_id: Option<i64>,
    media_type: String,
    provider: String,
    key: String,
    url: String,
    file_name: Option<String>,
    content_type: Option<String>,
    size_bytes: i64,
    is_public: bool,
    create_time: NaiveDateTime,
}

#[derive(Serialize)]
struct AdminMediaLibraryData {
    folders: Vec<MediaFolderItem>,
    uncategorized: Vec<MediaImageItem>,
}

#[derive(Serialize)]
pub struct AdminMediaLibraryResponse {
    data: AdminMediaLibraryData,
}

#[derive(Serialize)]
pub struct AdminMediaFolderDetailResponse {
    data: MediaFolderItem,
}

#[derive(Serialize)]
pub struct AdminMediaImageDetailResponse {
    data: MediaImageItem,
}

#[derive(Serialize)]
pub struct AdminMediaImageListResponse {
    data: Vec<MediaImageItem>,
}

#[derive(Serialize)]
pub struct AdminStorageUploadResponse {
    data: AdminStorageUploadData,
}

#[derive(Serialize)]
struct AdminStorageUploadData {
    provider: String,
    key: String,
    url: String,
}

#[derive(Deserialize)]
pub struct MediaFolderNamePayload {
    name: String,
}

#[derive(Deserialize)]
pub struct MediaImageMovePayload {
    ids: Vec<i64>,
    folder_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct MediaImageVisibilityPayload {
    is_public: bool,
}

#[derive(Deserialize)]
pub struct DirectUploadCreatePayload {
    file_name: String,
    content_type: String,
    size_bytes: u64,
}

#[derive(Serialize)]
pub struct DirectUploadCreateResponse {
    data: DirectUploadCreateData,
}

#[derive(Serialize)]
struct DirectUploadCreateData {
    provider: String,
    key: String,
    upload_url: String,
    expires_seconds: u64,
    completion_token: String,
}

#[derive(Clone, Deserialize)]
pub struct DirectUploadCompletePayload {
    provider: String,
    key: String,
    file_name: String,
    content_type: String,
    size_bytes: u64,
    completion_token: String,
}

pub async fn admin_create_direct_upload(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<DirectUploadCreatePayload>,
) -> AppResult<Json<DirectUploadCreateResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    enforce_upload_rate_limit(&state, &principal.account).await?;
    let intent = storage_local::create_presigned_direct_upload(
        &state,
        &payload.file_name,
        &payload.content_type,
        payload.size_bytes,
    )
    .await?;
    let completion_token = random_direct_upload_token();
    let token_hash = hex::encode(Sha256::digest(completion_token.as_bytes()));
    let binding = direct_upload_binding(
        &principal.account,
        &intent.provider,
        &intent.key,
        &payload.file_name,
        &payload.content_type,
        payload.size_bytes,
    );
    state
        .security_store
        .issue_one_time_confirmation(&token_hash, &binding, intent.expires_seconds)
        .await?;
    Ok(Json(DirectUploadCreateResponse {
        data: DirectUploadCreateData {
            provider: intent.provider,
            key: intent.key,
            upload_url: intent.upload_url,
            expires_seconds: intent.expires_seconds,
            completion_token,
        },
    }))
}

pub async fn admin_complete_direct_upload(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<DirectUploadCompletePayload>,
) -> AppResult<Json<AdminMediaImageDetailResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    validate_direct_upload_completion(&state, &principal.account, &payload).await?;
    let data = complete_direct_upload(&state, payload).await?;
    Ok(Json(AdminMediaImageDetailResponse { data }))
}

pub async fn admin_complete_direct_upload_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<DirectUploadCompletePayload>,
) -> AppResult<Json<background_job_service::BackgroundJobCreatedResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    validate_direct_upload_completion(&state, &principal.account, &payload).await?;
    let dedupe_key = format!(
        "direct-upload-complete:{}:{}",
        payload.provider.trim().to_ascii_lowercase(),
        payload.key.trim()
    );
    let job_id = background_job_service::spawn(
        &state,
        "media.direct_upload_complete",
        &principal.account,
        background_job_service::JobOptions {
            max_attempts: 3,
            dedupe_key: Some(dedupe_key),
        },
        move |state| {
            let payload = payload.clone();
            Box::pin(async move {
                let image = complete_direct_upload(&state, payload).await?;
                serde_json::to_value(image).map_err(|error| {
                    AppError::internal(format!("Failed to serialize media job result: {error}"))
                })
            })
        },
    )
    .await?;
    Ok(Json(background_job_service::created_response(job_id)))
}

async fn validate_direct_upload_completion(
    state: &AppState,
    account: &str,
    payload: &DirectUploadCompletePayload,
) -> AppResult<()> {
    let token_hash = hex::encode(Sha256::digest(payload.completion_token.trim().as_bytes()));
    let binding = direct_upload_binding(
        account,
        &payload.provider,
        &payload.key,
        &payload.file_name,
        &payload.content_type,
        payload.size_bytes,
    );
    if !state
        .security_store
        .consume_one_time_confirmation(&token_hash, &binding)
        .await?
    {
        return Err(AppError::Forbidden(
            "Direct upload completion token is invalid or expired".to_string(),
        ));
    }
    Ok(())
}

async fn complete_direct_upload(
    state: &AppState,
    payload: DirectUploadCompletePayload,
) -> AppResult<MediaImageItem> {
    let _permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::TooManyRequests(crate::i18n::current_message("upload.too_many")))?;
    let staging = storage_local::download_direct_upload(
        state,
        &payload.provider,
        &payload.key,
        payload.size_bytes,
    )
    .await?;
    if !staging
        .content_type
        .trim()
        .eq_ignore_ascii_case(payload.content_type.trim())
    {
        let _ = storage_local::delete_uploaded_object(state, &payload.provider, &payload.key).await;
        return Err(AppError::Unprocessable(
            "Direct upload object content_type does not match the signed request".to_string(),
        ));
    }
    let upload = storage_local::upload_file_from_path(
        state,
        &payload.file_name,
        &payload.content_type,
        &staging.path,
        staging.size_bytes,
        false,
    )
    .await?;
    let row_result = sqlx::query(
        r#"
        INSERT INTO media_image (folder_id, provider, storage_key, url, file_name, content_type, size_bytes, is_public)
        VALUES (NULL, $1, $2, $3, $4, $5, $6, FALSE)
        RETURNING id::bigint AS id, folder_id::bigint AS folder_id, provider, storage_key,
                  url, file_name, content_type, size_bytes::bigint AS size_bytes,
                  is_public, create_time
        "#,
    )
    .bind(upload.provider.clone())
    .bind(upload.key.clone())
    .bind(upload.url.clone())
    .bind(payload.file_name)
    .bind(upload.content_type)
    .bind(upload.size_bytes.min(i64::MAX as u64) as i64)
    .fetch_one(&state.db_pool)
    .await;
    let row = match row_result {
        Ok(row) => row,
        Err(error) => {
            let _ =
                storage_local::delete_uploaded_object(state, &upload.provider, &upload.key).await;
            return Err(map_unique_violation("Image record already exists")(error));
        }
    };
    if let Err(error) =
        storage_local::delete_uploaded_object(state, &payload.provider, &payload.key).await
    {
        tracing::warn!(
            storage_provider = %payload.provider,
            storage_key = %payload.key,
            error = %error,
            "failed to clean direct upload staging object"
        );
    }
    crate::metrics::record_upload(upload.size_bytes);
    Ok(map_media_image_item(row))
}

pub async fn admin_get_media_library(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminMediaLibraryResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let folders = sqlx::query_as::<_, MediaFolderItem>(
        r#"
        SELECT
            f.id::bigint AS id,
            f.name,
            COALESCE(c.image_count, 0)::bigint AS image_count,
            f.create_time,
            f.update_time
        FROM media_folder f
        LEFT JOIN (
            SELECT folder_id, COUNT(*)::bigint AS image_count
            FROM media_image
            WHERE folder_id IS NOT NULL
            GROUP BY folder_id
        ) c ON c.folder_id = f.id
        ORDER BY f.name ASC, f.id ASC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list media folders: {error}")))?;

    let uncategorized = query_media_images(&state, "WHERE folder_id IS NULL").await?;

    Ok(Json(AdminMediaLibraryResponse {
        data: AdminMediaLibraryData {
            folders,
            uncategorized,
        },
    }))
}

pub async fn admin_get_media_folder_images(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(folder_id): Path<i64>,
) -> AppResult<Json<AdminMediaImageListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    if folder_id <= 0 {
        return Err(AppError::not_found("Media folder not found"));
    }

    let exists =
        sqlx::query_scalar::<_, i64>("SELECT id::bigint FROM media_folder WHERE id = $1 LIMIT 1")
            .bind(folder_id)
            .fetch_optional(&state.db_pool)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to inspect media folder: {error}"))
            })?;
    if exists.is_none() {
        return Err(AppError::not_found("Media folder not found"));
    }

    let rows = sqlx::query(
        r#"
        SELECT
            id::bigint AS id,
            folder_id::bigint AS folder_id,
            provider,
            storage_key,
            url,
            file_name,
            content_type,
            size_bytes::bigint AS size_bytes,
            is_public,
            create_time
        FROM media_image
        WHERE folder_id = $1
        ORDER BY create_time DESC, id DESC
        "#,
    )
    .bind(folder_id)
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list media images: {error}")))?;

    let images = rows
        .into_iter()
        .map(map_media_image_item)
        .collect::<Vec<_>>();
    Ok(Json(AdminMediaImageListResponse { data: images }))
}

pub async fn admin_create_media_folder(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<MediaFolderNamePayload>,
) -> AppResult<Json<AdminMediaFolderDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let name = normalize_required_text(payload.name, "name")?;

    let data = sqlx::query_as::<_, MediaFolderItem>(
        r#"
        INSERT INTO media_folder (name)
        VALUES ($1)
        RETURNING id::bigint AS id, name, 0::bigint AS image_count, create_time, update_time
        "#,
    )
    .bind(name)
    .fetch_one(&state.db_pool)
    .await
    .map_err(map_unique_violation("Folder name already exists"))?;

    Ok(Json(AdminMediaFolderDetailResponse { data }))
}

pub async fn admin_rename_media_folder(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(folder_id): Path<i64>,
    Json(payload): Json<MediaFolderNamePayload>,
) -> AppResult<Json<AdminMediaFolderDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let name = normalize_required_text(payload.name, "name")?;

    let data = sqlx::query_as::<_, MediaFolderItem>(
        r#"
        UPDATE media_folder
        SET name = $2, update_time = CURRENT_TIMESTAMP
        WHERE id = $1
        RETURNING
            id::bigint AS id,
            name,
            (
                SELECT COUNT(*)::bigint FROM media_image WHERE folder_id = media_folder.id
            ) AS image_count,
            create_time,
            update_time
        "#,
    )
    .bind(folder_id)
    .bind(name)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(map_unique_violation("Folder name already exists"))?
    .ok_or_else(|| AppError::not_found("Media folder not found"))?;

    Ok(Json(AdminMediaFolderDetailResponse { data }))
}

pub async fn admin_delete_media_folder(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(folder_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let mut tx =
        state.db_pool.begin().await.map_err(|error| {
            AppError::internal(format!("Failed to begin media folder tx: {error}"))
        })?;

    let exists =
        sqlx::query_scalar::<_, i64>("SELECT id::bigint FROM media_folder WHERE id = $1 LIMIT 1")
            .bind(folder_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to inspect media folder: {error}"))
            })?;
    if exists.is_none() {
        return Err(AppError::not_found("Media folder not found"));
    }

    let moved = sqlx::query("UPDATE media_image SET folder_id = NULL WHERE folder_id = $1")
        .bind(folder_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to move folder images: {error}")))?
        .rows_affected();

    sqlx::query("DELETE FROM media_folder WHERE id = $1")
        .bind(folder_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to delete media folder: {error}")))?;

    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit media folder tx: {error}"))
    })?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: format!("Folder deleted and moved {moved} asset(s) to uncategorized"),
    }))
}

pub async fn admin_upload_media_image(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    multipart: Multipart,
) -> AppResult<Json<AdminMediaImageDetailResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    enforce_upload_rate_limit(&state, &principal.account).await?;
    let _permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::TooManyRequests(crate::i18n::current_message("upload.too_many")))?;
    let upload_file = timeout(
        Duration::from_secs(state.settings.upload_timeout_seconds.max(1)),
        read_multipart_file(multipart, 200 * 1024 * 1024),
    )
    .await
    .map_err(|_| AppError::Unprocessable(crate::i18n::current_message("upload.timeout")))??;

    let upload = storage_local::upload_file_from_path(
        &state,
        &upload_file.file_name,
        &upload_file.content_type,
        &upload_file.path,
        upload_file.size_bytes,
        false,
    )
    .await?;
    crate::metrics::record_upload(upload_file.size_bytes);

    let row_result = sqlx::query(
        r#"
        INSERT INTO media_image (folder_id, provider, storage_key, url, file_name, content_type, size_bytes, is_public)
        VALUES (NULL, $1, $2, $3, $4, $5, $6, FALSE)
        RETURNING
            id::bigint AS id,
            folder_id::bigint AS folder_id,
            provider,
            storage_key,
            url,
            file_name,
            content_type,
            size_bytes::bigint AS size_bytes,
            create_time
        "#,
    )
    .bind(upload.provider.clone())
    .bind(upload.key.clone())
    .bind(upload.url.clone())
    .bind(upload_file.file_name.clone())
    .bind(upload.content_type)
    .bind(upload.size_bytes.min(i64::MAX as u64) as i64)
    .fetch_one(&state.db_pool)
    .await;
    let row = match row_result {
        Ok(row) => row,
        Err(error) => {
            if let Err(cleanup_error) =
                storage_local::delete_uploaded_object(&state, &upload.provider, &upload.key).await
            {
                tracing::error!(
                    storage_provider = %upload.provider,
                    storage_key = %upload.key,
                    error = %cleanup_error,
                    "failed to compensate media upload after database error"
                );
            }
            return Err(map_unique_violation("Image record already exists")(error));
        }
    };

    Ok(Json(AdminMediaImageDetailResponse {
        data: map_media_image_item(row),
    }))
}

pub async fn admin_move_media_images(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<MediaImageMovePayload>,
) -> AppResult<Json<AdminActionResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let mut ids = payload
        .ids
        .into_iter()
        .filter(|value| *value > 0)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();

    if ids.is_empty() {
        return Ok(Json(AdminActionResponse {
            success: true,
            message: "Moved 0 asset(s)".to_string(),
        }));
    }

    if let Some(folder_id) = payload.folder_id {
        let exists = sqlx::query_scalar::<_, i64>(
            "SELECT id::bigint FROM media_folder WHERE id = $1 LIMIT 1",
        )
        .bind(folder_id)
        .fetch_optional(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to inspect media folder: {error}")))?;
        if exists.is_none() {
            return Err(AppError::not_found("Media folder not found"));
        }
    }

    let changed = sqlx::query(
        "UPDATE media_image SET folder_id = $2 WHERE id = ANY($1) AND folder_id IS DISTINCT FROM $2",
    )
    .bind(ids)
    .bind(payload.folder_id)
    .execute(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to move media images: {error}")))?
    .rows_affected();

    Ok(Json(AdminActionResponse {
        success: true,
        message: format!("Moved {changed} asset(s)"),
    }))
}

pub async fn admin_delete_media_image(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(image_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to start media delete transaction: {error}"))
    })?;
    let media =
        sqlx::query("SELECT provider, storage_key FROM media_image WHERE id = $1 FOR UPDATE")
            .bind(image_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| AppError::internal(format!("Failed to load media image: {error}")))?
            .ok_or_else(|| AppError::not_found("Media image not found"))?;
    let provider = media.try_get::<String, _>("provider").unwrap_or_default();
    let storage_key = media
        .try_get::<String, _>("storage_key")
        .unwrap_or_default();
    storage_local::delete_uploaded_object(&state, &provider, &storage_key).await?;
    sqlx::query("DELETE FROM media_image WHERE id = $1")
        .bind(image_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to delete media image: {error}")))?;
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit media image delete: {error}"))
    })?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Media image deleted".to_string(),
    }))
}

pub async fn admin_update_media_image_visibility(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(image_id): Path<i64>,
    Json(payload): Json<MediaImageVisibilityPayload>,
) -> AppResult<Json<AdminMediaImageDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let row = sqlx::query(
        r#"
        UPDATE media_image SET is_public = $2 WHERE id = $1
        RETURNING id::bigint AS id, folder_id::bigint AS folder_id, provider, storage_key,
            url, file_name, content_type, size_bytes::bigint AS size_bytes, is_public, create_time
        "#,
    )
    .bind(image_id)
    .bind(payload.is_public)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to update media visibility: {error}")))?
    .ok_or_else(|| AppError::not_found("Media image not found"))?;
    Ok(Json(AdminMediaImageDetailResponse {
        data: map_media_image_item(row),
    }))
}

pub async fn admin_upload_storage_image(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    multipart: Multipart,
) -> AppResult<Json<AdminStorageUploadResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    enforce_upload_rate_limit(&state, &principal.account).await?;
    let _permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::TooManyRequests(crate::i18n::current_message("upload.too_many")))?;
    let upload_file = timeout(
        Duration::from_secs(state.settings.upload_timeout_seconds.max(1)),
        read_multipart_file(multipart, 20 * 1024 * 1024),
    )
    .await
    .map_err(|_| AppError::Unprocessable(crate::i18n::current_message("upload.timeout")))??;

    let upload = storage_local::upload_file_from_path(
        &state,
        &upload_file.file_name,
        &upload_file.content_type,
        &upload_file.path,
        upload_file.size_bytes,
        true,
    )
    .await?;
    crate::metrics::record_upload(upload_file.size_bytes);

    let row_result = sqlx::query(
        r#"
        INSERT INTO media_image (folder_id, provider, storage_key, url, file_name, content_type, size_bytes, is_public)
        VALUES (NULL, $1, $2, $3, $4, $5, $6, FALSE)
        RETURNING provider, storage_key, url
        "#,
    )
    .bind(upload.provider.clone())
    .bind(upload.key.clone())
    .bind(upload.url.clone())
    .bind(upload_file.file_name.clone())
    .bind(upload.content_type)
    .bind(upload.size_bytes.min(i64::MAX as u64) as i64)
    .fetch_one(&state.db_pool)
    .await;
    let row = match row_result {
        Ok(row) => row,
        Err(error) => {
            if let Err(cleanup_error) =
                storage_local::delete_uploaded_object(&state, &upload.provider, &upload.key).await
            {
                tracing::error!(
                    storage_provider = %upload.provider,
                    storage_key = %upload.key,
                    error = %cleanup_error,
                    "failed to compensate storage image upload after database error"
                );
            }
            return Err(map_unique_violation("Image record already exists")(error));
        }
    };

    Ok(Json(AdminStorageUploadResponse {
        data: AdminStorageUploadData {
            provider: row
                .try_get::<String, _>("provider")
                .unwrap_or(upload.provider),
            key: row
                .try_get::<String, _>("storage_key")
                .unwrap_or(upload.key),
            url: row.try_get::<String, _>("url").unwrap_or(upload.url),
        },
    }))
}

struct TempUploadFile {
    file_name: String,
    content_type: String,
    path: PathBuf,
    size_bytes: u64,
}

impl Drop for TempUploadFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn read_multipart_file(
    mut multipart: Multipart,
    max_bytes: u64,
) -> AppResult<TempUploadFile> {
    let mut upload = None;
    loop {
        let field = multipart.next_field().await.map_err(|error| {
            AppError::Unprocessable(format!("Invalid multipart payload: {error}"))
        })?;
        let Some(field) = field else {
            break;
        };

        if field.name() != Some("file") {
            return Err(AppError::Unprocessable(
                "Only the multipart field `file` is allowed".to_string(),
            ));
        }

        if upload.is_some() {
            return Err(AppError::Unprocessable(
                "Only one upload file is allowed".to_string(),
            ));
        }

        let file_name = field
            .file_name()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "upload.bin".to_string());
        if file_name.chars().count() > 255 {
            return Err(AppError::Unprocessable(
                "Upload file name is too long".to_string(),
            ));
        }
        let content_type = field
            .content_type()
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let path = std::env::temp_dir().join(format!("nehex-upload-{}", uuid::Uuid::new_v4()));
        let mut output = tokio::fs::File::create(&path).await.map_err(|error| {
            AppError::internal(format!("Failed to create upload temp file: {error}"))
        })?;
        let mut field = field;
        let mut size_bytes = 0_u64;
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|error| AppError::Unprocessable(format!("Invalid upload file: {error}")))?
        {
            size_bytes = size_bytes.saturating_add(chunk.len() as u64);
            if size_bytes > max_bytes {
                drop(output);
                let _ = tokio::fs::remove_file(&path).await;
                return Err(AppError::Unprocessable(format!(
                    "Upload file exceeds {} MB",
                    max_bytes / 1024 / 1024
                )));
            }
            output.write_all(&chunk).await.map_err(|error| {
                AppError::internal(format!("Failed to write upload temp file: {error}"))
            })?;
        }
        output.flush().await.map_err(|error| {
            AppError::internal(format!("Failed to flush upload temp file: {error}"))
        })?;
        upload = Some(TempUploadFile {
            file_name,
            content_type,
            path,
            size_bytes,
        });
    }

    upload.ok_or_else(|| AppError::Unprocessable("Missing upload file field `file`".to_string()))
}

async fn enforce_upload_rate_limit(state: &AppState, account: &str) -> AppResult<()> {
    let account_hash = hex::encode(Sha256::digest(account.trim().as_bytes()));
    state
        .security_store
        .consume_rate_limit(
            &format!("upload:account:{account_hash}"),
            state.settings.upload_rate_limit_per_minute,
            60,
        )
        .await
}

async fn query_media_images(
    state: &AppState,
    where_clause: &str,
) -> AppResult<Vec<MediaImageItem>> {
    let sql = format!(
        r#"
        SELECT
            id::bigint AS id,
            folder_id::bigint AS folder_id,
            provider,
            storage_key,
            url,
            file_name,
            content_type,
            size_bytes::bigint AS size_bytes,
            is_public,
            create_time
        FROM media_image
        {where_clause}
        ORDER BY create_time DESC, id DESC
        "#
    );
    let rows = sqlx::query(&sql)
        .fetch_all(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to list media images: {error}")))?;

    Ok(rows.into_iter().map(map_media_image_item).collect())
}

fn map_media_image_item(row: sqlx::postgres::PgRow) -> MediaImageItem {
    let file_name = row.try_get::<Option<String>, _>("file_name").ok().flatten();
    let content_type = row
        .try_get::<Option<String>, _>("content_type")
        .ok()
        .flatten();
    let provider = row
        .try_get::<String, _>("provider")
        .unwrap_or_else(|_| "local".to_string());
    let key = row.try_get::<String, _>("storage_key").unwrap_or_default();
    let raw_url = row.try_get::<String, _>("url").unwrap_or_default();
    let resolved_url = if is_external_storage_provider(&provider) && !key.trim().is_empty() {
        storage_local::build_object_proxy_path(&key)
    } else {
        raw_url
    };

    MediaImageItem {
        id: row.try_get::<i64, _>("id").unwrap_or_default(),
        folder_id: row.try_get::<Option<i64>, _>("folder_id").ok().flatten(),
        media_type: detect_media_type(content_type.as_deref(), file_name.as_deref()),
        provider,
        key,
        url: resolved_url,
        file_name,
        content_type,
        size_bytes: row
            .try_get::<i64, _>("size_bytes")
            .unwrap_or_default()
            .max(0),
        is_public: row.try_get::<bool, _>("is_public").unwrap_or(true),
        create_time: row
            .try_get::<NaiveDateTime, _>("create_time")
            .unwrap_or_else(|_| chrono::Utc::now().naive_utc()),
    }
}

fn is_external_storage_provider(provider: &str) -> bool {
    matches!(
        provider.trim().to_ascii_lowercase().as_str(),
        "r2" | "s3" | "aliyun_oss" | "oss" | "hi168_s3"
    )
}

fn random_direct_upload_token() -> String {
    use rand::RngCore;
    let mut bytes = [0_u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn direct_upload_binding(
    account: &str,
    provider: &str,
    key: &str,
    file_name: &str,
    content_type: &str,
    size_bytes: u64,
) -> String {
    hex::encode(Sha256::digest(
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            account.trim(),
            provider.trim().to_ascii_lowercase(),
            key.trim(),
            file_name.trim(),
            content_type.trim().to_ascii_lowercase(),
            size_bytes
        )
        .as_bytes(),
    ))
}

fn detect_media_type(content_type: Option<&str>, file_name: Option<&str>) -> String {
    let content_type = content_type.unwrap_or_default().trim().to_lowercase();
    if content_type.starts_with("image/") {
        return "image".to_string();
    }
    if content_type.starts_with("video/") {
        return "video".to_string();
    }
    if content_type.starts_with("audio/") {
        return "audio".to_string();
    }

    let lower_file = file_name.unwrap_or_default().trim().to_lowercase();
    if lower_file.ends_with(".jpg")
        || lower_file.ends_with(".jpeg")
        || lower_file.ends_with(".png")
        || lower_file.ends_with(".webp")
        || lower_file.ends_with(".gif")
        || lower_file.ends_with(".bmp")
        || lower_file.ends_with(".svg")
        || lower_file.ends_with(".avif")
    {
        return "image".to_string();
    }
    if lower_file.ends_with(".mp4")
        || lower_file.ends_with(".webm")
        || lower_file.ends_with(".mov")
        || lower_file.ends_with(".mkv")
        || lower_file.ends_with(".avi")
        || lower_file.ends_with(".ogv")
    {
        return "video".to_string();
    }
    if lower_file.ends_with(".mp3")
        || lower_file.ends_with(".wav")
        || lower_file.ends_with(".ogg")
        || lower_file.ends_with(".flac")
        || lower_file.ends_with(".aac")
        || lower_file.ends_with(".m4a")
    {
        return "audio".to_string();
    }

    "file".to_string()
}

fn normalize_required_text(value: String, field_name: &str) -> AppResult<String> {
    let normalized = value.trim().to_string();
    if normalized.is_empty() {
        return Err(AppError::Unprocessable(format!("{field_name} is required")));
    }
    Ok(normalized)
}

fn map_unique_violation(message: &'static str) -> impl Fn(sqlx::Error) -> AppError {
    move |error| {
        if matches!(
            error,
            sqlx::Error::Database(ref db_error) if db_error.code().as_deref() == Some("23505")
        ) {
            AppError::Conflict(message.to_string())
        } else {
            AppError::internal(format!("Database operation failed: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_external_storage_provider;

    #[test]
    fn external_storage_providers_use_application_proxy_urls() {
        for provider in ["r2", "s3", "aliyun_oss", "oss", "hi168_s3"] {
            assert!(is_external_storage_provider(provider));
        }
        assert!(!is_external_storage_provider("local"));
    }
}
