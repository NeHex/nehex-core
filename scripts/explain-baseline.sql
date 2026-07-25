\set ON_ERROR_STOP on
SET statement_timeout = '15s';
SET lock_timeout = '5s';
SET TRANSACTION READ ONLY;

EXPLAIN (COSTS, VERBOSE, SETTINGS)
SELECT id, title, class, status, create_time, "lastEditTime"
FROM article
WHERE status = 1
  AND deleted_at IS NULL
  AND (scheduled_publish_at IS NULL OR scheduled_publish_at <= CURRENT_TIMESTAMP)
ORDER BY top DESC, "lastEditTime" DESC, id DESC
LIMIT 20;

EXPLAIN (COSTS, VERBOSE, SETTINGS)
SELECT id, parent_id, target_type, target_id, status, create_time
FROM comment
WHERE target_type = 'article' AND target_id = 1 AND status = 1
ORDER BY create_time ASC, id ASC
LIMIT 200;

EXPLAIN (COSTS, VERBOSE, SETTINGS)
SELECT id, title, daily_type, create_time
FROM daily
ORDER BY create_time DESC, id DESC
LIMIT 50;

EXPLAIN (COSTS, VERBOSE, SETTINGS)
SELECT id, title, category, status, create_time
FROM friends
WHERE status = 'ok'
ORDER BY create_time DESC, id DESC
LIMIT 100;

EXPLAIN (COSTS, VERBOSE, SETTINGS)
SELECT seq, event_type, resource, action, ids, updated_at
FROM content_change_log
WHERE resource = 'article' AND seq > 0
ORDER BY seq ASC
LIMIT 500;

ROLLBACK;
