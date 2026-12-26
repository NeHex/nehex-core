#!/bin/sh
set -eu

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
backend_dir="$root_dir/backend-rust"
base_url="http://127.0.0.1:${INTEGRATION_APP_PORT:-17878}"
database_url=${INTEGRATION_DATABASE_URL:-postgresql://postgres:postgres@127.0.0.1:55432/nehex_test}
redis_url=${INTEGRATION_REDIS_URL:-redis://127.0.0.1:56379/0}
psql_database_url=${PSQL_DATABASE_URL:-$database_url}
redis_cli_url=${REDIS_CLI_URL:-$redis_url}
admin_account=${INTEGRATION_ADMIN_ACCOUNT:-integration-admin}
admin_password=${INTEGRATION_ADMIN_PASSWORD:-Integration-Password-42!}
client_id=nehex-vuetify-admin
metrics_token=integration-metrics-token-0123456789
psql_cmd=${PSQL_CMD:-psql}
redis_cli_cmd=${REDIS_CLI_CMD:-redis-cli}

case "$database_url" in
  *test*) ;;
  *)
    printf '%s\n' "Refusing to reset a database URL that does not contain 'test': $database_url" >&2
    exit 1
    ;;
esac

for command_name in curl jq python3; do
  if ! command -v "$command_name" >/dev/null 2>&1; then
    printf '%s\n' "Missing required command: $command_name" >&2
    exit 1
  fi
done
if ! command -v "${psql_cmd%% *}" >/dev/null 2>&1; then
  printf '%s\n' "Missing PostgreSQL client command: $psql_cmd" >&2
  exit 1
fi
if ! command -v "${redis_cli_cmd%% *}" >/dev/null 2>&1; then
  printf '%s\n' "Missing Redis client command: $redis_cli_cmd" >&2
  exit 1
fi

tmp_dir=$(mktemp -d)
cookie_jar="$tmp_dir/cookies.txt"
viewer_cookie_jar="$tmp_dir/viewer-cookies.txt"
editor_cookie_jar="$tmp_dir/editor-cookies.txt"
operator_cookie_jar="$tmp_dir/operator-cookies.txt"
response_body="$tmp_dir/response.json"
backend_log="$tmp_dir/backend.log"
response_headers="$tmp_dir/response.headers"
created_backups="$tmp_dir/backups.txt"
created_dist=0
backend_pid=

cleanup() {
  if [ -n "$backend_pid" ]; then
    kill "$backend_pid" 2>/dev/null || true
    wait "$backend_pid" 2>/dev/null || true
  fi
  if [ -f "$created_backups" ]; then
    while IFS= read -r filename; do
      case "$filename" in
        nehex-backup-*.tar.gz)
          rm -f "$root_dir/backups/$filename" "$root_dir/backups/$filename.sha256"
          ;;
      esac
    done < "$created_backups"
  fi
  if [ "$created_dist" -eq 1 ]; then
    rm -f "$root_dir/app/nehex-admin/dist/index.html"
    rmdir "$root_dir/app/nehex-admin/dist" 2>/dev/null || true
  fi
  rm -rf "$tmp_dir"
}
trap cleanup EXIT INT TERM

if [ ! -f "$root_dir/app/nehex-admin/dist/index.html" ]; then
  mkdir -p "$root_dir/app/nehex-admin/dist"
  printf '%s\n' '<!doctype html><title>integration</title>' > "$root_dir/app/nehex-admin/dist/index.html"
  created_dist=1
fi

sh -c "$psql_cmd \"\$1\" -v ON_ERROR_STOP=1 -c 'DROP SCHEMA public CASCADE; CREATE SCHEMA public;'" sh "$psql_database_url" >/dev/null
sh -c "$redis_cli_cmd -u \"\$1\" FLUSHDB" sh "$redis_cli_url" >/dev/null

# Finish cold builds, migrations and SQL validation before timing server readiness.
(
  cd "$backend_dir"
  APP_ENV=test \
  APP_PORT=${INTEGRATION_APP_PORT:-17878} \
  DB_URL="$database_url" \
  REDIS_ENABLED=true \
  REDIS_URL="$redis_url" \
  ADMIN_API_SECRET=integration-admin-secret-0123456789abcdef \
  ADMIN_API_CLIENT_ID="$client_id" \
  ADMIN_MANAGER_BUILD_ON_STARTUP=false \
  METRICS_BEARER_TOKEN="$metrics_token" \
  cargo run --locked -- migrate
  DATABASE_URL="$database_url" cargo check --locked --features sqlx-checked
)

