use axum::Json;
use serde_json::{Map, Value, json};

/// The route table is intentionally kept next to the router documentation rather than
/// exposing a partial hand-written contract. `add_public_pair` also makes it explicit
/// that legacy public paths and their `/api/v1` counterparts are both supported.
pub async fn openapi() -> Json<Value> {
    let mut paths = Map::new();
    add_path(
        &mut paths,
        "/health",
        vec![("get", operation("operations", "Health check", false))],
    );
    add_path(
        &mut paths,
        "/health/live",
        vec![("get", operation("operations", "Liveness probe", false))],
    );
    add_path(
        &mut paths,
        "/health/ready",
        vec![("get", operation("operations", "Readiness probe", false))],
    );
    add_path(
        &mut paths,
        "/version",
        vec![("get", operation("operations", "Application version", false))],
    );
    add_path(
        &mut paths,
        "/openapi.json",
        vec![("get", operation("operations", "OpenAPI contract", false))],
    );
    add_path(
        &mut paths,
        "/metrics",
        vec![(
            "get",
            operation_with_scheme("operations", "Prometheus metrics", "metricsBearer"),
        )],
    );

    add_public_pair(
        &mut paths,
        "article",
        vec![("get", operation("public", "List published articles", false))],
    );
    add_public_pair(
        &mut paths,
        "article/{article_id}",
        vec![("get", operation("public", "Get a published article", false))],
    );
    add_public_pair(
        &mut paths,
        "article/{article_id}/read",
        vec![("post", operation("public", "Record an article read", false))],
    );
    add_public_pair(
        &mut paths,
        "article/{article_id}/like",
        vec![("post", operation("public", "Like an article", false))],
    );
    add_public_pair(
        &mut paths,
        "daily",
        vec![("get", operation("public", "List published dailies", false))],
    );
    add_public_pair(
        &mut paths,
        "daily/{daily_id}",
        vec![("get", operation("public", "Get a published daily", false))],
    );
    add_public_pair(
        &mut paths,
        "project",
        vec![("get", operation("public", "List published projects", false))],
    );
    add_public_pair(
        &mut paths,
        "project/{project_id}",
        vec![("get", operation("public", "Get a published project", false))],
    );
    add_public_pair(
        &mut paths,
        "album",
        vec![("get", operation("public", "List published albums", false))],
    );
    add_public_pair(
        &mut paths,
        "album/{album_id}",
        vec![("get", operation("public", "Get a published album", false))],
    );
    add_public_pair(
        &mut paths,
        "album/{album_id}/like",
        vec![("post", operation("public", "Like an album", false))],
    );
    add_public_pair(
        &mut paths,
        "comment",
        vec![
            ("get", operation("public", "List comments", false)),
            ("post", operation("public", "Submit a comment", false)),
        ],
    );
    add_public_pair(
        &mut paths,
        "comment/{comment_id}/like",
        vec![("post", operation("public", "Like a comment", false))],
    );
    add_public_pair(
        &mut paths,
        "page",
        vec![("get", operation("public", "List published pages", false))],
    );
    add_public_pair(
        &mut paths,
        "page/{page_key}",
        vec![("get", operation("public", "Get a published page", false))],
    );
    add_public_pair(
        &mut paths,
        "friend",
        vec![("get", operation("public", "List public friends", false))],
    );
    add_public_pair(
        &mut paths,
        "friend/apply",
        vec![(
            "post",
            operation("public", "Submit a friend application", false),
        )],
    );
    add_public_pair(
        &mut paths,
        "friend-apply",
        vec![(
            "post",
            operation("public", "Submit a friend application (legacy path)", false),
        )],
    );
    add_public_pair(
        &mut paths,
        "friend-exchange-info",
        vec![(
            "get",
            operation("public", "Get friend exchange information", false),
        )],
    );
    add_public_pair(
        &mut paths,
        "setting",
        vec![("get", operation("public", "List public settings", false))],
    );
    add_public_pair(
        &mut paths,
        "setting/theme",
        vec![("get", operation("public", "Get theme settings", false))],
    );
    add_public_pair(
        &mut paths,
        "setting/site-owner",
        vec![(
            "get",
            operation("public", "Get the site owner profile", false),
        )],
    );
    add_public_pair(
        &mut paths,
        "site-owner",
        vec![(
            "get",
            operation("public", "Get the site owner profile", false),
        )],
    );
    add_public_pair(
        &mut paths,
        "kuma/movie",
        vec![("get", operation("public", "List Kuma movies", false))],
    );

    add_path(
        &mut paths,
        "/api/sync/version",
        vec![(
            "get",
            operation("operations", "Get the latest content sync version", false),
        )],
    );
    add_path(
        &mut paths,
        "/api/sync/changes",
        vec![(
            "get",
            operation("operations", "Get content changes after a sequence", false),
        )],
    );
    add_path(
        &mut paths,
        "/storage/{file_path}",
        vec![(
            "get",
            operation("public", "Read a public local storage file", false),
        )],
    );
    add_path(
        &mut paths,
        "/storage/object/{object_key}",
        vec![(
            "get",
            operation("public", "Redirect to a public object-storage file", false),
        )],
    );

    add_path(
        &mut paths,
        "/admin-api/install/status",
        vec![(
            "get",
            operation("admin-auth", "Inspect installation status", false),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/install",
        vec![(
            "post",
            operation("admin-auth", "Install the application", false),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/auth/login",
        vec![(
            "post",
            operation("admin-auth", "Create an administrator session", false),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/auth/me",
        vec![(
            "get",
            operation(
                "admin-auth",
                "Inspect the current administrator session",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/auth/public-marker",
        vec![(
            "get",
            operation(
                "admin-auth",
                "Refresh the administrator public marker",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/auth/logout",
        vec![(
            "post",
            operation(
                "admin-auth",
                "Revoke the current administrator session",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/dashboard",
        vec![(
            "get",
            operation("operations", "Get the administration dashboard", true),
        )],
    );

    for (resource, label) in [
        ("articles", "article"),
        ("dailies", "daily"),
        ("albums", "album"),
        ("pages", "page"),
        ("projects", "project"),
    ] {
        add_path(
            &mut paths,
            &format!("/admin-api/{resource}"),
            vec![
                (
                    "get",
                    operation("admin-content", &format!("List managed {label}s"), true),
                ),
                (
                    "post",
                    operation("admin-content", &format!("Create a {label}"), true),
                ),
            ],
        );
        add_path(
            &mut paths,
            &format!("/admin-api/{resource}/{{{label}_id}}"),
            vec![
                (
                    "get",
                    operation("admin-content", &format!("Get a managed {label}"), true),
                ),
                (
                    "put",
                    operation("admin-content", &format!("Update a {label}"), true),
                ),
                (
                    "delete",
                    operation("admin-content", &format!("Delete a {label}"), true),
                ),
            ],
        );
    }
    add_path(
        &mut paths,
        "/admin-api/content/trash",
        vec![(
            "get",
            operation("admin-content", "List soft-deleted content", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/content/{resource}/{resource_id}/schedule",
        vec![(
            "put",
            operation("admin-content", "Update publication schedule", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/content/{resource}/{resource_id}/restore",
        vec![(
            "post",
            operation("admin-content", "Restore soft-deleted content", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/content/{resource}/{resource_id}/purge",
        vec![(
            "delete",
            operation("admin-content", "Permanently delete content", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/content/{resource}/{resource_id}/versions",
        vec![(
            "get",
            operation("admin-content", "List content versions", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/content/{resource}/{resource_id}/versions/{version_id}/restore",
        vec![(
            "post",
            operation("admin-content", "Restore a content version", true),
        )],
    );

    add_path(
        &mut paths,
        "/admin-api/comments",
        vec![
            (
                "get",
                operation("admin-content", "List managed comments", true),
            ),
            (
                "post",
                operation("admin-content", "Create an administrator comment", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/comments/{comment_id}",
        vec![
            ("put", operation("admin-content", "Update a comment", true)),
            (
                "delete",
                operation("admin-content", "Delete a comment", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/friends",
        vec![
            (
                "get",
                operation("admin-content", "List managed friends", true),
            ),
            ("post", operation("admin-content", "Create a friend", true)),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/friends/{friend_id}",
        vec![
            ("put", operation("admin-content", "Update a friend", true)),
            (
                "delete",
                operation("admin-content", "Delete a friend", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/friend-applies",
        vec![(
            "get",
            operation("admin-content", "List friend applications", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/friend-applies/{apply_id}/status",
        vec![(
            "put",
            operation("admin-content", "Update a friend application status", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/friend-exchange-info",
        vec![
            (
                "get",
                operation("admin-content", "Get friend exchange information", true),
            ),
            (
                "put",
                operation("admin-content", "Update friend exchange information", true),
            ),
        ],
    );

    add_path(
        &mut paths,
        "/admin-api/media/library",
        vec![(
            "get",
            operation("admin-media", "List the media library", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/folders",
        vec![(
            "post",
            operation("admin-media", "Create a media folder", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/folders/{folder_id}",
        vec![
            (
                "put",
                operation("admin-media", "Rename a media folder", true),
            ),
            (
                "delete",
                operation("admin-media", "Delete a media folder", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/media/folders/{folder_id}/images",
        vec![(
            "get",
            operation("admin-media", "List images in a media folder", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/images/upload",
        vec![(
            "post",
            operation("admin-media", "Upload a media image", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/direct-upload",
        vec![(
            "post",
            operation(
                "admin-media",
                "Create a constrained object-storage upload URL",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/direct-upload/complete",
        vec![(
            "post",
            operation("admin-media", "Validate and finalize a direct upload", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/direct-upload/complete/jobs",
        vec![(
            "post",
            operation(
                "operations",
                "Queue direct-upload validation and image processing",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/images/move",
        vec![("post", operation("admin-media", "Move media images", true))],
    );
    add_path(
        &mut paths,
        "/admin-api/media/images/{image_id}",
        vec![(
            "delete",
            operation("admin-media", "Delete a media image", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/media/images/{image_id}/visibility",
        vec![(
            "put",
            operation("admin-media", "Update media image visibility", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/storage/upload",
        vec![(
            "post",
            operation("admin-media", "Upload an image to configured storage", true),
        )],
    );

    add_path(
        &mut paths,
        "/admin-api/settings",
        vec![
            (
                "get",
                operation("admin-settings", "List administrator settings", true),
            ),
            (
                "put",
                operation("admin-settings", "Update administrator settings", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/settings/site-owner",
        vec![(
            "get",
            operation("admin-settings", "Get the site owner profile", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/settings/account",
        vec![(
            "put",
            operation(
                "admin-settings",
                "Update the current administrator account",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/settings/kuma-api/test",
        vec![(
            "post",
            operation("admin-settings", "Test a Kuma API URL", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/settings/kuma-api/{provider}/{movie_id}",
        vec![(
            "get",
            operation("admin-settings", "Fetch a Kuma movie from a provider", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/kuma/movies",
        vec![
            ("get", operation("admin-settings", "List Kuma movies", true)),
            (
                "post",
                operation("admin-settings", "Create a Kuma movie", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/kuma/movies/{id}",
        vec![
            (
                "put",
                operation("admin-settings", "Update a Kuma movie", true),
            ),
            (
                "delete",
                operation("admin-settings", "Delete a Kuma movie", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/ai/article-summary",
        vec![(
            "post",
            operation("admin-content", "Generate an article summary", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/ai/article-summary/jobs",
        vec![(
            "post",
            operation("operations", "Queue article summary generation", true),
        )],
    );

    add_path(
        &mut paths,
        "/admin-api/developer/cli/confirm",
        vec![(
            "post",
            operation("operations", "Confirm a developer command", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/developer/cli/execute",
        vec![(
            "post",
            operation("operations", "Execute an allowed developer command", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/developer/logs",
        vec![(
            "get",
            operation("operations", "List developer command logs", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups",
        vec![
            ("get", operation("admin-operations", "List backups", true)),
            (
                "post",
                operation("admin-operations", "Create a backup", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/jobs",
        vec![(
            "post",
            operation("operations", "Queue a database and storage backup", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/upload-restore",
        vec![(
            "post",
            operation("admin-operations", "Upload and restore a backup", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/restore-jobs",
        vec![(
            "get",
            operation("admin-operations", "List backup restore jobs", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/{filename}",
        vec![(
            "delete",
            operation("admin-operations", "Delete a backup", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/{filename}/download",
        vec![(
            "get",
            operation("admin-operations", "Download a backup", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/backups/{filename}/restore",
        vec![(
            "post",
            operation("admin-operations", "Restore a backup", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/settings/mail/test",
        vec![(
            "post",
            operation("admin-operations", "Test SMTP settings", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/mail-logs",
        vec![("get", operation("admin-operations", "List mail logs", true))],
    );
    add_path(
        &mut paths,
        "/admin-api/audit-logs",
        vec![(
            "get",
            operation("admin-operations", "List audit logs", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/jobs",
        vec![("get", operation("operations", "List background jobs", true))],
    );
    add_path(
        &mut paths,
        "/admin-api/jobs/{job_id}",
        vec![
            ("get", operation("operations", "Get a background job", true)),
            (
                "delete",
                operation("operations", "Cancel a background job", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/privacy/export",
        vec![(
            "get",
            operation(
                "operations",
                "Export data associated with an email address",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/privacy/anonymize",
        vec![(
            "post",
            operation(
                "operations",
                "Anonymize data associated with an email address",
                true,
            ),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/privacy/retention",
        vec![(
            "post",
            operation("operations", "Apply personal-data retention policy", true),
        )],
    );
    add_path(
        &mut paths,
        "/admin-api/admin-accounts",
        vec![
            (
                "get",
                operation("admin-auth", "List administrator accounts", true),
            ),
            (
                "post",
                operation("admin-auth", "Create an administrator account", true),
            ),
        ],
    );
    add_path(
        &mut paths,
        "/admin-api/admin-accounts/{account_id}",
        vec![
            (
                "put",
                operation("admin-auth", "Update an administrator account", true),
            ),
            (
                "delete",
                operation("admin-auth", "Delete an administrator account", true),
            ),
        ],
    );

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
        "x-websocket-endpoints": {
            "/ws/online": {
                "summary": "Broadcast online presence counts",
                "authentication": "public",
                "query": ["page_path", "page_full"]
            },
            "/ws/content-updates": {
                "summary": "Receive content change events",
                "authentication": "public"
            }
        },
        "tags": [
            { "name": "public" },
            { "name": "admin-auth" },
            { "name": "admin-content" },
            { "name": "admin-media" },
            { "name": "admin-settings" },
            { "name": "admin-operations" },
            { "name": "operations" }
        ],
        "paths": paths,
        "components": {
            "securitySchemes": {
                "adminCookie": { "type": "apiKey", "in": "cookie", "name": "nehex_admin_token" },
                "metricsBearer": { "type": "http", "scheme": "bearer", "description": "The METRICS_BEARER_TOKEN configured on the server." }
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

fn add_path(paths: &mut Map<String, Value>, path: &str, operations: Vec<(&str, Value)>) {
    let mut item = Map::new();
    let parameters = path_parameters(path);
    for (method, mut operation) in operations {
        if !parameters.is_empty() {
            operation["parameters"] = Value::Array(parameters.clone());
        }
        item.insert(method.to_string(), operation);
    }
    paths.insert(path.to_string(), Value::Object(item));
}

fn path_parameters(path: &str) -> Vec<Value> {
    path.split('{')
        .skip(1)
        .filter_map(|part| part.split('}').next())
        .filter(|name| !name.is_empty())
        .map(|name| {
            json!({
                "name": name,
                "in": "path",
                "required": true,
                "schema": { "type": "string" }
            })
        })
        .collect()
}

fn add_public_pair(paths: &mut Map<String, Value>, suffix: &str, operations: Vec<(&str, Value)>) {
    add_path(paths, &format!("/{suffix}"), operations.clone());
    add_path(paths, &format!("/api/v1/{suffix}"), operations);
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

fn operation_with_scheme(tag: &str, summary: &str, scheme: &str) -> Value {
    let mut operation = operation(tag, summary, false);
    operation["security"] = json!([{ scheme: [] }]);
    operation
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::openapi;

    #[tokio::test]
    async fn openapi_documents_all_route_groups() {
        let payload = openapi().await.0;
        let paths = payload
            .get("paths")
            .and_then(|value| value.as_object())
            .unwrap();

        for path in [
            "/health",
            "/api/v1/article",
            "/api/v1/comment/{comment_id}/like",
            "/storage/{file_path}",
            "/admin-api/articles/{article_id}",
            "/admin-api/media/direct-upload/complete/jobs",
            "/admin-api/backups/{filename}/download",
            "/admin-api/privacy/anonymize",
        ] {
            assert!(paths.contains_key(path), "missing documented path: {path}");
        }

        assert_eq!(
            paths["/admin-api/articles/{article_id}"]["get"]["parameters"][0]["name"],
            "article_id"
        );
        assert_eq!(
            paths["/admin-api/articles"]["get"]["security"][0]["adminCookie"],
            json!([])
        );
        assert_eq!(
            paths["/metrics"]["get"]["security"][0]["metricsBearer"],
            json!([])
        );
    }
}
