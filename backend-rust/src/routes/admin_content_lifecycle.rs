use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

use super::{admin_auth, sync_api};

#[derive(Clone, Copy)]
struct ContentResource {
    api_name: &'static str,
    table_name: &'static str,
    cache_key: &'static str,
}

const CONTENT_RESOURCES: &[ContentResource] = &[
    ContentResource {
        api_name: "article",
        table_name: "article",
        cache_key: "articles:list",
    },
    ContentResource {
        api_name: "daily",
        table_name: "daily",
        cache_key: "dailies:list",
    },
    ContentResource {
        api_name: "album",
        table_name: "album",
        cache_key: "albums:list",
    },
    ContentResource {
        api_name: "page",
        table_name: "singlepage",
        cache_key: "pages:list",
    },
    ContentResource {
        api_name: "project",
        table_name: "project",
        cache_key: "projects:list",
    },
];

#[derive(Deserialize)]
pub struct TrashQuery {
    resource: Option<String>,
}

#[derive(sqlx::FromRow, Serialize)]
pub struct TrashItem {
    resource_type: String,
    id: i64,
    title: String,
    deleted_at: NaiveDateTime,
    deleted_by: Option<String>,
}

#[derive(Serialize)]
pub struct TrashListResponse {
    data: Vec<TrashItem>,
}

#[derive(Deserialize)]
pub struct SchedulePayload {
    scheduled_publish_at: Option<NaiveDateTime>,
    published: Option<bool>,
}

#[derive(Serialize)]
pub struct ContentActionResponse {
    success: bool,
    message: String,
}

#[derive(sqlx::FromRow, Serialize)]
pub struct ContentVersionItem {
    id: i64,
    resource_type: String,
    resource_id: i64,
    action: String,
    snapshot: Value,
    actor: Option<String>,
    created_at: NaiveDateTime,
}

#[derive(Serialize)]
pub struct ContentVersionListResponse {
    data: Vec<ContentVersionItem>,
}

pub async fn list_trash(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<TrashQuery>,
) -> AppResult<Json<TrashListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let resources = if let Some(resource) = query.resource.as_deref() {
        vec![parse_resource(resource)?]
    } else {
        CONTENT_RESOURCES.to_vec()
    };

    let mut data = Vec::new();
    for resource in resources {
        let sql = format!(
            "SELECT $1::text AS resource_type, id::bigint AS id, title, deleted_at, deleted_by FROM {} WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC, id DESC LIMIT 500",
            resource.table_name
        );
        let mut rows = sqlx::query_as::<_, TrashItem>(&sql)
            .bind(resource.api_name)
            .fetch_all(&state.db_pool)
            .await
            .map_err(|error| AppError::internal(format!("Failed to list trash: {error}")))?;
        data.append(&mut rows);
    }
    data.sort_by_key(|item| std::cmp::Reverse(item.deleted_at));
    Ok(Json(TrashListResponse { data }))
}

pub async fn update_schedule(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((resource_name, resource_id)): Path<(String, i64)>,
    Json(payload): Json<SchedulePayload>,
) -> AppResult<Json<ContentActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    if payload.scheduled_publish_at.is_none() && payload.published.is_none() {
        return Err(AppError::Unprocessable(
            "scheduled_publish_at or published is required".to_string(),
        ));
    }
    let resource = parse_resource(&resource_name)?;
    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin content schedule update: {error}"))
    })?;
    set_actor(&mut tx, &principal.account).await?;
    let sql = format!(
        "UPDATE {} SET scheduled_publish_at = CASE WHEN $3 = 1 AND $2::timestamp IS NULL THEN NULL ELSE COALESCE($2, scheduled_publish_at) END, status = COALESCE($3, status) WHERE id = $1 AND deleted_at IS NULL",
        resource.table_name
    );
    let status = payload.published.map(i64::from);
    let result = sqlx::query(&sql)
        .bind(resource_id)
        .bind(payload.scheduled_publish_at)
        .bind(status)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to update schedule: {error}")))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Content not found"));
    }
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit content schedule update: {error}"))
    })?;
    invalidate_content(&state, resource, "update", resource_id).await;
    Ok(Json(ContentActionResponse {
        success: true,
        message: "Content schedule updated".to_string(),
    }))
}