(
  cd "$backend_dir"
  exec env APP_ENV=test \
  APP_PORT=${INTEGRATION_APP_PORT:-17878} \
  DB_URL="$database_url" \
  REDIS_ENABLED=true \
  REDIS_URL="$redis_url" \
  ADMIN_API_SECRET=integration-admin-secret-0123456789abcdef \
  ADMIN_API_CLIENT_ID="$client_id" \
  ADMIN_MANAGER_BUILD_ON_STARTUP=false \
  METRICS_BEARER_TOKEN="$metrics_token" \
  cargo run --locked
) >"$backend_log" 2>&1 &
backend_pid=$!

ready=0
attempt=0
while [ "$attempt" -lt 90 ]; do
  if curl -fsS "$base_url/health/ready" >/dev/null 2>&1; then
    ready=1
    break
  fi
  if ! kill -0 "$backend_pid" 2>/dev/null; then
    printf '%s\n' "Backend stopped before becoming ready:" >&2
    tail -n 100 "$backend_log" >&2
    exit 1
  fi
  attempt=$((attempt + 1))
  sleep 1
done
if [ "$ready" -ne 1 ]; then
  printf '%s\n' "Backend did not become ready:" >&2
  tail -n 100 "$backend_log" >&2
  exit 1
fi

request_status() {
  curl -sS -o "$response_body" -w '%{http_code}' "$@"
}

admin_status() {
  request_status \
    -b "$cookie_jar" \
    -H "X-NeHex-Admin-Client: $client_id" \
    -H "Origin: $base_url" \
    "$@"
}

role_status() {
  role_cookie_jar=$1
  shift
  request_status \
    -b "$role_cookie_jar" \
    -H "X-NeHex-Admin-Client: $client_id" \
    -H "Origin: $base_url" \
    "$@"
}

