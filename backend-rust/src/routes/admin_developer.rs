use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, Method},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use tokio::{process::Command, time::timeout};
use tracing::info;

use crate::{
    error::{AppError, AppResult},
    log_buffer,
    state::AppState,
};

use super::admin_auth;

const MAX_OUTPUT_BYTES: usize = 120_000;
const MAX_COMMAND_CHARS: usize = 4_096;
const MAX_CLI_ARGUMENTS: usize = 64;
const COMMAND_TIMEOUT_SECONDS: u64 = 15;
const POSTGRES_QUERY_MAX_ROWS: usize = 200;
const CONFIRMATION_TTL_SECONDS: u64 = 60;

#[derive(Deserialize)]
pub struct AdminDeveloperCliExecuteRequest {
    engine: String,
    command: String,
    confirmation_token: String,
}

#[derive(Deserialize)]
pub struct AdminDeveloperCliConfirmRequest {
    engine: String,
    command: String,
}

#[derive(Serialize)]
pub struct AdminDeveloperCliConfirmResponse {
    data: AdminDeveloperCliConfirmData,
}

#[derive(Serialize)]
struct AdminDeveloperCliConfirmData {
    confirmation_token: String,
    expires_in: u64,
}

#[derive(Serialize)]
pub struct AdminDeveloperCliExecuteResponse {
    data: AdminDeveloperCliExecuteData,
}

#[derive(Serialize)]
struct AdminDeveloperCliExecuteData {
    engine: String,
    command: String,
    output: String,
    exit_code: i32,
    duration_ms: u64,
    truncated: bool,
}

#[derive(Deserialize)]
pub struct AdminDeveloperLogListQuery {
    limit: Option<usize>,
    keyword: Option<String>,
}

#[derive(Serialize)]
pub struct AdminDeveloperLogListResponse {
    data: Vec<String>,
    total: usize,
}

struct DeveloperCommandOutput {
    output: String,
    exit_code: i32,
    truncated: bool,
}

pub async fn admin_execute_developer_cli(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    ConnectInfo(remote_addr): ConnectInfo<std::net::SocketAddr>,
    Json(payload): Json<AdminDeveloperCliExecuteRequest>,
) -> AppResult<Json<AdminDeveloperCliExecuteResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    if !state.settings.admin_developer_cli_enabled {
        return Err(AppError::Forbidden(
            "Developer CLI is disabled by server configuration".to_string(),
        ));
    }
    require_developer_cli_permission(&state, &principal.account)?;

    let engine = payload.engine.trim().to_lowercase();
    let command = payload.command.trim().to_string();
    validate_developer_command(&engine, &command)?;
    let source_ip = request_source_ip(&state, &headers, remote_addr);
    let binding = confirmation_binding(&principal.account, &source_ip, &engine, &command);
    let token_hash = hex::encode(Sha256::digest(payload.confirmation_token.trim().as_bytes()));
    if payload.confirmation_token.trim().is_empty()
        || !state
            .security_store
            .consume_one_time_confirmation(&token_hash, &binding)
            .await?
    {
        return Err(AppError::Forbidden(
            "A valid one-time confirmation token is required".to_string(),
        ));
    }

    let started_at = Instant::now();
    let result = match engine.as_str() {
        "docker" => execute_docker_cli(&command).await?,
        "postgres" | "postgresql" => execute_postgresql_cli(&state, &command).await?,
        _ => {
            return Err(AppError::Unprocessable(
                "engine must be docker or postgresql".to_string(),
            ));
        }
    };
    let duration_ms = started_at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    info!(
        target: "security_audit",
        account = %principal.account,
        action = "developer_cli",
        engine = %engine,
        command_len = command.len(),
        exit_code = result.exit_code,
        duration_ms,
        source_ip = %source_ip,
        "developer CLI command completed"
    );

    Ok(Json(AdminDeveloperCliExecuteResponse {
        data: AdminDeveloperCliExecuteData {
            engine,
            command,
            output: result.output,
            exit_code: result.exit_code,
            duration_ms,
            truncated: result.truncated,
        },
    }))
}

