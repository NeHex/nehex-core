use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, Method},
    middleware::Next,
    response::Response,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

use super::admin_auth;

pub const ADMIN_ROLES: &[&str] = &[
    "super_admin",
    "editor",
    "moderator",
    "media_manager",
    "operator",
    "viewer",
];

pub async fn permission_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> AppResult<Response> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    if is_public_admin_path(&path) {
        return Ok(next.run(request).await);
    }
    let principal = admin_auth::require_admin_principal(&state, &method, request.headers()).await?;
    if !role_allows(&principal.role, &method, &path) {
        return Err(AppError::Forbidden(format!(
            "Role `{}` is not allowed to access this admin resource",
            principal.role
        )));
    }
    Ok(next.run(request).await)
}

fn is_public_admin_path(path: &str) -> bool {
    matches!(path, "/install/status" | "/install" | "/auth/login")
}

fn role_allows(role: &str, method: &Method, path: &str) -> bool {
    if role == "super_admin" {
        return true;
    }
    if !ADMIN_ROLES.contains(&role) {
        return false;
    }
    if method == Method::GET || method == Method::HEAD {
        return role_allows_read(role, path);
    }
    if path.starts_with("/admin-accounts")
        || path.starts_with("/privacy/")
        || path == "/settings/account"
    {
        return false;
    }
    if path == "/auth/logout" {
        return method == Method::POST;
    }
    if path.starts_with("/developer/") {
        return false;
    }
    if path.starts_with("/content/") && path.ends_with("/purge") {
        return false;
    }
    if method == Method::DELETE && path.starts_with("/jobs/") {
        return matches!(role, "editor" | "moderator" | "media_manager");
    }
    match role {
        "editor" => matches_resource(
            path,
            &[
                "articles", "dailies", "albums", "pages", "projects", "ai", "content",
            ],
        ),
        "moderator" => matches_resource(
            path,
            &[
                "comments",
                "friends",
                "friend-applies",
                "friend-exchange-info",
            ],
        ),
        "media_manager" => matches_resource(path, &["media", "storage"]),
        "operator" => false,
        "viewer" => false,
        _ => false,
    }
}

fn role_allows_read(role: &str, path: &str) -> bool {
    // Fail closed for new endpoints. Read-only does not imply non-sensitive:
    // backup archives contain credentials and mail logs contain personal data.
    let segments = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .collect::<Vec<_>>();
    match segments.as_slice() {
        ["backups"] | ["backups", "restore-jobs"] | ["mail-logs"] | ["audit-logs"] => {
            role == "operator"
        }
        ["articles" | "dailies" | "albums" | "pages" | "projects", id]
        | [
            "content",
            "article" | "daily" | "album" | "page" | "project",
            id,
            "versions",
        ]
        | ["media", "folders", id, "images"] => id.parse::<i64>().is_ok_and(|id| id > 0),
        ["jobs", id] => uuid::Uuid::parse_str(id).is_ok(),
        ["auth", "me" | "public-marker"]
        | ["dashboard" | "settings" | "jobs"]
        | ["settings", "site-owner"]
        | ["settings", "kuma-api", _, _]
        | ["articles" | "dailies" | "albums" | "pages" | "projects"]
        | ["comments" | "friends" | "friend-applies" | "friend-exchange-info"]
        | ["content", "trash"]
        | ["media", "library"]
        | ["kuma", "movies"] => true,
        _ => false,
    }
}

fn matches_resource(path: &str, resources: &[&str]) -> bool {
    let resource = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    resources.contains(&resource)
}