wait_for_job_status() {
  job_id=$1
  expected_status=$2
  job_attempt=0
  while [ "$job_attempt" -lt 60 ]; do
    status=$(admin_status "$base_url/admin-api/jobs/$job_id")
    [ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
    current_status=$(jq -r '.data.status' "$response_body")
    if [ "$current_status" = "$expected_status" ]; then
      return
    fi
    if [ "$current_status" = failed ] || [ "$current_status" = cancelled ]; then
      cat "$response_body" >&2
      exit 1
    fi
    job_attempt=$((job_attempt + 1))
    sleep 1
  done
  printf '%s\n' "Background job $job_id did not reach $expected_status" >&2
  cat "$response_body" >&2
  exit 1
}

status=$(request_status \
  -H 'Content-Type: application/json' \
  -d "{\"admin\":{\"account\":\"$admin_account\",\"password\":\"$admin_password\",\"confirm_password\":\"$admin_password\",\"admin_manager_web\":\"/nehex-admin\"},\"nehex\":{\"site_title\":\"Integration Test\",\"article_classes\":[{\"value\":\"default\",\"label\":\"Default\"}]},\"site\":{}}" \
  "$base_url/admin-api/install")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(curl -sS -D "$response_headers" -o "$response_body" -w '%{http_code}' \
  -H 'Accept-Language: en-US,en;q=0.9' \
  -H "X-NeHex-Admin-Client: $client_id" \
  "$base_url/admin-api/auth/me")
[ "$status" = 401 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.message' "$response_body")" = "Missing admin token" ] || { cat "$response_body" >&2; exit 1; }
tr -d '\r' < "$response_headers" | grep -qi '^content-language: en$'

status=$(curl -sS -D "$response_headers" -o "$response_body" -w '%{http_code}' \
  -H "X-NeHex-Admin-Client: $client_id" \
  "$base_url/admin-api/auth/me")
[ "$status" = 401 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.message' "$response_body")" = "缺少管理员令牌" ] || { cat "$response_body" >&2; exit 1; }
tr -d '\r' < "$response_headers" | grep -qi '^content-language: zh-CN$'

failure=1
while [ "$failure" -le 5 ]; do
  status=$(request_status \
    -H 'Content-Type: application/json' \
    -d "{\"account\":\"$admin_account\",\"password\":\"wrong-password\"}" \
    "$base_url/admin-api/auth/login")
  [ "$status" = 401 ] || { cat "$response_body" >&2; exit 1; }
  failure=$((failure + 1))
done
status=$(request_status \
  -H 'Content-Type: application/json' \
  -d "{\"account\":\"$admin_account\",\"password\":\"wrong-password\"}" \
  "$base_url/admin-api/auth/login")
[ "$status" = 429 ] || { cat "$response_body" >&2; exit 1; }
sh -c "$redis_cli_cmd -u \"\$1\" FLUSHDB" sh "$redis_cli_url" >/dev/null

status=$(request_status \
  -c "$cookie_jar" \
  -H 'Content-Type: application/json' \
  -d "{\"account\":\"$admin_account\",\"password\":\"$admin_password\"}" \
  "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.token // empty' "$response_body")" = "" ] || exit 1

status=$(admin_status "$base_url/admin-api/auth/me")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.role' "$response_body")" = super_admin ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d '{"account":"integration-viewer","password":"Integration-Viewer-42!","role":"viewer"}' "$base_url/admin-api/admin-accounts")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.role' "$response_body")" = viewer ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d '{"account":"integration-editor","password":"Integration-Editor-42!","role":"editor"}' "$base_url/admin-api/admin-accounts")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d '{"account":"integration-operator","password":"Integration-Operator-42!","role":"operator"}' "$base_url/admin-api/admin-accounts")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X PUT -H 'Content-Type: application/json' -d '{"items":[{"setting_key":"mail_smtp_password","setting_type":"string","setting_content":"integration-secret"}]}' "$base_url/admin-api/settings")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status -c "$viewer_cookie_jar" -H 'Content-Type: application/json' -d '{"account":"integration-viewer","password":"Integration-Viewer-42!"}' "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.role' "$response_body")" = viewer ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$viewer_cookie_jar" "$base_url/admin-api/articles")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$viewer_cookie_jar" -H 'Content-Type: application/json' -d '{"title":"forbidden"}' "$base_url/admin-api/articles")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$viewer_cookie_jar" "$base_url/admin-api/admin-accounts")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$viewer_cookie_jar" -X POST "$base_url/admin-api/auth/logout")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status -c "$editor_cookie_jar" -H 'Content-Type: application/json' -d '{"account":"integration-editor","password":"Integration-Editor-42!"}' "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$editor_cookie_jar" "$base_url/admin-api/settings")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '[.data[] | select(.setting_key == "mail_smtp_password")] | length' "$response_body")" = 0 ] || { cat "$response_body" >&2; exit 1; }
editor_article_body='{"title":"Editor RBAC article","articleTopImage":null,"aiSummary":null,"class":"default","read":0,"like_count":0,"tag":"integration","top":0,"status":1,"content":"editor"}'
status=$(role_status "$editor_cookie_jar" -H 'Content-Type: application/json' -d "$editor_article_body" "$base_url/admin-api/articles")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
editor_article_id=$(jq -r '.data.id' "$response_body")
status=$(role_status "$editor_cookie_jar" -X DELETE "$base_url/admin-api/articles/$editor_article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$editor_cookie_jar" -X POST "$base_url/admin-api/backups")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$editor_cookie_jar" -H 'Content-Type: application/json' -d '{"file_name":"direct.png","content_type":"image/png","size_bytes":128}' "$base_url/admin-api/media/direct-upload")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$editor_cookie_jar" -X POST "$base_url/admin-api/auth/logout")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status -c "$operator_cookie_jar" -H 'Content-Type: application/json' -d '{"account":"integration-operator","password":"Integration-Operator-42!"}' "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$operator_cookie_jar" "$base_url/admin-api/backups")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$operator_cookie_jar" -X POST "$base_url/admin-api/backups")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$operator_cookie_jar" "$base_url/admin-api/settings")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '[.data[] | select(.setting_key == "mail_smtp_password")] | length' "$response_body")" = 0 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$operator_cookie_jar" -X POST "$base_url/admin-api/auth/logout")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

article_body='{"title":"Integration optimistic lock","articleTopImage":null,"aiSummary":null,"class":"default","read":0,"like_count":0,"tag":"integration","top":0,"status":1,"content":"initial"}'
status=$(admin_status -H 'Content-Type: application/json' -d '{"file_name":"direct.png","content_type":"image/png","size_bytes":128}' "$base_url/admin-api/media/direct-upload")
[ "$status" = 422 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status -H 'Content-Type: application/json' -d "$article_body" "$base_url/admin-api/articles")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
article_id=$(jq -r '.data.id' "$response_body")
article_version=$(jq -r '.data.version' "$response_body")