pub async fn admin_confirm_developer_cli(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    ConnectInfo(remote_addr): ConnectInfo<std::net::SocketAddr>,
    Json(payload): Json<AdminDeveloperCliConfirmRequest>,
) -> AppResult<Json<AdminDeveloperCliConfirmResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    if !state.settings.admin_developer_cli_enabled {
        return Err(AppError::Forbidden(
            "Developer CLI is disabled by server configuration".to_string(),
        ));
    }
    require_developer_cli_permission(&state, &principal.account)?;
    let engine = payload.engine.trim().to_lowercase();
    let command = payload.command.trim().to_string();
    validate_developer_command(&engine, &command)?;
    let source_ip = request_source_ip(&state, &headers, remote_addr);
    let binding = confirmation_binding(&principal.account, &source_ip, &engine, &command);
    let confirmation_token = random_confirmation_token();
    let token_hash = hex::encode(Sha256::digest(confirmation_token.as_bytes()));
    state
        .security_store
        .issue_one_time_confirmation(&token_hash, &binding, CONFIRMATION_TTL_SECONDS)
        .await?;
    info!(
        target: "security_audit",
        account = %principal.account,
        action = "developer_cli_confirmation",
        engine = %engine,
        command_len = command.len(),
        source_ip = %source_ip,
        "developer CLI confirmation issued"
    );
    Ok(Json(AdminDeveloperCliConfirmResponse {
        data: AdminDeveloperCliConfirmData {
            confirmation_token,
            expires_in: CONFIRMATION_TTL_SECONDS,
        },
    }))
}

fn require_developer_cli_permission(state: &AppState, account: &str) -> AppResult<()> {
    let normalized = account.trim().to_lowercase();
    let allowed = state
        .settings
        .admin_developer_cli_allowed_accounts
        .iter()
        .any(|value| value == &normalized || (value == "*" && state.settings.is_dev_env()));
    if !allowed {
        return Err(AppError::Forbidden(
            "Developer CLI permission is not granted for this account".to_string(),
        ));
    }
    Ok(())
}

fn validate_developer_command(engine: &str, command: &str) -> AppResult<()> {
    if command.is_empty() {
        return Err(AppError::BadRequest("command is required".to_string()));
    }
    if command.chars().count() > MAX_COMMAND_CHARS {
        return Err(AppError::BadRequest(
            "command exceeds the maximum length".to_string(),
        ));
    }
    match engine {
        "docker" => normalize_docker_args(parse_cli_args(command)?).map(|_| ()),
        "postgres" | "postgresql" => {
            if command.trim().to_lowercase().starts_with("query ") {
                normalize_read_only_sql(command.trim()[6..].trim()).map(|_| ())
            } else if matches!(
                command.trim().to_lowercase().as_str(),
                "status" | "databases" | "tables"
            ) {
                Ok(())
            } else {
                Err(AppError::Unprocessable(
                    "Unsupported PostgreSQL command".to_string(),
                ))
            }
        }
        _ => Err(AppError::Unprocessable(
            "engine must be docker or postgresql".to_string(),
        )),
    }
}

fn request_source_ip(
    state: &AppState,
    headers: &HeaderMap,
    remote_addr: std::net::SocketAddr,
) -> String {
    if state.settings.trust_proxy_headers
        && let Some(first) = headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        return first.chars().take(128).collect();
    }
    remote_addr.ip().to_string()
}

fn confirmation_binding(account: &str, source_ip: &str, engine: &str, command: &str) -> String {
    hex::encode(Sha256::digest(
        format!("{account}\n{source_ip}\n{engine}\n{command}").as_bytes(),
    ))
}

fn random_confirmation_token() -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use rand::RngCore;
    let mut bytes = [0_u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub async fn admin_list_developer_logs(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<AdminDeveloperLogListQuery>,
) -> AppResult<Json<AdminDeveloperLogListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let limit = query.limit.unwrap_or(300).clamp(1, 2_000);
    let keyword = query.keyword.as_deref();
    let (total, data) = log_buffer::list_recent_logs(limit, keyword);

    Ok(Json(AdminDeveloperLogListResponse { data, total }))
}

