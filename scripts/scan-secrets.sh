#!/bin/sh
set -eu

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root_dir"

tracked_sensitive=$(git ls-files | grep -E '(^|/)(\.env($|\.)|storage/|backups/|logs?/)|\.(pem|key|p12|pfx|jks|keystore)$' || true)
tracked_sensitive=$(printf '%s\n' "$tracked_sensitive" | grep -v '^\.env\.example$' || true)
if [ -n "$tracked_sensitive" ]; then
  printf '%s\n' "Tracked sensitive/runtime files found:" "$tracked_sensitive" >&2
  exit 1
fi

pattern='(-----BEGIN (RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----|AKIA[0-9A-Z]{16}|xox[baprs]-[0-9A-Za-z-]{10,}|gh[pousr]_[0-9A-Za-z]{30,}|sk-[0-9A-Za-z]{20,})'
matches=$(git grep -nE "$pattern" -- ':!OPTI.md' ':!scripts/scan-secrets.sh' || true)
if [ -n "$matches" ]; then
  printf '%s\n' "Potential active credentials found:" "$matches" >&2
  exit 1
fi

if [ "${1:-}" = "--history" ]; then
  history_matches=$(git rev-list --all | while IFS= read -r revision; do
    git grep -IlE "$pattern" "$revision" -- \
      ':!OPTI.md' \
      ':!scripts/scan-secrets.sh' \
      ':!venv/**' \
      ':!**/node_modules/**' \
      ':!**/vendor/**' || true
  done | sort -u)
  if [ -n "$history_matches" ]; then
    printf '%s\n' "Potential credentials found in Git history:" "$history_matches" >&2
    exit 1
  fi
fi

printf '%s\n' "Secret scan passed"