pub async fn restore_from_trash(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((resource_name, resource_id)): Path<(String, i64)>,
) -> AppResult<Json<ContentActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let resource = parse_resource(&resource_name)?;
    update_deleted_state(&state, resource, resource_id, &principal.account, false).await?;
    invalidate_content(&state, resource, "restore", resource_id).await;
    Ok(Json(ContentActionResponse {
        success: true,
        message: "Content restored".to_string(),
    }))
}

pub async fn purge_content(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((resource_name, resource_id)): Path<(String, i64)>,
) -> AppResult<Json<ContentActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    if principal.role != "super_admin" {
        return Err(AppError::Forbidden(
            "Only super_admin can permanently delete content".to_string(),
        ));
    }
    let resource = parse_resource(&resource_name)?;
    let sql = format!(
        "DELETE FROM {} WHERE id = $1 AND deleted_at IS NOT NULL",
        resource.table_name
    );
    let result = sqlx::query(&sql)
        .bind(resource_id)
        .execute(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to purge content: {error}")))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Deleted content not found"));
    }
    invalidate_content(&state, resource, "purge", resource_id).await;
    Ok(Json(ContentActionResponse {
        success: true,
        message: "Content permanently deleted".to_string(),
    }))
}

pub async fn list_versions(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((resource_name, resource_id)): Path<(String, i64)>,
) -> AppResult<Json<ContentVersionListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let resource = parse_resource(&resource_name)?;
    let data = sqlx::query_as::<_, ContentVersionItem>(
        r#"
        SELECT id, resource_type, resource_id, action, snapshot, actor, created_at
        FROM content_version
        WHERE resource_type = $1 AND resource_id = $2
        ORDER BY id DESC
        LIMIT 200
        "#,
    )
    .bind(resource.api_name)
    .bind(resource_id)
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list content versions: {error}")))?;
    Ok(Json(ContentVersionListResponse { data }))
}

pub async fn restore_version(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((resource_name, resource_id, version_id)): Path<(String, i64, i64)>,
) -> AppResult<Json<ContentActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let resource = parse_resource(&resource_name)?;
    let snapshot = sqlx::query_scalar::<_, Value>(
        "SELECT snapshot FROM content_version WHERE id = $1 AND resource_type = $2 AND resource_id = $3",
    )
    .bind(version_id)
    .bind(resource.api_name)
    .bind(resource_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to load content version: {error}")))?
    .ok_or_else(|| AppError::not_found("Content version not found"))?;

    let mut tx =
        state.db_pool.begin().await.map_err(|error| {
            AppError::internal(format!("Failed to begin version restore: {error}"))
        })?;
    set_actor(&mut tx, &principal.account).await?;
    let sql = version_restore_sql(resource);
    let result = sqlx::query(sql)
        .bind(snapshot.to_string())
        .bind(resource_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            AppError::internal(format!("Failed to restore content version: {error}"))
        })?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Content not found"));
    }
    sqlx::query(
        "INSERT INTO content_version (resource_type, resource_id, action, snapshot, actor) VALUES ($1, $2, 'restore', $3, $4)",
    )
    .bind(resource.api_name)
    .bind(resource_id)
    .bind(snapshot)
    .bind(&principal.account)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to record version restore: {error}")))?;
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit version restore: {error}"))
    })?;
    invalidate_content(&state, resource, "restore", resource_id).await;
    Ok(Json(ContentActionResponse {
        success: true,
        message: "Content version restored".to_string(),
    }))
}

pub async fn soft_delete_content(
    state: &AppState,
    resource_name: &str,
    resource_id: i64,
    actor: &str,
) -> AppResult<()> {
    let resource = parse_resource(resource_name)?;
    update_deleted_state(state, resource, resource_id, actor, true).await?;
    invalidate_content(state, resource, "delete", resource_id).await;
    Ok(())
}

