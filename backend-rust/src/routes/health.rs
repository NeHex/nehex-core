use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::Serialize;

use crate::state::AppState;

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: String,
}

#[derive(Serialize)]
pub struct VersionResponse {
    pub version: String,
}

pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: state.settings.app_version.clone(),
    })
}

pub async fn liveness(State(state): State<AppState>) -> Json<HealthResponse> {
    health(State(state)).await
}

pub async fn readiness(State(state): State<AppState>) -> impl IntoResponse {
    let db_ready = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db_pool)
        .await
        .is_ok();
    let schema_ready = if db_ready {
        matches!(
            crate::migrations::status(&state.db_pool).await,
            Ok(crate::migrations::SchemaStatus::Current)
                | Ok(crate::migrations::SchemaStatus::Empty)
        )
    } else {
        false
    };
    let status = if db_ready && schema_ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(serde_json::json!({
            "status": if status == StatusCode::OK { "ready" } else { "not_ready" },
            "version": state.settings.app_version,
            "checks": { "database": db_ready, "schema": schema_ready }
        })),
    )
}

pub async fn version(State(state): State<AppState>) -> Json<VersionResponse> {
    Json(VersionResponse {
        version: state.settings.app_version.clone(),
    })
}