async fn execute_docker_cli(command_text: &str) -> AppResult<DeveloperCommandOutput> {
    let args = parse_cli_args(command_text)?;
    let normalized_args = normalize_docker_args(args)?;
    run_os_command(
        "docker",
        &normalized_args,
        Duration::from_secs(COMMAND_TIMEOUT_SECONDS),
    )
    .await
}

async fn execute_postgresql_cli(
    state: &AppState,
    command_text: &str,
) -> AppResult<DeveloperCommandOutput> {
    let trimmed = command_text.trim();
    let lower = trimmed.to_lowercase();

    if lower == "status" {
        let row = sqlx::query(
            "SELECT current_database() AS db_name, current_user AS db_user, now()::text AS now_at, version() AS pg_version",
        )
        .fetch_one(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to query PostgreSQL status: {error}")))?;

        let db_name = row
            .try_get::<String, _>("db_name")
            .unwrap_or_else(|_| "unknown".to_string());
        let db_user = row
            .try_get::<String, _>("db_user")
            .unwrap_or_else(|_| "unknown".to_string());
        let now_at = row
            .try_get::<String, _>("now_at")
            .unwrap_or_else(|_| "unknown".to_string());
        let pg_version = row
            .try_get::<String, _>("pg_version")
            .unwrap_or_else(|_| "unknown".to_string());

        return Ok(DeveloperCommandOutput {
            output: format!(
                "database : {db_name}\nuser     : {db_user}\nnow      : {now_at}\nversion  : {pg_version}"
            ),
            exit_code: 0,
            truncated: false,
        });
    }

    if lower == "databases" {
        let rows = sqlx::query(
            "SELECT datname AS name, pg_get_userbyid(datdba) AS owner \
             FROM pg_database WHERE datistemplate = false ORDER BY datname ASC",
        )
        .fetch_all(&state.db_pool)
        .await
        .map_err(|error| {
            AppError::internal(format!("Failed to list PostgreSQL databases: {error}"))
        })?;

        let table_rows = rows
            .into_iter()
            .map(|row| {
                vec![
                    row.try_get::<String, _>("name").unwrap_or_default(),
                    row.try_get::<String, _>("owner").unwrap_or_default(),
                ]
            })
            .collect::<Vec<Vec<String>>>();

        return Ok(DeveloperCommandOutput {
            output: render_table(&["database", "owner"], &table_rows),
            exit_code: 0,
            truncated: false,
        });
    }

    if lower == "tables" {
        let rows = sqlx::query(
            "SELECT tablename AS table_name FROM pg_tables \
             WHERE schemaname = 'public' ORDER BY tablename ASC",
        )
        .fetch_all(&state.db_pool)
        .await
        .map_err(|error| {
            AppError::internal(format!("Failed to list PostgreSQL tables: {error}"))
        })?;

        let table_rows = rows
            .into_iter()
            .map(|row| {
                vec![
                    row.try_get::<String, _>("table_name")
                        .unwrap_or_else(|_| "unknown".to_string()),
                ]
            })
            .collect::<Vec<Vec<String>>>();

        return Ok(DeveloperCommandOutput {
            output: render_table(&["table_name"], &table_rows),
            exit_code: 0,
            truncated: false,
        });
    }

    if lower.starts_with("query ") {
        let raw_sql = trimmed[6..].trim();
        let sql = normalize_read_only_sql(raw_sql)?;
        let mut tx = state.db_pool.begin().await.map_err(|error| {
            AppError::internal(format!(
                "Failed to begin read-only query transaction: {error}"
            ))
        })?;
        let can_write = sqlx::query_scalar::<_, bool>(
            "SELECT has_schema_privilege(current_user, 'public', 'CREATE') \
             OR EXISTS (SELECT 1 FROM information_schema.tables t WHERE t.table_schema = 'public' \
             AND (has_table_privilege(current_user, quote_ident(t.table_schema) || '.' || quote_ident(t.table_name), 'INSERT') \
               OR has_table_privilege(current_user, quote_ident(t.table_schema) || '.' || quote_ident(t.table_name), 'UPDATE') \
               OR has_table_privilege(current_user, quote_ident(t.table_schema) || '.' || quote_ident(t.table_name), 'DELETE')))"
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| AppError::internal(format!("Failed to inspect PostgreSQL privileges: {error}")))?;
        if can_write && !state.settings.is_dev_env() {
            return Err(AppError::Forbidden(
                "Developer SQL requires a dedicated read-only database role outside development"
                    .to_string(),
            ));
        }
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to enforce read-only transaction: {error}"))
            })?;
        sqlx::query("SET LOCAL statement_timeout = '5s'")
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to set statement timeout: {error}"))
            })?;
        sqlx::query("SET LOCAL lock_timeout = '1s'")
            .execute(&mut *tx)
            .await
            .map_err(|error| AppError::internal(format!("Failed to set lock timeout: {error}")))?;
        let wrapped_sql = format!(
            "SELECT row_to_json(result_row)::text AS row_json FROM ({sql}) AS result_row LIMIT {POSTGRES_QUERY_MAX_ROWS}"
        );
        let rows = sqlx::query(&wrapped_sql)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| {
                AppError::internal(format!("Failed to execute PostgreSQL query: {error}"))
            })?;
        tx.rollback().await.map_err(|error| {
            AppError::internal(format!(
                "Failed to close read-only query transaction: {error}"
            ))
        })?;

        let output = if rows.is_empty() {
            "(0 rows)".to_string()
        } else {
            rows.into_iter()
                .enumerate()
                .map(|(index, row)| {
                    let line = row
                        .try_get::<String, _>("row_json")
                        .unwrap_or_else(|_| "{}".to_string());
                    format!("[{}] {line}", index + 1)
                })
                .collect::<Vec<String>>()
                .join("\n")
        };
        let (output, truncated) = truncate_output(&output, MAX_OUTPUT_BYTES);

        return Ok(DeveloperCommandOutput {
            output,
            exit_code: 0,
            truncated,
        });
    }

    Err(AppError::Unprocessable(
        "Unsupported PostgreSQL command. Use: status | databases | tables | query <SQL>"
            .to_string(),
    ))
}

