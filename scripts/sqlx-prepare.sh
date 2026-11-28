#!/usr/bin/env bash
# Regenerates or checks the committed SQLx offline metadata (.sqlx/) without
# installing sqlx-cli: the query macros write metadata to SQLX_OFFLINE_DIR when
# they compile against a live database.
#
#   DATABASE_URL=postgres://... scripts/sqlx-prepare.sh          # rewrite .sqlx/
#   DATABASE_URL=postgres://... scripts/sqlx-prepare.sh --check  # fail if stale
#
# The database must have all migrations applied (any #[sqlx::test] run or
# unfolding_adapters::db::migrate does this).
set -euo pipefail

: "${DATABASE_URL:?set DATABASE_URL to a migrated PostgreSQL database}"
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Force the macros to expand again so every query writes its metadata.
cargo clean -p unfolding-adapters --quiet
SQLX_OFFLINE=false SQLX_OFFLINE_DIR="$out" cargo check --workspace --all-targets --locked --quiet

if ! ls "$out"/*.json >/dev/null 2>&1; then
  echo "error: no SQLx query metadata was generated; check DATABASE_URL and the build output" >&2
  exit 1
fi

if [[ "${1:-}" == --check ]]; then
  if ! diff -r "$out" .sqlx >/dev/null 2>&1; then
    echo "error: .sqlx/ is stale. Fix: DATABASE_URL=... scripts/sqlx-prepare.sh and commit .sqlx/" >&2
    diff -r "$out" .sqlx | head -n 20 >&2 || true
    exit 1
  fi
  echo "sqlx metadata up to date"
else
  rm -rf .sqlx
  mkdir -p .sqlx
  cp "$out"/*.json .sqlx/
  echo "wrote $(ls .sqlx | wc -l | tr -d ' ') query file(s) to .sqlx/"
fi