async fn update_deleted_state(
    state: &AppState,
    resource: ContentResource,
    resource_id: i64,
    actor: &str,
    deleted: bool,
) -> AppResult<()> {
    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin content lifecycle update: {error}"))
    })?;
    set_actor(&mut tx, actor).await?;
    let sql = if deleted {
        format!(
            "UPDATE {} SET deleted_at = CURRENT_TIMESTAMP, deleted_by = $2 WHERE id = $1 AND deleted_at IS NULL",
            resource.table_name
        )
    } else {
        format!(
            "UPDATE {} SET deleted_at = NULL, deleted_by = NULL WHERE id = $1 AND deleted_at IS NOT NULL",
            resource.table_name
        )
    };
    let mut query = sqlx::query(&sql).bind(resource_id);
    if deleted {
        query = query.bind(actor);
    }
    let result = query.execute(&mut *tx).await.map_err(|error| {
        AppError::internal(format!("Failed to update content lifecycle: {error}"))
    })?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Content not found"));
    }
    tx.commit().await.map_err(|error| {
        AppError::internal(format!(
            "Failed to commit content lifecycle update: {error}"
        ))
    })?;
    Ok(())
}

async fn set_actor(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, actor: &str) -> AppResult<()> {
    sqlx::query("SELECT set_config('nehex.actor', $1, TRUE)")
        .bind(actor)
        .execute(&mut **tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to set content actor: {error}")))?;
    Ok(())
}

async fn invalidate_content(
    state: &AppState,
    resource: ContentResource,
    action: &str,
    resource_id: i64,
) {
    state.runtime_cache.delete(resource.cache_key).await;
    sync_api::record_content_change_best_effort(
        state,
        resource.api_name,
        action,
        vec![resource_id],
    )
    .await;
}

fn parse_resource(value: &str) -> AppResult<ContentResource> {
    CONTENT_RESOURCES
        .iter()
        .copied()
        .find(|resource| resource.api_name == value.trim().to_ascii_lowercase())
        .ok_or_else(|| AppError::Unprocessable("Invalid content resource".to_string()))
}

fn version_restore_sql(resource: ContentResource) -> &'static str {
    match resource.api_name {
        "article" => {
            r#"
            UPDATE article t SET
                title = r.title, "articleTopImage" = r."articleTopImage", ai_summary = r.ai_summary,
                class = r.class, read = r.read, like_count = r.like_count, create_time = r.create_time,
                "lastEditTime" = r."lastEditTime", tag = r.tag, top = r.top, status = r.status,
                content = r.content, scheduled_publish_at = r.scheduled_publish_at,
                deleted_at = r.deleted_at, deleted_by = r.deleted_by
            FROM json_populate_record(NULL::article, $1::json) r WHERE t.id = $2
        "#
        }
        "daily" => {
            r#"
            UPDATE daily t SET
                title = r.title, content = r.content, create_time = r.create_time, weather = r.weather,
                daily_type = r.daily_type, kuma_movie_id = r.kuma_movie_id, status = r.status,
                scheduled_publish_at = r.scheduled_publish_at, deleted_at = r.deleted_at,
                deleted_by = r.deleted_by
            FROM json_populate_record(NULL::daily, $1::json) r WHERE t.id = $2
        "#
        }
        "album" => {
            r#"
            UPDATE album t SET
                title = r.title, cover = r.cover, class = r.class, like_count = r.like_count,
                img_urls = r.img_urls, create_time = r.create_time, update_time = r.update_time,
                status = r.status, scheduled_publish_at = r.scheduled_publish_at,
                deleted_at = r.deleted_at, deleted_by = r.deleted_by
            FROM json_populate_record(NULL::album, $1::json) r WHERE t.id = $2
        "#
        }
        "page" => {
            r#"
            UPDATE singlepage t SET
                page_key = r.page_key, title = r.title, cover_image = r.cover_image,
                content = r.content, sort = r.sort, status = r.status, create_time = r.create_time,
                update_time = r.update_time, scheduled_publish_at = r.scheduled_publish_at,
                deleted_at = r.deleted_at, deleted_by = r.deleted_by
            FROM json_populate_record(NULL::singlepage, $1::json) r WHERE t.id = $2
        "#
        }
        "project" => {
            r#"
            UPDATE project t SET
                title = r.title, cover = r.cover, category = r.category, description = r.description,
                content = r.content, tech_stack = r.tech_stack, project_url = r.project_url,
                github_url = r.github_url, sort = r.sort, status = r.status,
                create_time = r.create_time, update_time = r.update_time,
                scheduled_publish_at = r.scheduled_publish_at, deleted_at = r.deleted_at,
                deleted_by = r.deleted_by
            FROM json_populate_record(NULL::project, $1::json) r WHERE t.id = $2
        "#
        }
        _ => unreachable!("content resource is allowlisted"),
    }
}