fn normalize_read_only_sql(raw_sql: &str) -> AppResult<String> {
    let mut normalized = raw_sql.trim().to_string();
    if normalized.is_empty() {
        return Err(AppError::BadRequest(
            "SQL query cannot be empty".to_string(),
        ));
    }

    if normalized.ends_with(';') {
        normalized.pop();
    }
    normalized = normalized.trim().to_string();

    if normalized.is_empty() {
        return Err(AppError::BadRequest(
            "SQL query cannot be empty".to_string(),
        ));
    }
    if normalized.contains(';') {
        return Err(AppError::Forbidden(
            "Only a single read-only SQL statement is allowed".to_string(),
        ));
    }

    let upper = normalized.to_ascii_uppercase();
    if !(upper.starts_with("SELECT ")
        || upper.starts_with("SHOW ")
        || upper.starts_with("WITH ")
        || upper.starts_with("EXPLAIN "))
    {
        return Err(AppError::Forbidden(
            "Only read-only SQL is allowed (SELECT/SHOW/WITH/EXPLAIN)".to_string(),
        ));
    }

    let tokens = upper
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .filter(|token| !token.is_empty())
        .collect::<Vec<&str>>();
    let blocked = [
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "TRUNCATE", "CREATE", "GRANT", "REVOKE",
        "CALL", "DO", "VACUUM", "COPY",
    ];
    if tokens.iter().any(|token| blocked.contains(token)) {
        return Err(AppError::Forbidden(
            "Detected non-read-only SQL keyword".to_string(),
        ));
    }

    Ok(normalized)
}

fn parse_cli_args(input: &str) -> AppResult<Vec<String>> {
    if input.chars().count() > MAX_COMMAND_CHARS {
        return Err(AppError::BadRequest(
            "command exceeds the maximum length".to_string(),
        ));
    }
    if input.contains(['\n', '\r', '\0']) {
        return Err(AppError::BadRequest(
            "Invalid command syntax: control characters are not allowed".to_string(),
        ));
    }

    let mut args = Vec::<String>::new();
    let mut current = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }

        if ch == '\\' && !in_single_quote {
            escaped = true;
            continue;
        }

        if ch == '\'' && !in_double_quote {
            in_single_quote = !in_single_quote;
            continue;
        }
        if ch == '"' && !in_single_quote {
            in_double_quote = !in_double_quote;
            continue;
        }

        if ch.is_whitespace() && !in_single_quote && !in_double_quote {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
            continue;
        }

        current.push(ch);
    }

    if escaped || in_single_quote || in_double_quote {
        return Err(AppError::BadRequest(
            "Invalid command syntax: quote or escape is not closed".to_string(),
        ));
    }
    if !current.is_empty() {
        args.push(current);
    }
    if args.is_empty() {
        return Err(AppError::BadRequest("command is required".to_string()));
    }

    Ok(args)
}

