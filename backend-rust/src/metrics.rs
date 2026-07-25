use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::state::AppState;

#[derive(Default)]
struct Metrics {
    http_requests: AtomicU64,
    http_errors: AtomicU64,
    http_duration_ms_sum: AtomicU64,
    http_duration_le_10: AtomicU64,
    http_duration_le_50: AtomicU64,
    http_duration_le_100: AtomicU64,
    http_duration_le_500: AtomicU64,
    http_duration_le_1000: AtomicU64,
    http_duration_le_5000: AtomicU64,
    login_failures: AtomicU64,
    upload_bytes: AtomicU64,
    backup_created: AtomicU64,
    backup_failures: AtomicU64,
    backup_duration_ms_sum: AtomicU64,
    backup_bytes: AtomicU64,
}

fn metrics() -> &'static Metrics {
    static METRICS: OnceLock<Metrics> = OnceLock::new();
    METRICS.get_or_init(Metrics::default)
}

pub fn record_http(status: StatusCode, duration_ms: u64) {
    let metrics = metrics();
    metrics.http_requests.fetch_add(1, Ordering::Relaxed);
    if status.is_client_error() || status.is_server_error() {
        metrics.http_errors.fetch_add(1, Ordering::Relaxed);
    }
    metrics
        .http_duration_ms_sum
        .fetch_add(duration_ms, Ordering::Relaxed);
    for (limit, counter) in [
        (10, &metrics.http_duration_le_10),
        (50, &metrics.http_duration_le_50),
        (100, &metrics.http_duration_le_100),
        (500, &metrics.http_duration_le_500),
        (1000, &metrics.http_duration_le_1000),
        (5000, &metrics.http_duration_le_5000),
    ] {
        if duration_ms <= limit {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub fn record_login_failure() {
    metrics().login_failures.fetch_add(1, Ordering::Relaxed);
}

pub fn record_upload(size_bytes: u64) {
    metrics()
        .upload_bytes
        .fetch_add(size_bytes, Ordering::Relaxed);
}

pub fn record_backup(duration_ms: u64, size_bytes: u64, success: bool) {
    let metrics = metrics();
    if success {
        metrics.backup_created.fetch_add(1, Ordering::Relaxed);
        metrics
            .backup_bytes
            .fetch_add(size_bytes, Ordering::Relaxed);
    } else {
        metrics.backup_failures.fetch_add(1, Ordering::Relaxed);
    }
    metrics
        .backup_duration_ms_sum
        .fetch_add(duration_ms, Ordering::Relaxed);
}

pub async fn endpoint(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let expected = state.settings.metrics_bearer_token.trim();
    let supplied = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default();
    if expected.is_empty() || supplied.as_bytes() != expected.as_bytes() {
        return StatusCode::NOT_FOUND.into_response();
    }

    let metrics = metrics();
    let cache = state.runtime_cache.stats();
    let websocket = state.websocket_limiter.snapshot();
    let db_size = state.db_pool.size();
    let db_idle = state.db_pool.num_idle();
    let request_count = metrics.http_requests.load(Ordering::Relaxed);
    let duration_sum = metrics.http_duration_ms_sum.load(Ordering::Relaxed);
    let body = format!(
        concat!(
            "# TYPE nehex_http_requests_total counter\n",
            "nehex_http_requests_total {request_count}\n",
            "# TYPE nehex_http_errors_total counter\n",
            "nehex_http_errors_total {http_errors}\n",
            "# TYPE nehex_http_request_duration_milliseconds histogram\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"10\"}} {duration_le_10}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"50\"}} {duration_le_50}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"100\"}} {duration_le_100}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"500\"}} {duration_le_500}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"1000\"}} {duration_le_1000}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"5000\"}} {duration_le_5000}\n",
            "nehex_http_request_duration_milliseconds_bucket{{le=\"+Inf\"}} {request_count}\n",
            "nehex_http_request_duration_milliseconds_sum {duration_sum}\n",
            "nehex_http_request_duration_milliseconds_count {request_count}\n",
            "# TYPE nehex_db_pool_connections gauge\n",
            "nehex_db_pool_connections {db_size}\n",
            "nehex_db_pool_idle_connections {db_idle}\n",
            "# TYPE nehex_cache_hits_total counter\n",
            "nehex_cache_hits_total {cache_hits}\n",
            "nehex_cache_misses_total {cache_misses}\n",
            "nehex_cache_redis_fallbacks_total {cache_fallbacks}\n",
            "nehex_cache_rejected_values_total {cache_rejected}\n",
            "# TYPE nehex_websocket_connections gauge\n",
            "nehex_websocket_connections {websocket_total}\n",
            "nehex_websocket_distinct_ips {websocket_ips}\n",
            "# TYPE nehex_login_failures_total counter\n",
            "nehex_login_failures_total {login_failures}\n",
            "nehex_upload_bytes_total {upload_bytes}\n",
            "nehex_backup_created_total {backup_created}\n",
            "nehex_backup_failures_total {backup_failures}\n",
            "nehex_backup_duration_milliseconds_sum {backup_duration}\n",
            "nehex_backup_bytes_total {backup_bytes}\n"
        ),
        request_count = request_count,
        duration_sum = duration_sum,
        db_size = db_size,
        db_idle = db_idle,
        http_errors = metrics.http_errors.load(Ordering::Relaxed),
        duration_le_10 = metrics.http_duration_le_10.load(Ordering::Relaxed),
        duration_le_50 = metrics.http_duration_le_50.load(Ordering::Relaxed),
        duration_le_100 = metrics.http_duration_le_100.load(Ordering::Relaxed),
        duration_le_500 = metrics.http_duration_le_500.load(Ordering::Relaxed),
        duration_le_1000 = metrics.http_duration_le_1000.load(Ordering::Relaxed),
        duration_le_5000 = metrics.http_duration_le_5000.load(Ordering::Relaxed),
        cache_hits = cache.hits,
        cache_misses = cache.misses,
        cache_fallbacks = cache.redis_fallbacks,
        cache_rejected = cache.rejected_values,
        websocket_total = websocket.total,
        websocket_ips = websocket.distinct_ips,
        login_failures = metrics.login_failures.load(Ordering::Relaxed),
        upload_bytes = metrics.upload_bytes.load(Ordering::Relaxed),
        backup_created = metrics.backup_created.load(Ordering::Relaxed),
        backup_failures = metrics.backup_failures.load(Ordering::Relaxed),
        backup_duration = metrics.backup_duration_ms_sum.load(Ordering::Relaxed),
        backup_bytes = metrics.backup_bytes.load(Ordering::Relaxed),
    );
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}
