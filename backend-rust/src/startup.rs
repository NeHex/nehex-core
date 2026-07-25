use std::{
    process::{Command, Stdio},
    time::Duration,
};

use sqlx::{
    ConnectOptions, Connection, Executor, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tracing::{info, warn};

use crate::{
    config::Settings,
    error::{AppError, AppResult},
    state::ProjectPaths,
};

pub fn check_admin_secret_safety(settings: &Settings) -> AppResult<()> {
    if !settings.is_dev_env()
        && (settings.admin_api_secret.trim().len() < 32
            || matches!(
                settings.admin_api_secret.trim(),
                "please-change-me" | "replace-with-a-random-32-byte-secret" | "change-me"
            ))
    {
        return Err(AppError::internal(
            "ADMIN_API_SECRET must be a non-default secret of at least 32 characters outside development environments.",
        ));
    }
    Ok(())
}

pub fn check_production_settings(settings: &Settings) -> AppResult<()> {
    if settings.is_dev_env() {
        return Ok(());
    }

    if settings.db_url.trim().is_empty()
        && (settings.db_password.trim().is_empty()
            || matches!(
                settings.db_password.trim(),
                "change-me" | "please-change-me" | "replace-with-a-strong-database-password"
            ))
    {
        return Err(AppError::internal(
            "DB_PASSWORD must be explicitly configured outside development environments.",
        ));
    }
    if settings.admin_api_client_id.trim().is_empty() {
        return Err(AppError::internal(
            "ADMIN_API_CLIENT_ID must not be empty outside development environments.",
        ));
    }
    if settings.metrics_bearer_token.trim().len() < 24
        || settings.metrics_bearer_token == "replace-with-a-random-metrics-token"
    {
        return Err(AppError::internal(
            "METRICS_BEARER_TOKEN must be a non-default token of at least 24 characters outside development environments.",
        ));
    }
    if settings.admin_developer_cli_enabled
        && (settings.admin_developer_cli_allowed_accounts.is_empty()
            || settings
                .admin_developer_cli_allowed_accounts
                .iter()
                .any(|value| value == "*"))
    {
        return Err(AppError::internal(
            "ADMIN_DEVELOPER_CLI_ALLOWED_ACCOUNTS must explicitly list permitted accounts outside development environments.",
        ));
    }
    Ok(())
}

pub fn ensure_admin_frontend(settings: &Settings, paths: &ProjectPaths) -> AppResult<()> {
    if settings.admin_manager_build_on_startup {
        if !settings.is_dev_env() {
            return Err(AppError::internal(
                "ADMIN_MANAGER_BUILD_ON_STARTUP is not allowed outside development environments. Build the admin frontend in CI/CD.",
            ));
        }
        build_admin_frontend(paths)?;
    }

    if !paths.admin_index_file.exists() {
        return Err(AppError::internal(
            "Admin manager frontend dist not found. Set ADMIN_MANAGER_BUILD_ON_STARTUP=true or build app/nehex-admin first.",
        ));
    }

    Ok(())
}

pub async fn wait_for_database_ready(settings: &Settings) -> AppResult<()> {
    let max_retries = settings.db_startup_max_retries.max(1);
    let retry_interval = settings.db_startup_retry_interval_seconds.max(1);
    let connect_timeout = Duration::from_secs(settings.db_connect_timeout_seconds.max(1));
    let database_url = settings.database_url();

    if !database_url.starts_with("postgresql://") && !database_url.starts_with("postgres://") {
        return Err(AppError::internal(
            "Unsupported database backend. Only PostgreSQL is supported.",
        ));
    }

    let mut last_error = String::new();
    for attempt in 1..=max_retries {
        match tokio::time::timeout(connect_timeout, PgConnection::connect(&database_url)).await {
            Ok(result) => match result {
                Ok(conn) => {
                    let _ = conn.close().await;
                    if attempt > 1 {
                        info!("[startup] database ready after retry {attempt}/{max_retries}");
                    }
                    return Ok(());
                }
                Err(error) => {
                    last_error = error.to_string();
                    if attempt < max_retries {
                        warn!(
                            "[startup] database not ready ({attempt}/{max_retries}) {}:{}, retry in {retry_interval}s: {last_error}",
                            settings.db_host, settings.db_port,
                        );
                        tokio::time::sleep(Duration::from_secs(retry_interval)).await;
                    }
                }
            },
            Err(_) => {
                last_error = format!(
                    "connection timeout after {}s",
                    connect_timeout.as_secs().max(1)
                );
                if attempt < max_retries {
                    warn!(
                        "[startup] database not ready ({attempt}/{max_retries}) {}:{}, retry in {retry_interval}s: {last_error}",
                        settings.db_host, settings.db_port,
                    );
                    tokio::time::sleep(Duration::from_secs(retry_interval)).await;
                }
            }
        }
    }

    Err(AppError::internal(format!(
        "[startup] database unavailable after retries ({max_retries} attempts, host={}, port={}): {last_error}",
        settings.db_host, settings.db_port,
    )))
}

pub async fn create_db_pool(settings: &Settings) -> AppResult<PgPool> {
    let max_connections = settings
        .db_pool_size
        .saturating_add(settings.db_max_overflow)
        .max(1);

    let statement_timeout_ms = settings
        .db_read_timeout_seconds
        .max(settings.db_write_timeout_seconds)
        .max(1)
        .saturating_mul(1000);
    let lock_timeout_ms = settings.db_lock_timeout_seconds.max(1).saturating_mul(1000);
    let connect_options: PgConnectOptions = settings
        .database_url()
        .parse()
        .map_err(|error| AppError::internal(format!("Invalid database URL: {error}")))?;
    let connect_options = connect_options.log_slow_statements(
        tracing::log::LevelFilter::Warn,
        Duration::from_millis(settings.db_slow_query_threshold_ms.max(1)),
    );
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(settings.db_pool_timeout_seconds.max(1)))
        .after_connect(move |connection, _| {
            Box::pin(async move {
                connection
                    .execute(
                        format!(
                            "SET statement_timeout = {statement_timeout_ms}; SET lock_timeout = {lock_timeout_ms}; SET idle_in_transaction_session_timeout = 30000"
                        )
                        .as_str(),
                    )
                    .await?;
                Ok(())
            })
        })
        .connect_with(connect_options)
        .await
        .map_err(|error| AppError::internal(format!("Failed to create database pool: {error}")))?;

    Ok(pool)
}