#[derive(sqlx::FromRow, Serialize)]
struct AdminAccountItem {
    id: i64,
    version: String,
    account: String,
    role: String,
    enabled: bool,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

#[derive(Serialize)]
pub struct AdminAccountListResponse {
    data: Vec<AdminAccountItem>,
}

#[derive(Serialize)]
pub struct AdminAccountDetailResponse {
    data: AdminAccountItem,
}

#[derive(Serialize)]
pub struct AdminActionResponse {
    success: bool,
    message: String,
}

#[derive(Deserialize)]
pub struct AdminAccountCreatePayload {
    account: String,
    password: String,
    role: String,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
pub struct AdminAccountUpdatePayload {
    expected_version: Option<String>,
    account: Option<String>,
    password: Option<String>,
    role: Option<String>,
    enabled: Option<bool>,
}

pub async fn list(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminAccountListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let data = sqlx::query_as::<_, AdminAccountItem>(
        r#"
        SELECT id::bigint AS id, xmin::text AS version, account, role, enabled,
               created_at, updated_at
        FROM admin_account
        ORDER BY role ASC, account ASC, id ASC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list admin accounts: {error}")))?;
    Ok(Json(AdminAccountListResponse { data }))
}

pub async fn create(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<AdminAccountCreatePayload>,
) -> AppResult<Json<AdminAccountDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let account = normalize_account(&payload.account)?;
    let password = normalize_password(&payload.password)?;
    let role = normalize_role(&payload.role)?;
    let data = sqlx::query_as::<_, AdminAccountItem>(
        r#"
        INSERT INTO admin_account (account, password_hash, role, enabled)
        VALUES ($1, $2, $3, $4)
        RETURNING id::bigint AS id, xmin::text AS version, account, role, enabled,
                  created_at, updated_at
        "#,
    )
    .bind(account)
    .bind(admin_auth::hash_admin_password_for_setting(&password))
    .bind(role)
    .bind(payload.enabled.unwrap_or(true))
    .fetch_one(&state.db_pool)
    .await
    .map_err(map_account_conflict)?;
    Ok(Json(AdminAccountDetailResponse { data }))
}

pub async fn update(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(account_id): Path<i64>,
    Json(payload): Json<AdminAccountUpdatePayload>,
) -> AppResult<Json<AdminAccountDetailResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin admin account update: {error}"))
    })?;
    let current = sqlx::query_as::<_, AdminAccountItem>(
        r#"
        SELECT id::bigint AS id, xmin::text AS version, account, role, enabled,
               created_at, updated_at
        FROM admin_account WHERE id = $1 FOR UPDATE
        "#,
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to load admin account: {error}")))?
    .ok_or_else(|| AppError::not_found("Admin account not found"))?;

    let next_account = payload
        .account
        .as_deref()
        .map(normalize_account)
        .transpose()?
        .unwrap_or_else(|| current.account.clone());
    let next_role = payload
        .role
        .as_deref()
        .map(normalize_role)
        .transpose()?
        .unwrap_or_else(|| current.role.clone());
    let next_enabled = payload.enabled.unwrap_or(current.enabled);
    if current.account == principal.account && (!next_enabled || next_role != "super_admin") {
        return Err(AppError::Conflict(
            "You cannot disable yourself or remove your own super_admin role".to_string(),
        ));
    }
    if current.role == "super_admin" && (next_role != "super_admin" || !next_enabled) {
        ensure_another_super_admin(&mut tx, account_id).await?;
    }
    let password_hash = payload
        .password
        .as_deref()
        .map(normalize_password)
        .transpose()?
        .map(|password| admin_auth::hash_admin_password_for_setting(&password));

    let data = sqlx::query_as::<_, AdminAccountItem>(
        r#"
        UPDATE admin_account
        SET account = $2,
            password_hash = COALESCE($3, password_hash),
            role = $4,
            enabled = $5,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1 AND ($6::text IS NULL OR xmin::text = $6)
        RETURNING id::bigint AS id, xmin::text AS version, account, role, enabled,
                  created_at, updated_at
        "#,
    )
    .bind(account_id)
    .bind(&next_account)
    .bind(password_hash)
    .bind(next_role)
    .bind(next_enabled)
    .bind(expected_version.as_deref())
    .fetch_optional(&mut *tx)
    .await
    .map_err(map_account_conflict)?
    .ok_or_else(|| {
        if expected_version.is_some() {
            AppError::Conflict("Admin account was modified by another request".to_string())
        } else {
            AppError::not_found("Admin account not found")
        }
    })?;
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit admin account update: {error}"))
    })?;

    state
        .security_store
        .bump_account_version(&current.account)
        .await?;
    if next_account != current.account {
        state
            .security_store
            .bump_account_version(&next_account)
            .await?;
    }
    Ok(Json(AdminAccountDetailResponse { data }))
}

