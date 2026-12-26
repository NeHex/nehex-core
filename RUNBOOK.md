# NeHex Core Runbook

## Production Preconditions

- Inject `ADMIN_API_SECRET`, `DB_PASSWORD`, and `METRICS_BEARER_TOKEN` from a secret manager.
- Set `TRUST_PROXY_HEADERS=true` only when every request passes through a trusted reverse proxy.
- Keep `ADMIN_DEVELOPER_CLI_ENABLED=false` unless an incident requires it. If enabled, set explicit `ADMIN_DEVELOPER_CLI_ALLOWED_ACCOUNTS`; wildcards are rejected in production.
- Mount writable storage only at `/app/storage` and `/app/backups`. The application runs as UID/GID `10001`.

## Upgrade

1. Run `./scripts/scan-secrets.sh` and CI.
2. Create and download a backup. Verify the displayed SHA-256.
3. Build the immutable image and record its digest.
4. Run `backend-rust migrate` once before switching traffic. Migrations use SQLx checksums and PostgreSQL locks.
5. Deploy the new image and wait for `/health/ready`.
6. Check `/metrics` with the metrics bearer token and confirm 5xx, DB pool, Redis fallback, WebSocket, and backup counters are normal.

### Upgrading to 1.3.2

- Run migration `202612270001` before starting the new binary. The Docker image runs it automatically. Deploy the bundled admin UI together with the API. Save any open drafts before upgrading and reload existing editor tabs afterwards.
- Treat article, album and comment `version` values as opaque strings. Send the version loaded by the editor as `expected_version`. Visitor interactions leave the edit version unchanged. A stale edit returns HTTP 409.
- Omit unchanged `read` and `like_count` fields on update. For a deliberate counter correction, send the new number and its original value in `expected_read` or `expected_like_count`. A mismatch returns HTTP 409. Restoring an individual content version preserves current counters.
- Public comments return `null` for `email` and `ip`. Themes can use `avatar_url` for the Gravatar image. In comment and friend updates, omit optional contact, description or icon fields to preserve them, or send `null` to clear them.
- Both `seq` and `latest_seq` identify the current sync cursor on `/api/sync/version`. When `/api/sync/changes` returns `has_more`, continue with the last delivered event's `seq` as `since`. A backup restore advances the cursor and emits resource refresh events.

## Authentication And Read Permissions

- Management authentication accepts only signed `type=admin_session` tokens with the configured client ID, a valid expiry, a non-empty account/JTI, and current revocation/account state. `admin_public_marker` is only for public author identification; it cannot be used as a management Bearer token or session cookie.
- Upgrading from untyped sessions requires every administrator to log in again. Drain old backend instances before switching traffic; an old instance still implements the old token validation. No new database migration is needed for this fix.
- Public `GET /comment` and `GET /api/v1/comment` accept an omitted `status` or `status=1` only. Other values return 422 before cache/database access; the repository query also fixes `status=1`. Use the authenticated management comments API for moderation.
- Management GET and HEAD use the same explicit read allowlist. New endpoints must be classified rather than inheriting read access automatically.

| Read resource | Allowed roles |
| --- | --- |
| Existing content, dashboard, media browsing, public site-owner data | All defined administrator roles |
| Settings | All defined roles; non-super administrators never receive password, secret, access-key, API-key or token settings |
| Job list/detail | Existing owner checks remain; operators and super administrators can inspect all jobs |
| Backup metadata / restore history, mail logs, audit logs | `operator`, `super_admin` |
| Backup archive download, administrator accounts, privacy export, developer logs | `super_admin` only |

Existing role-specific write permissions remain unchanged. Backup archives include settings/credentials and must not be treated as ordinary read-only content. Mail logs include recipient addresses and message bodies, so they are restricted to operational roles.

## Rollback

- Application rollback: deploy the previous image digest. Migrations must remain backward compatible during a rolling deployment.
- Data rollback: use the admin restore workflow. It creates a safety backup first, takes a cross-instance advisory lock, verifies SHA-256, records a persistent restore job, restores database rows in a transaction, and atomically replaces local storage.
- Do not manually delete rows from `audit_log`; database triggers enforce append-only behavior.

## Backup Recovery Drill

1. Copy a backup and its `.sha256` sidecar to an isolated environment.
2. Start isolated PostgreSQL and Redis services.
3. Run migrations, upload the backup, and restore it.
4. Verify `/health/ready`, representative articles/comments/media, and the latest `backup_restore_job` status.
5. Record restore duration and recovery point. Repeat at least monthly.

## Secret Rotation

- Rotate a credential immediately if it was ever committed, logged, included in a backup shared outside the trusted environment, or exposed in a Docker layer.
- `ADMIN_API_SECRET`: rotate during a maintenance window; all existing sessions become invalid.
- Database/Redis/object-storage/SMTP credentials: rotate provider-side first, update the secret manager, then restart instances.
- To purge historical files, use `git filter-repo` in a coordinated repository rewrite. Rotation is mandatory even after history cleanup.

## Alerts

- `/health/ready` unavailable for 2 minutes.
- 5xx rate above 2% for 5 minutes or request P95 above 1 second.
- DB pool idle connections reach zero for 5 minutes; slow query warnings exceed baseline.
- `nehex_cache_redis_fallbacks_total` increases continuously or Redis healthcheck fails.
- Login failure rate spikes, backup failures increase, or no successful backup exists within 24 hours.
- WebSocket connections approach 80% of `WEBSOCKET_MAX_CONNECTIONS`.
- Disk usage for database, `/app/storage`, or `/app/backups` exceeds 80%.

