use axum::Json;
use serde_json::{Value, json};

pub async fn openapi() -> Json<Value> {
    Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "NeHex Core API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Stable public API and authenticated administration API contract. Error responses use code, message, details, and request_id. Send Accept-Language: zh-CN or en; responses include Content-Language."
        },
        "servers": [{ "url": "/" }],
        "x-api-version-policy": {
            "current": "v1",
            "versioned_prefix": "/api/v1",
            "legacy_root_paths_supported": true,
            "compatibility": "Additive changes remain within v1; breaking changes require a new versioned prefix."
        },
        "tags": [
            { "name": "public" },
            { "name": "admin-auth" },
            { "name": "admin-content" },
            { "name": "operations" }
        ],
        "paths": {
            "/health/live": { "get": operation("operations", "Liveness probe", false) },
            "/health/ready": { "get": operation("operations", "Readiness probe", false) },
            "/version": { "get": operation("operations", "Application version", false) },
            "/article": { "get": operation("public", "List published articles", false) },
            "/api/v1/article": { "get": operation("public", "List published articles through the versioned API", false) },
            "/article/{article_id}": { "get": operation("public", "Get a published article", false) },
            "/daily": { "get": operation("public", "List published dailies", false) },
            "/project": { "get": operation("public", "List published projects", false) },
            "/album": { "get": operation("public", "List published albums", false) },
            "/page": { "get": operation("public", "List published pages", false) },
            "/comment": {
                "get": operation("public", "List comments", false),
                "post": operation("public", "Submit a comment", false)
            },
            "/admin-api/auth/login": { "post": operation("admin-auth", "Create an administrator session", false) },
            "/admin-api/auth/me": { "get": operation("admin-auth", "Inspect the current administrator session", true) },
            "/admin-api/auth/logout": { "post": operation("admin-auth", "Revoke the current administrator session", true) },
            "/admin-api/articles": {
                "get": operation("admin-content", "List managed articles", true),
                "post": operation("admin-content", "Create an article", true)
            },
            "/admin-api/content/trash": { "get": operation("admin-content", "List soft-deleted content", true) },
            "/admin-api/content/{resource}/{resource_id}/schedule": { "put": operation("admin-content", "Update publication schedule", true) },
            "/admin-api/content/{resource}/{resource_id}/versions": { "get": operation("admin-content", "List content versions", true) },
            "/admin-api/media/direct-upload": { "post": operation("admin-content", "Create a constrained object-storage upload URL", true) },
            "/admin-api/media/direct-upload/complete": { "post": operation("admin-content", "Validate and finalize a direct upload", true) },
            "/admin-api/media/direct-upload/complete/jobs": { "post": operation("operations", "Queue direct-upload validation and image processing", true) },
            "/admin-api/ai/article-summary/jobs": { "post": operation("operations", "Queue article summary generation", true) },
            "/admin-api/backups/jobs": { "post": operation("operations", "Queue a database and storage backup", true) },
            "/admin-api/jobs": { "get": operation("operations", "List observable background jobs", true) },
            "/admin-api/jobs/{job_id}": {
                "get": operation("operations", "Get background job status and result", true),
                "delete": operation("operations", "Cancel an active background job", true)
            },
            "/admin-api/admin-accounts": {
                "get": operation("admin-auth", "List administrator accounts", true),
                "post": operation("admin-auth", "Create an administrator account", true)
            },
            "/admin-api/privacy/export": { "get": operation("operations", "Export data associated with an email address", true) },
            "/admin-api/privacy/anonymize": { "post": operation("operations", "Anonymize data associated with an email address", true) },
            "/admin-api/privacy/retention": { "post": operation("operations", "Apply personal-data retention policy", true) }
        },
        "components": {
            "securitySchemes": {
                "adminCookie": { "type": "apiKey", "in": "cookie", "name": "nehex_admin_token" }
            },
            "schemas": {
                "Error": {
                    "type": "object",
                    "required": ["code", "message", "request_id"],
                    "properties": {
                        "code": { "type": "string" },
                        "message": { "type": "string" },
                        "details": {},
                        "request_id": { "type": "string" }
                    }
                },
                "Pagination": {
                    "type": "object",
                    "required": ["page", "size", "page_size", "total", "total_pages"],
                    "properties": {
                        "page": { "type": "integer", "minimum": 1 },
                        "size": { "type": "integer", "minimum": 1, "deprecated": true, "description": "Compatibility alias for page_size" },
                        "page_size": { "type": "integer", "minimum": 1 },
                        "total": { "type": "integer", "minimum": 0 },
                        "total_pages": { "type": "integer", "minimum": 0 }
                    }
                }
            }
        }
    }))
}

fn operation(tag: &str, summary: &str, authenticated: bool) -> Value {
    let mut operation = json!({
        "tags": [tag],
        "summary": summary,
        "responses": {
            "200": { "description": "Successful response" },
            "400": {
                "description": "Request error",
                "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } }
            }
        }
    });
    if authenticated {
        operation["security"] = json!([{ "adminCookie": [] }]);
    }
    operation
}