fn build_admin_frontend(paths: &ProjectPaths) -> AppResult<()> {
    let npm_available = Command::new("npm")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);

    if !npm_available {
        if paths.admin_index_file.exists() {
            warn!(
                "[startup] `npm` not found in PATH, skip admin frontend build and use prebuilt dist files."
            );
            return Ok(());
        }

        return Err(AppError::internal(
            "Admin frontend build failed: `npm` not found in PATH and no prebuilt admin dist found.",
        ));
    }

    run_startup_command(&["npm", "install"], &paths.admin_project_dir)?;
    run_startup_command(&["npm", "run", "build"], &paths.admin_project_dir)?;
    Ok(())
}

fn run_startup_command(command: &[&str], cwd: &std::path::Path) -> AppResult<()> {
    let command_text = command.join(" ");
    info!("[startup] running `{}` in {}", command_text, cwd.display());

    let mut cmd = Command::new(command[0]);
    cmd.args(&command[1..]);
    let status = cmd.current_dir(cwd).status().map_err(|error| {
        AppError::internal(format!(
            "Failed to run startup command `{command_text}`: {error}"
        ))
    })?;

    if !status.success() {
        return Err(AppError::internal(format!(
            "Admin frontend build failed: `{command_text}` exited with code {:?}.",
            status.code()
        )));
    }

    Ok(())
}
