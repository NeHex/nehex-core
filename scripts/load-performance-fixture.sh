#!/bin/sh
set -eu

fixture=${1:-small}
database_url=${PERFORMANCE_DATABASE_URL:-}
psql_cmd=${PSQL_CMD:-psql}
root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

case "$fixture" in
  small|medium|large|clean) ;;
  *)
    printf '%s\n' "Usage: $0 [small|medium|large|clean]" >&2
    exit 2
    ;;
esac

case "$database_url" in
  *test*) ;;
  *)
    printf '%s\n' "PERFORMANCE_DATABASE_URL must contain 'test'" >&2
    exit 1
    ;;
esac

sh -c "$psql_cmd \"\$1\" -v fixture=\"\$2\"" sh \
  "$database_url" "$fixture" < "$root_dir/scripts/performance-fixture.sql"