# Visitors interact after the editor has loaded the original version.
for action in read like; do
  status=$(request_status -X POST "$base_url/article/$article_id/$action")
  [ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
done
update_body=$(jq -cn --arg version "$article_version" --argjson article "$article_body" '$article | del(.read, .like_count) + {expected_version:$version,title:"Integration optimistic lock updated",content:"updated"}')
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$update_body" "$base_url/admin-api/articles/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
jq -e '.data.read == 1 and .data.like_count == 1 and .data.content == "updated"' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }
edited_version=$(jq -er '.data.version' "$response_body")
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$update_body" "$base_url/admin-api/articles/$article_id")
[ "$status" = 409 ] || { cat "$response_body" >&2; exit 1; }

counter_body=$(jq -cn --arg version "$edited_version" --argjson article "$update_body" '$article + {expected_version:$version,read:0,expected_read:0,like_count:2,expected_like_count:1}')
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$counter_body" "$base_url/admin-api/articles/$article_id")
[ "$status" = 409 ] || { cat "$response_body" >&2; exit 1; }
counter_body=$(printf '%s' "$counter_body" | jq -c '.expected_read = 1')
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$counter_body" "$base_url/admin-api/articles/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
jq -e '.data.read == 0 and .data.like_count == 2' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }

status=$(admin_status "$base_url/admin-api/content/article/$article_id/versions")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
initial_version_id=$(jq -r '[.data[] | select(.snapshot.title == "Integration optimistic lock")][0].id // empty' "$response_body")
[ -n "$initial_version_id" ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X PUT -H 'Content-Type: application/json' -d '{"scheduled_publish_at":"2099-01-01T00:00:00"}' "$base_url/admin-api/content/article/$article_id/schedule")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/article/$article_id")
[ "$status" = 404 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X PUT -H 'Content-Type: application/json' -d '{"published":true}' "$base_url/admin-api/content/article/$article_id/schedule")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/article/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X DELETE "$base_url/admin-api/articles/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/article/$article_id")
[ "$status" = 404 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status "$base_url/admin-api/content/trash?resource=article")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r --argjson id "$article_id" '[.data[] | select(.id == $id)] | length' "$response_body")" = 1 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X POST "$base_url/admin-api/content/article/$article_id/restore")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/article/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
jq -e '.data.read == 0 and .data.like_count == 2' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X POST "$base_url/admin-api/content/article/$article_id/versions/$initial_version_id/restore")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/article/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.title' "$response_body")" = "Integration optimistic lock" ] || { cat "$response_body" >&2; exit 1; }
jq -e '.data.read == 0 and .data.like_count == 2' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }

status=$(request_status "$base_url/api/sync/version")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
jq -e '.seq > 0 and .seq == .latest_seq and .seq == .versions.article' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }
sync_since=$(jq -r '.seq' "$response_body")

status=$(admin_status -H 'Content-Type: application/json' -d '{"title":"Integration album","class":"default"}' "$base_url/admin-api/albums")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
album_id=$(jq -er '.data.id' "$response_body")
album_time=$(jq -er '.data.update_time' "$response_body")
album_body=$(jq -c '{expected_version:.data.version,title:"Updated album",class:.data.class}' "$response_body")
status=$(request_status -X POST "$base_url/album/$album_id/like")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$album_body" "$base_url/admin-api/albums/$album_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
jq -e --arg before "$album_time" '.data.like_count == 1 and .data.update_time > $before and .data.title == "Updated album"' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }
status=$(admin_status -X PUT -H 'Content-Type: application/json' -d "$album_body" "$base_url/admin-api/albums/$album_id")
[ "$status" = 409 ] || { cat "$response_body" >&2; exit 1; }

