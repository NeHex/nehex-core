mod cache;
mod config;
mod error;
mod log_buffer;
mod rate_limit;
mod routes;
mod startup;
mod state;
mod storage_local;

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    extract::Request,
    http::{HeaderName, HeaderValue},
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
use tracing::{Instrument, info, info_span, warn};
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
    startup::apply_startup_schema_maintenance(&settings, &db_pool).await;
    let runtime_cache = if settings.redis_enabled {
        Arc::new(cache::RuntimeCache::new_with_redis(
            settings.simple_cache_max_entries,
            cache::RedisCacheSettings {
                url: settings.redis_url.clone(),
                prefix: settings.redis_cache_prefix.clone(),
                retry_seconds: settings.redis_connect_retry_seconds,
                socket_connect_timeout_seconds: settings.redis_socket_connect_timeout,
                socket_timeout_seconds: settings.redis_socket_timeout,
            },
        ))
    } else {
        Arc::new(cache::RuntimeCache::new(settings.simple_cache_max_entries))
    };

    let state = AppState {
        settings: settings.clone(),
        db_pool,
        paths,
        admin_index_cache: Arc::new(RwLock::new(None)),
        admin_path_cache: Arc::new(RwLock::new(None)),
        runtime_cache,
        login_rate_limiter: Arc::new(rate_limit::LoginRateLimiter::new(
            settings.login_max_failures,
            settings.login_failure_window_seconds,
            settings.login_block_seconds,
        )),
        backup_restore_lock: Arc::new(tokio::sync::Mutex::new(())),
        online_presence_hub: Arc::new(routes::ws_online::OnlinePresenceHub::new()),
        content_updates_hub: Arc::new(routes::ws_content_updates::ContentUpdatesHub::new()),
    };

    routes::ws_content_updates::spawn_redis_subscriber(state.clone());

    let cors_layer = build_cors_layer(&settings);
    let admin_api_router =
        routes::admin_api::router().layer(middleware::from_fn(append_admin_noindex_header));

    let app = Router::new()
        .route("/health", get(routes::health::health))
        .route("/version", get(routes::health::version))
        .merge(routes::public_api::router())
        .merge(routes::sync_api::router())
        .merge(routes::storage_files::router())
        .merge(routes::ws_online::router())
        .merge(routes::ws_content_updates::router())
        .nest("/admin-api", admin_api_router)
        .fallback(routes::admin_static::fallback_handler)
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn(append_request_id_and_security_headers))
        .layer(cors_layer)
        .with_state(state);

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
        .await
        .map_err(|error| AppError::internal(format!("HTTP server exited unexpectedly: {error}")))?;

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
        request.headers_mut().insert(
            HeaderName::from_static(REQUEST_ID_HEADER_NAME),
            value,
        );
    }

    let span = info_span!(
        "http_request",
        request_id = %request_id,
        method = %request.method(),
        path = %request.uri().path()
    );
    let mut response = next.run(request).instrument(span).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(
            HeaderName::from_static(REQUEST_ID_HEADER_NAME),
            value,
        );
    }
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

    fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .compact()
        .with_writer(log_writer)
        .init();
}