fn normalize_docker_args(args: Vec<String>) -> AppResult<Vec<String>> {
    validate_cli_tokens(&args)?;
    let command = args[0].to_lowercase();

    match command.as_str() {
        "ps" | "images" | "version" | "info" => Ok(args),
        "inspect" => {
            if args.len() < 2 {
                return Err(AppError::BadRequest(
                    "docker inspect requires a target name".to_string(),
                ));
            }
            Ok(args)
        }
        "logs" => {
            if args.len() < 2 {
                return Err(AppError::BadRequest(
                    "docker logs requires a container name".to_string(),
                ));
            }
            let mut normalized = args;
            if !has_tail_flag(&normalized[1..]) {
                normalized.push("--tail".to_string());
                normalized.push("500".to_string());
            }
            Ok(normalized)
        }
        "compose" => normalize_docker_compose_args(args),
        _ => Err(AppError::Forbidden(
            "Unsupported docker command. Allowed: ps | images | version | info | inspect | logs | compose ps|logs".to_string(),
        )),
    }
}

fn normalize_docker_compose_args(args: Vec<String>) -> AppResult<Vec<String>> {
    if args.len() < 2 {
        return Err(AppError::BadRequest(
            "docker compose requires a subcommand".to_string(),
        ));
    }

    let subcommand = args[1].to_lowercase();
    if subcommand != "ps" && subcommand != "logs" {
        return Err(AppError::Forbidden(
            "Only docker compose ps/logs is allowed".to_string(),
        ));
    }

    let mut normalized = args;
    if subcommand == "logs" && !has_tail_flag(&normalized[2..]) {
        normalized.push("--tail".to_string());
        normalized.push("500".to_string());
    }
    Ok(normalized)
}

fn validate_cli_tokens(tokens: &[String]) -> AppResult<()> {
    if tokens.len() > MAX_CLI_ARGUMENTS {
        return Err(AppError::BadRequest(
            "Invalid command syntax: too many arguments".to_string(),
        ));
    }
    if tokens.iter().any(|token| token.is_empty()) {
        return Err(AppError::BadRequest(
            "Invalid command syntax: empty argument".to_string(),
        ));
    }
    if tokens.iter().any(|token| token.len() > 256) {
        return Err(AppError::BadRequest(
            "Invalid command syntax: argument is too long".to_string(),
        ));
    }
    if tokens
        .iter()
        .any(|token| token.contains('\n') || token.contains('\r') || token.contains('\0'))
    {
        return Err(AppError::BadRequest(
            "Invalid command syntax: control characters are not allowed".to_string(),
        ));
    }
    if tokens
        .iter()
        .any(|token| token.contains([';', '|', '&', '`', '$', '<', '>']))
    {
        return Err(AppError::BadRequest(
            "Invalid command syntax: shell metacharacters are not allowed".to_string(),
        ));
    }

    Ok(())
}

fn has_tail_flag(args: &[String]) -> bool {
    args.iter()
        .any(|arg| arg == "--tail" || arg.starts_with("--tail="))
}

async fn run_os_command(
    program: &str,
    args: &[String],
    timeout_duration: Duration,
) -> AppResult<DeveloperCommandOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let output = timeout(timeout_duration, cmd.output())
        .await
        .map_err(|_| {
            AppError::ServiceUnavailable(format!(
                "Command timed out after {} seconds",
                timeout_duration.as_secs()
            ))
        })?
        .map_err(|error| {
            AppError::ServiceUnavailable(format!("Failed to execute `{program}`: {error}"))
        })?;

    let exit_code = output.status.code().unwrap_or(-1);
    let merged_output = merge_stdout_stderr(&output.stdout, &output.stderr);
    let (output, truncated) = truncate_output(&merged_output, MAX_OUTPUT_BYTES);

    Ok(DeveloperCommandOutput {
        output,
        exit_code,
        truncated,
    })
}