# Resume exactly as Rei does, using the last delivered event's sequence.
for action in create update; do
  status=$(request_status "$base_url/api/sync/changes?since=$sync_since&limit=1")
  [ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
  jq -e --arg action "$action" --arg id "$album_id" --argjson since "$sync_since" '
    (.changes | length) == 1 and .changes[0].resource == "album" and .changes[0].ids == [$id]
    and .changes[0].action == $action and .changes[0].seq > $since
    and .has_more == ($action == "create") and .has_more == (.changes[0].seq < .latest_seq)
  ' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }
  sync_since=$(jq -r '.changes[0].seq' "$response_body")
done

status=$(admin_status "$base_url/admin-api/articles?page=1&size=20")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.pagination.size' "$response_body")" = 20 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.pagination.page_size' "$response_body")" = 20 ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status "$base_url/api/v1/article/$article_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.title' "$response_body")" = "Integration optimistic lock" ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status "$base_url/openapi.json")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.openapi' "$response_body")" = "3.1.0" ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.paths["/admin-api/privacy/export"].get.summary // empty' "$response_body")" != "" ] || { cat "$response_body" >&2; exit 1; }

privacy_email='privacy-integration@example.com'
privacy_comment=$(jq -cn --arg email "$privacy_email" --argjson target_id "$article_id" '{parent_id:0,target_type:"article",target_id:$target_id,content:"privacy export test",nickname:"Privacy User",email:$email,website:"https://example.com",status:1}')
status=$(admin_status -H 'Content-Type: application/json' -d "$privacy_comment" "$base_url/admin-api/comments")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }

mail_job_found=0
job_attempt=0
while [ "$job_attempt" -lt 20 ]; do
  status=$(admin_status "$base_url/admin-api/jobs?status=succeeded")
  [ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
  if [ "$(jq -r '[.data[] | select(.job_type == "mail.comment_notification")] | length' "$response_body")" -gt 0 ]; then
    mail_job_found=1
    break
  fi
  job_attempt=$((job_attempt + 1))
  sleep 1
done
[ "$mail_job_found" = 1 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status "$base_url/admin-api/privacy/export?email=$privacy_email")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.comments | length' "$response_body")" = 1 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status -c "$operator_cookie_jar" -H 'Content-Type: application/json' -d '{"account":"integration-operator","password":"Integration-Operator-42!"}' "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(role_status "$operator_cookie_jar" "$base_url/admin-api/privacy/export?email=$privacy_email")
[ "$status" = 403 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d '{"comment_pii_days":1,"friend_apply_pii_days":1,"mail_log_days":1,"dry_run":true}' "$base_url/admin-api/privacy/retention")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.dry_run' "$response_body")" = true ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d "{\"email\":\"$privacy_email\",\"confirm\":true}" "$base_url/admin-api/privacy/anonymize")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.comments' "$response_body")" = 1 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status "$base_url/admin-api/privacy/export?email=$privacy_email")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.comments | length' "$response_body")" = 0 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -H 'Content-Type: application/json' -d '{"article_content":"integration job"}' "$base_url/admin-api/ai/article-summary/jobs")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
ai_job_id=$(jq -r '.data.id' "$response_body")
wait_for_job_status "$ai_job_id" failed
[ "$(jq -r '.data.error_message' "$response_body")" = "AI 功能未启用" ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.attempt_count' "$response_body")" = 1 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.max_attempts' "$response_body")" = 3 ] || { cat "$response_body" >&2; exit 1; }

cancel_job_id=11111111-1111-4111-8111-111111111111
sh -c "$psql_cmd \"\$1\" -v ON_ERROR_STOP=1 -c \"INSERT INTO background_job (id, job_type, requested_by) VALUES ('$cancel_job_id', 'integration.cancel', '$admin_account')\"" sh "$psql_database_url" >/dev/null
status=$(admin_status -X DELETE "$base_url/admin-api/jobs/$cancel_job_id")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data.status' "$response_body")" = cancelled ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status -X DELETE "$base_url/admin-api/jobs/$cancel_job_id")
[ "$status" = 409 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status -X POST "$base_url/admin-api/backups/jobs")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
backup_job_id=$(jq -r '.data.id' "$response_body")
wait_for_job_status "$backup_job_id" succeeded
async_backup_filename=$(jq -r '.data.result.filename' "$response_body")
async_backup_sha=$(jq -r '.data.result.sha256' "$response_body")
printf '%s\n' "$async_backup_filename" >> "$created_backups"
[ -f "$root_dir/backups/$async_backup_filename" ] || exit 1
[ -f "$root_dir/backups/$async_backup_filename.sha256" ] || exit 1
actual_async_sha=$(if command -v sha256sum >/dev/null 2>&1; then sha256sum "$root_dir/backups/$async_backup_filename" | awk '{print $1}'; else shasum -a 256 "$root_dir/backups/$async_backup_filename" | awk '{print $1}'; fi)
[ "$actual_async_sha" = "$async_backup_sha" ] || exit 1

