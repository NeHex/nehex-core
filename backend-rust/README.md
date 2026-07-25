# NeHex Core Rust Backend

This is the Rust backend for `nehex-core`.

## Current status

Implemented runtime foundation:
- startup config/env loading
- PostgreSQL connectivity and startup readiness check
- optional startup schema bootstrap for core/system tables + compatibility indexes (`DB_AUTO_CREATE_TABLES=true`)
- TTL cache with optional Redis backend + in-memory fallback (`REDIS_ENABLED=true`)
  - honors `REDIS_SOCKET_CONNECT_TIMEOUT` / `REDIS_SOCKET_TIMEOUT`
- install-time schema bootstrap for core tables (`POST /admin-api/install`)
- comment mail notification flow (new comment + reply) with `mail_log` persistence
- CORS, logging, health/version
- admin frontend static fallback (`/nehex-admin/...` style)
- online presence websocket (`/ws/online`)
- content updates websocket (`/ws/content-updates`)
- content sync compensation APIs (`/api/sync/version`, `/api/sync/changes`)
- versioned SQLx migrations and startup schema checks
- Redis-backed session revocation and public/admin rate limits
- multi-admin RBAC, immutable audit logs, metrics, request IDs, and readiness/liveness probes
- observable background jobs with retry, dedupe, cancellation, and interruption recovery
- OpenAPI 3.1 at `/openapi.json`, public API aliases under `/api/v1`, and `zh-CN`/`en` response localization

Migrated public endpoints:
- `GET /article`
- `GET /article/{article_id}`
- `POST /article/{article_id}/read`
- `POST /article/{article_id}/like`
- `GET /comment`
- `POST /comment`
- `POST /comment/{comment_id}/like`
- `GET /project`
- `GET /project/{project_id}`
- `GET /daily`
- `GET /album`
- `GET /album/{album_id}`
- `GET /page`
- `GET /page/{page_key}`
- `GET /friend`
- `POST /friend/apply`
- `POST /friend-apply`
- `GET /setting`
- `GET /setting/theme`
- `GET /setting/site-owner`
- `GET /storage/{file_path}`

Notes:
- object storage upload supports `local`, `r2`, `s3`, `aliyun_oss`, `hi168_s3`
- legacy `object_storage_oss_*` settings are mapped to `s3` config keys
- `object_storage_public_base_url` is honored for URL generation
- external S3-compatible providers support constrained presigned direct upload; completion always downloads and validates/re-encodes the object before final persistence

Migrated admin endpoints:
- `GET /admin-api/install/status`
- `POST /admin-api/install`
- `POST /admin-api/auth/login`
- `GET /admin-api/auth/me`
- `GET /admin-api/auth/public-marker`
- `POST /admin-api/auth/logout`
- `GET /admin-api/dashboard`
- `GET /admin-api/articles`
- `GET /admin-api/articles/{article_id}`
- `POST /admin-api/articles`
- `PUT /admin-api/articles/{article_id}`
- `DELETE /admin-api/articles/{article_id}`
- `POST /admin-api/dailies`
- `GET /admin-api/dailies/{daily_id}`
- `PUT /admin-api/dailies/{daily_id}`
- `DELETE /admin-api/dailies/{daily_id}`
- `POST /admin-api/albums`
- `PUT /admin-api/albums/{album_id}`
- `DELETE /admin-api/albums/{album_id}`
- `GET /admin-api/pages`
- `GET /admin-api/pages/{page_id}`
- `POST /admin-api/pages`
- `PUT /admin-api/pages/{page_id}`
- `DELETE /admin-api/pages/{page_id}`
- `GET /admin-api/projects`
- `POST /admin-api/projects`
- `PUT /admin-api/projects/{project_id}`
- `DELETE /admin-api/projects/{project_id}`
- `GET /admin-api/comments`
- `POST /admin-api/comments`
- `PUT /admin-api/comments/{comment_id}`
- `DELETE /admin-api/comments/{comment_id}`
- `GET /admin-api/friends`
- `POST /admin-api/friends`
- `PUT /admin-api/friends/{friend_id}`
- `DELETE /admin-api/friends/{friend_id}`
- `GET /admin-api/friend-applies`
- `PUT /admin-api/friend-applies/{apply_id}/status`
- `GET /admin-api/settings`
- `PUT /admin-api/settings`
- `PUT /admin-api/settings/account`
- `GET /admin-api/media/library`
- `POST /admin-api/media/folders`
- `PUT /admin-api/media/folders/{folder_id}`
- `DELETE /admin-api/media/folders/{folder_id}`
- `GET /admin-api/media/folders/{folder_id}/images`
- `POST /admin-api/media/images/upload`
- `POST /admin-api/media/images/move`
- `DELETE /admin-api/media/images/{image_id}`
- `POST /admin-api/storage/upload`
- `GET /admin-api/backups`
- `POST /admin-api/backups`
- `POST /admin-api/backups/upload-restore`
- `GET /admin-api/backups/{filename}/download`
- `DELETE /admin-api/backups/{filename}`
- `POST /admin-api/backups/{filename}/restore`
- `POST /admin-api/settings/mail/test`
- `GET /admin-api/mail-logs`

## Run

```bash
source "$HOME/.cargo/env"
cd backend-rust
cargo run
```

The server uses `.env` in repository root and expects PostgreSQL to be reachable.

## Verify

```bash
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
```

The repository-level `scripts/backend-integration.sh` performs destructive schema reset only for database URLs containing `test` and covers PostgreSQL/Redis migrations, auth, RBAC, content lifecycle, privacy, jobs, backup restore, audit, and metrics.

Local external-service mocks are defined in `../docker-compose.mock.yml` (Mailpit, MinIO, and an OpenAI/Anthropic-compatible AI mock). Performance fixtures are loaded with `../scripts/load-performance-fixture.sh small|medium|large|clean`; the script refuses database URLs that do not contain `test`.

## Mirror (CN)

For users in Mainland China:

- workspace-level Cargo mirror is preconfigured at `../.cargo/config.toml` (`mirrors.aliyun.com`, sparse index)
- if `rustup` install/update is still slow, set:

```bash
export RUSTUP_DIST_SERVER="https://mirrors.aliyun.com/rustup"
export RUSTUP_UPDATE_ROOT="https://mirrors.aliyun.com/rustup/rustup"
```
# Database migrations

Run versioned SQLx migrations before starting the API:

```bash
cargo run --locked -- migrate
```

Critical PostgreSQL contracts are compile-checked behind `sqlx-checked`. After applying migrations to a test database, run:

```bash
DATABASE_URL=postgresql://... cargo check --locked --features sqlx-checked
```

The checked metadata in `.sqlx/` also allows deterministic offline CI checks with `SQLX_OFFLINE=true`.

The production container runs this command before launching the server. Normal API startup only checks migration status and does not modify the schema.
