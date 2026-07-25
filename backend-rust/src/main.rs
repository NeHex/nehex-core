mod api_response;
mod audit_log;
mod background_job_repository;
mod background_job_service;
mod cache;
mod client_ip;
mod comment_repository;
mod config;
#[cfg(feature = "sqlx-checked")]
mod database_contracts;
mod error;
mod i18n;
mod log_buffer;
mod metrics;
mod migrations;
mod request_context;
mod routes;
mod security_store;
mod settings_repository;
mod startup;
mod state;
mod storage_local;
mod text;
mod websocket_limits;

use std::{net::SocketAddr, sync::Arc, time::Instant};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use config::Settings;
use error::{AppError, AppResult};
use state::AppState;
use tokio::sync::RwLock;
use tower_http::{
    cors::{AllowHeaders, AllowMethods, Any, CorsLayer},
    trace::TraceLayer,
};
use tracing::{Instrument, field, info, info_span, warn};
use tracing_subscriber::{EnvFilter, fmt, fmt::writer::MakeWriterExt};

const X_ROBOTS_TAG_HEADER_NAME: &str = "x-robots-tag";
const ADMIN_NOINDEX_HEADER_VALUE: &str = "noindex, nofollow, noarchive";

#[tokio::main]
async fn main() -> Result<(), anyhow::Error> {
    dotenvy::dotenv().ok();
    init_tracing();

    if let Err(error) = run().await {
        eprintln!("{error}");
        return Err(anyhow::anyhow!(error.to_string()));
    }

    Ok(())
}

async fn run() -> AppResult<()> {
    let settings = Arc::new(Settings::load());
    let paths = Arc::new(state::ProjectPaths::discover());

    startup::check_admin_secret_safety(&settings)?;
    startup::check_production_settings(&settings)?;
    startup::ensure_admin_frontend(&settings, &paths)?;
    startup::wait_for_database_ready(&settings).await?;
    let db_pool = startup::create_db_pool(&settings).await?;
    if std::env::args().nth(1).as_deref() == Some("migrate") {
        migrations::run(&db_pool).await?;
        info!("database migrations completed");
        return Ok(());
    }
    migrations::require_current(&db_pool).await?;
    let runtime_cache = if settings.redis_enabled {
        Arc::new(
            cache::RuntimeCache::new_with_redis(
                settings.simple_cache_max_entries,
                cache::RedisCacheSettings {
                    url: settings.redis_url.clone(),
                    prefix: settings.redis_cache_prefix.clone(),
                    retry_seconds: settings.redis_connect_retry_seconds,
                    socket_connect_timeout_seconds: settings.redis_socket_connect_timeout,
                    socket_timeout_seconds: settings.redis_socket_timeout,
                },
            )
            .with_max_value_bytes(settings.simple_cache_max_value_bytes),
        )
    } else {
        Arc::new(
            cache::RuntimeCache::new(settings.simple_cache_max_entries)
                .with_max_value_bytes(settings.simple_cache_max_value_bytes),
        )
    };

    let state = AppState {
        settings: settings.clone(),
        db_pool,
        paths,
        admin_index_cache: Arc::new(RwLock::new(None)),
        admin_path_cache: Arc::new(RwLock::new(None)),
        runtime_cache,
        security_store: Arc::new(if settings.redis_enabled {
            security_store::SecurityStore::new_redis(
                settings.redis_url.clone(),
                format!("{}security:", settings.redis_cache_prefix),
                settings.login_max_failures,
                settings.login_failure_window_seconds,
                settings.login_block_seconds,
                settings.redis_socket_connect_timeout,
                settings.redis_socket_timeout,
            )
        } else {
            security_store::SecurityStore::new_memory(
                settings.login_max_failures,
                settings.login_failure_window_seconds,
                settings.login_block_seconds,
            )
        }),
        backup_restore_lock: Arc::new(tokio::sync::Mutex::new(())),
        upload_semaphore: Arc::new(tokio::sync::Semaphore::new(
            settings.upload_max_concurrency.max(1),
        )),
        websocket_limiter: Arc::new(websocket_limits::WebSocketConnectionLimiter::default()),
        online_presence_hub: Arc::new(routes::ws_online::OnlinePresenceHub::new()),
        content_updates_hub: Arc::new(routes::ws_content_updates::ContentUpdatesHub::new()),
        background_tasks: tokio_util::task::TaskTracker::new(),
        background_job_handles: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
    };

    let interrupted_jobs = background_job_service::recover_interrupted_jobs(&state).await?;
    if interrupted_jobs > 0 {
        warn!(
            interrupted_jobs,
            "marked interrupted background jobs as failed"
        );
    }

    let redis_subscriber = routes::ws_content_updates::spawn_redis_subscriber(state.clone());
    let public_api_router = routes::public_api::router();

    let cors_layer = build_cors_layer(&settings);
    let admin_api_router = routes::admin_api::router()
        .layer(middleware::from_fn_with_state(
            state.clone(),
            routes::admin_accounts::permission_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            audit_log::middleware,
        ))
        .layer(middleware::from_fn(append_admin_noindex_header));

    let app = Router::new()
        .route("/health", get(routes::health::health))
        .route("/health/live", get(routes::health::liveness))
        .route("/health/ready", get(routes::health::readiness))
        .route("/version", get(routes::health::version))
        .route("/openapi.json", get(routes::api_contract::openapi))
        .route("/metrics", get(metrics::endpoint))
        .merge(public_api_router.clone())
        .nest("/api/v1", public_api_router)
        .merge(routes::sync_api::router())
        .merge(routes::storage_files::router())
        .merge(routes::ws_online::router())
        .merge(routes::ws_content_updates::router())
        .nest("/admin-api", admin_api_router)
        .fallback(routes::admin_static::fallback_handler)
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            append_request_id_and_security_headers,
        ))
        .layer(cors_layer)
        .with_state(state.clone());

    let bind_addr = SocketAddr::from(([0, 0, 0, 0], settings.app_port));
    info!(
        "starting {} {} on {bind_addr}",
        settings.app_name, settings.app_version
    );

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|error| AppError::internal(format!("Failed to bind {bind_addr}: {error}")))?;

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .map_err(|error| AppError::internal(format!("HTTP server exited unexpectedly: {error}")))?;

    info!("HTTP server stopped; closing database pool");
    if let Some(task) = redis_subscriber {
        task.abort();
    }
    state.background_tasks.close();
    if tokio::time::timeout(
        std::time::Duration::from_secs(30),
        state.background_tasks.wait(),
    )
    .await
    .is_err()
    {
        warn!("background tasks did not finish within the shutdown timeout");
    }
    state.db_pool.close().await;

    Ok(())
}