## Query Baseline

- Run `psql "$DB_URL" -f scripts/explain-baseline.sql` against a production-shaped staging database after schema or index changes.
- Store the output with the release artifact and compare scan type, estimated rows, cost, and selected indexes. The script uses a read-only transaction and does not execute `ANALYZE`.
- The 2026-07-22 large baseline used 100,000 articles and 2,000,000 comments. Expected plans include `idx_article_public_order` for the public article list and `idx_comment_target_status_time` for target comments; observed execution times were approximately 0.14 ms and 0.27 ms on the local isolated database.
- Migration files are embedded at compile time. `backend-rust/build.rs` tracks the `migrations` directory; after adding a migration, verify `backend-rust migrate` reports the new version before deployment.

## Local Mocks And Performance Data

- Start local SMTP, S3-compatible, and AI mocks with `docker compose -f docker-compose.mock.yml up -d`.
- Mailpit: SMTP `127.0.0.1:11025`, UI `http://127.0.0.1:18025`.
- MinIO: API `http://127.0.0.1:19000`, bucket `nehex-test`, access key `nehex-test-access`, secret `nehex-test-secret-0123456789`.
- Direct-upload acceptance: configure the admin storage provider as `s3` with endpoint `http://127.0.0.1:19000` and region `us-east-1`; create a direct upload, PUT the exact declared content length/type to the signed URL, enqueue completion, and wait for the job to succeed. Verify the staging key is absent, the private object returns 403 without a signature, `/storage/object/{key}` redirects to a readable signed URL, and deleting the media row removes the final object.
- AI mock: base URL `http://127.0.0.1:18080/v1`, API key may be any non-empty test value, model may be `mock-model`. Include `[mock:fail]` in the prompt to receive HTTP 503.
- Kuma mock: health/test URL `http://127.0.0.1:18080/kuma`; movie lookups use the same base and return deterministic provider-keyed data.
- Load performance data only into a database URL containing `test`: `PERFORMANCE_DATABASE_URL=... ./scripts/load-performance-fixture.sh small|medium|large`. Use `clean` to remove fixture rows.

## Security Regression Tests

- `./scripts/backend-integration.sh` includes `scripts/backend-security-regression.py` (Python 3.9+ standard library). It exercises real HTTP Cookie/Bearer rejection, legacy/v1 comment visibility with warm caches, all five limited roles including HEAD requests, and an ephemeral loopback SMTP server.
- Mail acceptance checks cover independent new-comment/reply retries, temporary failure recovery, retry exhaustion, permanent rejection, invalid configuration, and mail/job status consistency. No mail is delivered to external SMTP providers.
- Run only against newly created disposable PostgreSQL and Redis instances: the integration harness resets the public schema and flushes Redis. Never point it at existing project or production services.

## Incident Diagnostics

- Use the response `x-request-id` to search structured JSON logs and `audit_log.request_id`.
- Never log or paste `Authorization`, Cookie, passwords, uploaded content, SMTP credentials, database URLs, or object-storage secrets.
- Disable developer CLI first when investigating unexpected management actions.

## Background Jobs

- Inspect jobs through `GET /admin-api/jobs`; filter with `status=queued|running|succeeded|failed|cancelled`.
- Cancel an active job with `DELETE /admin-api/jobs/{job_id}`. A cancelled row is terminal and cannot be overwritten by a late task result.
- AI, comment mail, backups, and direct-upload image processing use persistent jobs. AI, comment mail and direct-upload processing use bounded exponential retry for retryable internal/provider failures; active dedupe keys prevent duplicate work. Backup creation remains single-attempt: inspect its side effects before resubmitting.
- Comment notification mail creates a separate `mail.comment_notification` job for each notice type (`new_comment` and, when applicable, `reply`), with an active dedupe key per comment/type. Each job has at most 3 attempts, with 1-second and 2-second retry delays. Failure of one notice never retries another notice already accepted by SMTP.
- SMTP temporary/provider or connection failures propagate to the job and retry. Permanent SMTP rejections, invalid sender/recipient/configuration and TLS configuration failures are terminal; exhausted retries are `failed`, not `succeeded`. Each SMTP attempt is recorded in `mail_log` on a best-effort basis. Failure to persist a log after SMTP acceptance does not retry the delivery.
- Successful mail job results contain `comment_id`, `notification` and `sent`. Disabled notifications or replies without an eligible parent/recipient complete with `sent=false`; this does not claim an email was sent.
- On restart, unfinished in-memory jobs are marked failed with an interruption message. Submit them again after verifying the external side effect did not already complete. SMTP does not guarantee exactly-once delivery if a connection is lost after the provider accepts a message; verify provider receipts before manual resubmission.

## API Compatibility

- New public integrations should use `/api/v1/*`. Legacy root paths remain available for existing clients.
- Breaking public API changes require a new versioned prefix. Additive fields may be introduced within v1.
- Error responses use `code`, `message`, `details`, and `request_id`. Pagination exposes `page_size`; `size` remains a compatibility alias.
- Send `Accept-Language: zh-CN` or `Accept-Language: en`. Responses include `Content-Language`; `site_language` controls built-in mail template defaults.