status=$(admin_status -X POST "$base_url/admin-api/backups")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
backup_filename=$(jq -r '.data.filename' "$response_body")
backup_sha=$(jq -r '.data.sha256' "$response_body")
printf '%s\n' "$backup_filename" >> "$created_backups"
[ -f "$root_dir/backups/$backup_filename" ] || exit 1
[ -f "$root_dir/backups/$backup_filename.sha256" ] || exit 1
actual_sha=$(if command -v sha256sum >/dev/null 2>&1; then sha256sum "$root_dir/backups/$backup_filename" | awk '{print $1}'; else shasum -a 256 "$root_dir/backups/$backup_filename" | awk '{print $1}'; fi)
[ "$actual_sha" = "$backup_sha" ] || exit 1

status=$(admin_status -H 'Content-Type: application/json' -d '{"title":"After snapshot","class":"default"}' "$base_url/admin-api/albums")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
after_snapshot_id=$(jq -er '.data.id' "$response_body")
status=$(request_status "$base_url/api/sync/version")
[ "$status" = 200 ] || exit 1
before_restore_seq=$(jq -er '.seq' "$response_body")

status=$(admin_status -H 'Content-Type: application/json' -d '{"confirm_overwrite":true}' "$base_url/admin-api/backups/$backup_filename/restore")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/album/$after_snapshot_id")
[ "$status" = 404 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status "$base_url/api/sync/changes?since=$before_restore_seq")
[ "$status" = 200 ] || exit 1
jq -e --argjson before "$before_restore_seq" '
  any(.changes[]; .seq > $before and .resource == "article" and .action == "restore")
' "$response_body" >/dev/null || { cat "$response_body" >&2; exit 1; }
status=$(admin_status "$base_url/admin-api/auth/me")
[ "$status" = 401 ] || { cat "$response_body" >&2; exit 1; }
status=$(request_status \
  -c "$cookie_jar" \
  -H 'Content-Type: application/json' \
  -d "{\"account\":\"$admin_account\",\"password\":\"$admin_password\"}" \
  "$base_url/admin-api/auth/login")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status "$base_url/admin-api/backups/restore-jobs")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.data[0].status' "$response_body")" = succeeded ] || { cat "$response_body" >&2; exit 1; }
safety_filename=$(jq -r '.data[0].safety_backup_filename // empty' "$response_body")
if [ -n "$safety_filename" ]; then
  printf '%s\n' "$safety_filename" >> "$created_backups"
fi

printf '%s' tamper >> "$root_dir/backups/$backup_filename"
status=$(admin_status -H 'Content-Type: application/json' -d '{"confirm_overwrite":true}' "$base_url/admin-api/backups/$backup_filename/restore")
[ "$status" = 422 ] || { cat "$response_body" >&2; exit 1; }

status=$(admin_status "$base_url/admin-api/audit-logs?page=1&page_size=20")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
[ "$(jq -r '.total' "$response_body")" -gt 0 ] || exit 1
[ "$(jq -r --arg account "$admin_account" '[.items[] | select(.resource == "/admin-api/auth/login" and .actor == $account)] | length' "$response_body")" -gt 0 ] || {
  printf '%s\n' "Successful login audit actor was not recorded" >&2
  cat "$response_body" >&2
  exit 1
}

PSQL_CMD="$psql_cmd" PSQL_DATABASE_URL="$psql_database_url" NEHEX_INTEGRATION_TEST=1 python3 "$root_dir/scripts/backend-security-regression.py" "$base_url" "$cookie_jar" "$article_id"

status=$(admin_status -X POST "$base_url/admin-api/auth/logout")
[ "$status" = 200 ] || { cat "$response_body" >&2; exit 1; }
status=$(admin_status "$base_url/admin-api/auth/me")
[ "$status" = 401 ] || { cat "$response_body" >&2; exit 1; }

status=$(request_status -H "Authorization: Bearer $metrics_token" "$base_url/metrics")
[ "$status" = 200 ] || exit 1
grep -q '^nehex_http_requests_total ' "$response_body"

printf '%s\n' "Backend integration test passed"