async fn append_admin_noindex_header(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        HeaderName::from_static(X_ROBOTS_TAG_HEADER_NAME),
        HeaderValue::from_static(ADMIN_NOINDEX_HEADER_VALUE),
    );
    response
}

const REQUEST_ID_HEADER_NAME: &str = "x-request-id";
const MAX_REQUEST_ID_LENGTH: usize = 128;

async fn append_request_id_and_security_headers(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER_NAME)
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= MAX_REQUEST_ID_LENGTH
                && value.bytes().all(|byte| byte.is_ascii_graphic())
        })
        .map(ToOwned::to_owned)
        .unwrap_or_else(generate_request_id);

    if let Ok(value) = HeaderValue::from_str(&request_id) {
        request
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER_NAME), value);
    }

    let locale = i18n::Locale::from_headers(request.headers());
    let source_ip = request
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
        .map(|connect_info| {
            client_ip::resolve(
                request.headers(),
                connect_info.0,
                state.settings.trust_proxy_headers,
            )
            .to_string()
        })
        .unwrap_or_default();
    let span = info_span!(
        "http_request",
        service = %state.settings.app_name,
        version = %state.settings.app_version,
        request_id = %request_id,
        method = %request.method(),
        path = %request.uri().path(),
        status = field::Empty,
        duration_ms = field::Empty,
        response_bytes = field::Empty,
        source_ip = %source_ip,
        account = field::Empty,
        error_code = field::Empty,
    );
    let started_at = Instant::now();
    let request_future = next.run(request).instrument(span.clone());
    let mut response = request_context::scope(request_id.clone(), locale, request_future).await;
    let duration_ms = started_at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let response_bytes = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    span.record("status", response.status().as_u16());
    span.record("duration_ms", duration_ms);
    span.record("response_bytes", response_bytes);
    metrics::record_http(response.status(), duration_ms);
    info!(parent: &span, "request completed");
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER_NAME), value);
    }
    response.headers_mut().insert(
        header::CONTENT_LANGUAGE,
        HeaderValue::from_static(locale.content_language()),
    );
    response.headers_mut().insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), geolocation=(), microphone=()"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self' data: https:; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
        ),
    );
    response.headers_mut().insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    response
}

fn generate_request_id() -> String {
    use rand::RngCore;

    let mut bytes = [0_u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn build_cors_layer(settings: &Settings) -> CorsLayer {
    let mut layer = CorsLayer::new();

    let has_wildcard = settings
        .cors_allow_origins
        .iter()
        .any(|origin| origin == "*");
    let is_dev_env = settings.is_dev_env();
    let allow_wildcard = has_wildcard && is_dev_env;

    if has_wildcard {
        if allow_wildcard {
            layer = layer.allow_origin(Any);
        } else {
            warn!(
                "CORS_ALLOW_ORIGINS contains '*' in non-dev APP_ENV={}, falling back to restrictive mode",
                settings.app_env
            );
        }
    } else {
        let origins = settings
            .cors_allow_origins
            .iter()
            .filter_map(|origin| origin.parse().ok())
            .collect::<Vec<http::HeaderValue>>();

        if origins.is_empty() {
            if is_dev_env {
                layer = layer.allow_origin(Any);
            } else {
                warn!(
                    "CORS_ALLOW_ORIGINS is empty or invalid in non-dev APP_ENV={}, keeping restrictive default",
                    settings.app_env
                );
            }
        } else {
            layer = layer.allow_origin(origins);
        }
    }

    if settings.cors_allow_credentials && !allow_wildcard {
        // tower-http rejects wildcard CORS headers/methods when credentials are enabled.
        layer = layer
            .allow_methods(AllowMethods::mirror_request())
            .allow_headers(AllowHeaders::mirror_request())
            .allow_credentials(true);
    } else {
        layer = layer.allow_methods(Any).allow_headers(Any);
    }

    layer
}

fn init_tracing() {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let log_writer = std::io::stdout.and(log_buffer::make_writer());

    let settings = Settings::load();
    let builder = fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .with_writer(log_writer);
    if settings.is_dev_env() {
        builder.compact().init();
    } else {
        builder.json().flatten_event(true).init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            warn!("failed to install Ctrl+C handler: {error}");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => warn!("failed to install SIGTERM handler: {error}"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("shutdown signal received");
}