fn merge_stdout_stderr(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::new();
    if !stdout.is_empty() {
        text.push_str(String::from_utf8_lossy(stdout).as_ref());
    }
    if !stderr.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(String::from_utf8_lossy(stderr).as_ref());
    }

    if text.trim().is_empty() {
        "(no output)".to_string()
    } else {
        text.trim_end().to_string()
    }
}

fn truncate_output(text: &str, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text.to_string(), false);
    }

    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = text[..end].trim_end().to_string();
    truncated.push_str("\n...(输出已截断)");
    (truncated, true)
}

fn render_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return "(0 rows)".to_string();
    }

    let mut widths = headers
        .iter()
        .map(|text| text.len())
        .collect::<Vec<usize>>();
    for row in rows {
        for (index, value) in row.iter().enumerate() {
            if index >= widths.len() {
                widths.push(value.len());
            } else if value.len() > widths[index] {
                widths[index] = value.len();
            }
        }
    }

    let header_line = headers
        .iter()
        .enumerate()
        .map(|(index, text)| format!("{text:width$}", width = widths[index]))
        .collect::<Vec<String>>()
        .join(" | ");
    let separator = widths
        .iter()
        .map(|width| "-".repeat(*width))
        .collect::<Vec<String>>()
        .join("-+-");
    let body = rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(index, value)| format!("{value:width$}", width = widths[index]))
                .collect::<Vec<String>>()
                .join(" | ")
        })
        .collect::<Vec<String>>()
        .join("\n");

    format!("{header_line}\n{separator}\n{body}")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        MAX_CLI_ARGUMENTS, normalize_docker_args, normalize_read_only_sql, parse_cli_args,
        run_os_command,
    };

    #[test]
    fn docker_commands_are_limited_to_read_only_operations() {
        assert!(normalize_docker_args(parse_cli_args("ps").unwrap()).is_ok());
        assert!(normalize_docker_args(parse_cli_args("compose logs backend").unwrap()).is_ok());
        assert!(normalize_docker_args(parse_cli_args("rm backend").unwrap()).is_err());
        assert!(normalize_docker_args(parse_cli_args("compose up backend").unwrap()).is_err());
    }

    #[test]
    fn read_only_sql_rejects_multiple_statements_and_write_keywords() {
        assert!(normalize_read_only_sql("SELECT 1").is_ok());
        assert!(normalize_read_only_sql("SELECT 1; SELECT 2").is_err());
        assert!(
            normalize_read_only_sql("WITH x AS (DELETE FROM settings RETURNING *) SELECT * FROM x")
                .is_err()
        );
    }

    #[test]
    fn cli_parser_handles_quotes_and_rejects_unclosed_or_control_input() {
        assert_eq!(
            parse_cli_args("logs 'api service' --tail=20").unwrap(),
            vec!["logs", "api service", "--tail=20"]
        );
        assert!(parse_cli_args("logs 'api service").is_err());
        assert!(parse_cli_args("logs api\nservice").is_err());
        assert!(parse_cli_args(&"x".repeat(4_097)).is_err());
    }

    #[test]
    fn docker_cli_rejects_long_many_or_shell_like_arguments() {
        assert!(normalize_docker_args(vec!["logs".to_string(), "x".repeat(257)]).is_err());
        let many = std::iter::once("ps".to_string())
            .chain((0..MAX_CLI_ARGUMENTS).map(|index| index.to_string()))
            .collect::<Vec<_>>();
        assert!(normalize_docker_args(many).is_err());
        for command in ["logs api;rm", "logs api|cat", "logs $(whoami)"] {
            assert!(normalize_docker_args(parse_cli_args(command).unwrap()).is_err());
        }
    }

    #[tokio::test]
    async fn os_command_runner_enforces_timeout() {
        let result = run_os_command("sleep", &["1".to_string()], Duration::from_millis(10)).await;
        assert!(matches!(
            result,
            Err(crate::error::AppError::ServiceUnavailable(_))
        ));
    }
}
