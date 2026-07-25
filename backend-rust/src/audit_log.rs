use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, Query, Request, State},
    http::{HeaderMap, Method},
    middleware::Next,
    response::Response,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use crate::{
    client_ip,
    error::{AppError, AppResult},
    request_context,
    routes::admin_auth,
    state::AppState,
};

#[derive(sqlx::FromRow, Serialize)]
pub struct AuditLogItem {
    id: i64,
    actor: String,
    source_ip: Option<String>,
    method: String,
    resource: String,
    action: String,
    success: bool,
    status_code: i32,
    request_id: Option<String>,
    created_at: NaiveDateTime,
}

#[derive(Deserialize)]
pub struct AuditLogQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

#[derive(Serialize)]
pub struct AuditLogListResponse {
    items: Vec<AuditLogItem>,
    total: i64,
    page: i64,
    page_size: i64,
}

pub async fn middleware(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let method = request.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(request).await;
    }

    let path = format!("/admin-api{}", request.uri().path());
    let headers = request.headers().clone();
    let remote_addr = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|value| value.0);
    let actor = admin_auth::require_admin_principal(&state, &method, &headers)
        .await
        .ok()
        .map(|principal| principal.account)
        .unwrap_or_else(|| "anonymous".to_string());
    let source_ip = remote_addr.map(|remote| {
        client_ip::resolve(&headers, remote, state.settings.trust_proxy_headers).to_string()
    });
    let request_id = request_context::request_id();

    let response = next.run(request).await;
    let actor = response
        .extensions()
        .get::<request_context::AuditActor>()
        .map(|actor| actor.0.clone())
        .unwrap_or(actor);
    let status = response.status();
    let result = sqlx::query(
        r#"
        INSERT INTO audit_log
            (actor, source_ip, method, resource, action, success, status_code, request_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(actor)
    .bind(source_ip)
    .bind(method.as_str())
    .bind(&path)
    .bind(action_name(&method, &path))
    .bind(status.is_success())
    .bind(i32::from(status.as_u16()))
    .bind(request_id)
    .execute(&state.db_pool)
    .await;
    if let Err(error) = result {
        tracing::error!("failed to write audit log: {error}");
    }
    response
}

pub async fn list(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<AuditLogQuery>,
) -> AppResult<Json<AuditLogListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(50).clamp(1, 200);
    let total = sqlx::query_scalar::<_, i64>("SELECT COUNT(*)::bigint FROM audit_log")
        .fetch_one(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to count audit logs: {error}")))?;
    let items = sqlx::query_as::<_, AuditLogItem>(
        r#"
        SELECT id::bigint AS id, actor, source_ip, method, resource, action, success,
               status_code, request_id, created_at
        FROM audit_log ORDER BY created_at DESC, id DESC LIMIT $1 OFFSET $2
        "#,
    )
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list audit logs: {error}")))?;
    Ok(Json(AuditLogListResponse {
        items,
        total,
        page,
        page_size,
    }))
}

fn action_name(method: &Method, path: &str) -> String {
    let resource = path
        .trim_start_matches("/admin-api/")
        .split('/')
        .next()
        .unwrap_or("admin");
    format!("{}:{resource}", method.as_str().to_lowercase())
}