pub async fn delete_account(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(account_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let mut tx = state.db_pool.begin().await.map_err(|error| {
        AppError::internal(format!("Failed to begin admin account delete: {error}"))
    })?;
    let current = sqlx::query_as::<_, AdminAccountItem>(
        r#"
        SELECT id::bigint AS id, xmin::text AS version, account, role, enabled,
               created_at, updated_at
        FROM admin_account WHERE id = $1 FOR UPDATE
        "#,
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to load admin account: {error}")))?
    .ok_or_else(|| AppError::not_found("Admin account not found"))?;
    if current.account == principal.account {
        return Err(AppError::Conflict(
            "You cannot delete your own account".to_string(),
        ));
    }
    if current.role == "super_admin" && current.enabled {
        ensure_another_super_admin(&mut tx, account_id).await?;
    }
    sqlx::query("DELETE FROM admin_account WHERE id = $1")
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to delete admin account: {error}")))?;
    tx.commit().await.map_err(|error| {
        AppError::internal(format!("Failed to commit admin account delete: {error}"))
    })?;
    state
        .security_store
        .bump_account_version(&current.account)
        .await?;
    Ok(Json(AdminActionResponse {
        success: true,
        message: "Admin account deleted".to_string(),
    }))
}

async fn ensure_another_super_admin(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    excluded_id: i64,
) -> AppResult<()> {
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM admin_account WHERE role = 'super_admin' AND enabled = TRUE AND id <> $1",
    )
    .bind(excluded_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| AppError::internal(format!("Failed to count super admins: {error}")))?;
    if count == 0 {
        return Err(AppError::Conflict(
            "At least one enabled super_admin account is required".to_string(),
        ));
    }
    Ok(())
}

pub fn normalize_role(value: &str) -> AppResult<String> {
    let role = value.trim().to_ascii_lowercase();
    if ADMIN_ROLES.contains(&role.as_str()) {
        Ok(role)
    } else {
        Err(AppError::Unprocessable("Invalid admin role".to_string()))
    }
}

fn normalize_account(value: &str) -> AppResult<String> {
    let account = value.trim().to_string();
    if account.is_empty() || account.chars().count() > 255 {
        return Err(AppError::Unprocessable(
            "Admin account must contain 1-255 characters".to_string(),
        ));
    }
    Ok(account)
}

fn normalize_password(value: &str) -> AppResult<String> {
    let password = value.trim().to_string();
    if password.chars().count() < 12 || password.chars().count() > 1024 {
        return Err(AppError::Unprocessable(
            "Admin password must contain 12-1024 characters".to_string(),
        ));
    }
    Ok(password)
}

fn map_account_conflict(error: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(database_error) = &error
        && database_error.code().as_deref() == Some("23505")
    {
        return AppError::Conflict("Admin account already exists".to_string());
    }
    AppError::internal(format!("Admin account database operation failed: {error}"))
}

#[cfg(test)]
mod tests {
    use axum::http::Method;

    use super::{normalize_role, role_allows};

    #[test]
    fn roles_are_strictly_allowlisted() {
        for role in [
            "super_admin",
            "editor",
            "moderator",
            "media_manager",
            "operator",
            "viewer",
        ] {
            assert_eq!(normalize_role(role).unwrap(), role);
        }
        assert!(normalize_role("root").is_err());
    }

    #[test]
    fn rbac_restricts_write_resources_by_role() {
        assert!(role_allows("editor", &Method::POST, "/articles"));
        assert!(!role_allows("editor", &Method::DELETE, "/backups/demo"));
        assert!(role_allows("moderator", &Method::PUT, "/comments/1"));
        assert!(role_allows(
            "media_manager",
            &Method::POST,
            "/storage/upload"
        ));
        assert!(!role_allows("operator", &Method::POST, "/backups"));
        assert!(role_allows("operator", &Method::GET, "/backups"));
        assert!(!role_allows("viewer", &Method::PUT, "/settings"));
        assert!(!role_allows("operator", &Method::GET, "/admin-accounts"));
        assert!(role_allows("viewer", &Method::POST, "/auth/logout"));
    }

    #[test]
    fn sensitive_reads_are_explicit_and_head_has_the_same_permissions() {
        for method in [Method::GET, Method::HEAD] {
            for role in super::ADMIN_ROLES {
                for path in [
                    "/backups/demo.tar.gz/download",
                    "/admin-accounts",
                    "/privacy/export",
                    "/developer/logs",
                    "/settings/account",
                ] {
                    assert_eq!(
                        role_allows(role, &method, path),
                        *role == "super_admin",
                        "{role} {method} {path}"
                    );
                }
                for path in [
                    "/backups",
                    "/backups/restore-jobs",
                    "/mail-logs",
                    "/audit-logs",
                ] {
                    assert_eq!(
                        role_allows(role, &method, path),
                        matches!(*role, "super_admin" | "operator"),
                        "{role} {method} {path}"
                    );
                }
                for path in [
                    "/articles",
                    "/articles/1",
                    "/auth/me",
                    "/settings",
                    "/content/article/1/versions",
                    "/media/library",
                    "/jobs",
                ] {
                    assert!(role_allows(role, &method, path), "{role} {method} {path}");
                }
                if *role != "super_admin" {
                    for path in [
                        "/new-sensitive-endpoint",
                        "/settings/new-secret-export",
                        "/articles/1/export",
                        "/articles/export",
                        "/jobs/export",
                        "/backups/other",
                    ] {
                        assert!(!role_allows(role, &method, path));
                    }
                }
            }
            assert!(!role_allows("unknown", &method, "/articles"));
        }
    }
}
