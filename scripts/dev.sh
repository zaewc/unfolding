#!/usr/bin/env bash
# Runs the API (127.0.0.1:3001) and the web app (127.0.0.1:3000) together for local development.
#
#   pnpm dev:all              migrate, then start api + web
#   pnpm dev:all --worker     also start the job worker
#   pnpm dev:all --check      only verify the setup, start nothing
#
# Variables come from the gitignored .env.local at the repository root (parsed here, at run
# time as KEY=VALUE data; this script never prints values). Names it needs: UNFOLDING_DATABASE_URL,
# UNFOLDING_GITHUB_CLIENT_ID, UNFOLDING_GITHUB_CLIENT_SECRET. DATABASE_URL defaults to
# UNFOLDING_DATABASE_URL (sqlx compile checks). PostgreSQL itself must already be running.
set -euo pipefail
cd "$(dirname "$0")/.."

worker=0 check=0
for arg in "$@"; do
  case "$arg" in
    --worker) worker=1 ;;
    --check) check=1 ;;
    *) echo "unknown option: $arg (use --worker or --check)" >&2; exit 2 ;;
  esac
done

# Read KEY=VALUE lines as data (nothing is executed, so spaces in values are fine). Quotes around a
# value are stripped; blank lines and # comments are skipped. Values are never printed.
load_env() {
  local line key value
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    line="${line#"${line%%[![:space:]]*}"}"
    case "$line" in ''|'#'*) continue ;; esac
    line="${line#export }"
    key="${line%%=*}"; value="${line#*=}"
    key="${key%"${key##*[![:space:]]}"}"
    [ "$key" != "$line" ] || continue
    [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || continue
    value="${value#"${value%%[![:space:]]*}"}"; value="${value%"${value##*[![:space:]]}"}"
    case "$value" in \"*\") value="${value:1:${#value}-2}" ;; \'*\') value="${value:1:${#value}-2}" ;; esac
    export "$key=$value"
  done < "$1"
}
if [ -f .env.local ]; then
  load_env .env.local
else
  echo "note: .env.local not found; using variables already exported in this shell" >&2
fi
export DATABASE_URL="${DATABASE_URL:-${UNFOLDING_DATABASE_URL:-}}"

# Both URLs must be real: a docs placeholder such as <user> is not a role and breaks sqlx at compile time.
for name in UNFOLDING_DATABASE_URL DATABASE_URL; do
  case "${!name:-}" in
    *'<'*|*'>'*) echo "$name still contains a <placeholder>; put your PostgreSQL role there (often your macOS user name)." >&2; exit 1 ;;
  esac
done
# The API refuses to start when only one of a pair is set (crates/app/src/config.rs). Report which one.
pair() {
  local a="$1" b="$2" hint="${3:- (neither is needed for local login)}"
  if [ -n "${!a+x}" ] && [ -z "${!b+x}" ]; then
    echo "$a is set but $b is not. Set both, or remove $a$hint." >&2; exit 1
  elif [ -z "${!a+x}" ] && [ -n "${!b+x}" ]; then
    echo "$b is set but $a is not. Set both, or remove $b$hint." >&2; exit 1
  fi
}
pair UNFOLDING_GITHUB_APP_ID UNFOLDING_GITHUB_ENVIRONMENT
# App id + private key path: both non-empty, or neither (empty counts as unset). Needed to connect repositories;
# plain GitHub login works without either, so remove both for that.
app_id="${UNFOLDING_GITHUB_APP_ID:-}" key_path="${UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH:-}"
if [ -n "$app_id" ] && [ -z "$key_path" ]; then
  echo "UNFOLDING_GITHUB_APP_ID is set but UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH is not (the api exits with \"Incomplete\"). Point it at the GitHub App's .pem file, or remove UNFOLDING_GITHUB_APP_ID and UNFOLDING_GITHUB_ENVIRONMENT for login-only use." >&2; exit 1
elif [ -z "$app_id" ] && [ -n "$key_path" ]; then
  echo "UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH is set but UNFOLDING_GITHUB_APP_ID is not. Set both, or remove the key path." >&2; exit 1
elif [ -n "$key_path" ] && [ ! -r "$key_path" ]; then
  echo "UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH points to a file that does not exist or is not readable." >&2; exit 1
fi

# The api encrypts stored credentials with a master key. For local development a throwaway key is
# created once in the gitignored .dev/ folder and reused; set both variables yourself to override.
if [ -z "${UNFOLDING_CREDENTIAL_KEYS+x}" ] && [ -z "${UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID+x}" ]; then
  if [ ! -s .dev/credential-key ]; then
    mkdir -p .dev && chmod 700 .dev
    ( umask 077; head -c 32 /dev/urandom | base64 > .dev/credential-key )
    echo "created a local development credential key in .dev/ (gitignored, not printed)"
  fi
  export UNFOLDING_CREDENTIAL_KEYS="dev=$(cat .dev/credential-key)"
  export UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID=dev
fi
pair UNFOLDING_CREDENTIAL_KEYS UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID " (the api needs both)"
# Compile from the committed .sqlx cache, as CI does, so building needs no database. Running still does.
export SQLX_OFFLINE=true

missing=()
for name in UNFOLDING_DATABASE_URL UNFOLDING_GITHUB_CLIENT_ID UNFOLDING_GITHUB_CLIENT_SECRET; do
  [ -n "${!name:-}" ] || missing+=("$name")
done
if [ "${#missing[@]}" -gt 0 ]; then
  echo "missing variables (set them in .env.local): ${missing[*]}" >&2
  exit 1
fi

# Node must match .nvmrc for the web app; load nvm if it is installed and the shell has not.
if [ -s "${NVM_DIR:-$HOME/.nvm}/nvm.sh" ] && ! node -v 2>/dev/null | grep -q "^v$(cat .nvmrc)"; then
  # shellcheck disable=SC1091
  . "${NVM_DIR:-$HOME/.nvm}/nvm.sh" >/dev/null && nvm use >/dev/null
fi

port_open() { (exec 3<>"/dev/tcp/$1/$2") 2>/dev/null; }
if ! port_open 127.0.0.1 5432; then
  echo "PostgreSQL is not reachable on 127.0.0.1:5432. Start it first (for example: brew services start postgresql), then rerun." >&2
  exit 1
fi
for port in 3001 3000; do
  if port_open 127.0.0.1 "$port"; then
    echo "port $port is already in use; stop that process first." >&2
    exit 1
  fi
done

# Which GitHub features the api will mount with this configuration (names only, never values).
missing_of() { local out="" n; for n in "$@"; do [ -n "${!n:-}" ] || out="$out $n"; done; echo "${out# }"; }
feature() {
  local label="$1"; shift
  local gone; gone="$(missing_of "$@")"
  if [ -z "$gone" ]; then echo "  [on]  $label"; else echo "  [off] $label (needs: $gone)"; fi
}
echo "GitHub features:"
echo "  [on]  login"
feature "install / connect repository" UNFOLDING_GITHUB_APP_SLUG UNFOLDING_GITHUB_APP_ID UNFOLDING_GITHUB_ENVIRONMENT
feature "repository list and project creation" UNFOLDING_GITHUB_APP_ID UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH
feature "installation webhooks" UNFOLDING_GITHUB_WEBHOOK_SECRET UNFOLDING_GITHUB_APP_ID UNFOLDING_GITHUB_ENVIRONMENT

echo "setup ok: variables set, PostgreSQL up, ports 3000/3001 free, node $(node -v)"
[ "$check" -eq 0 ] || exit 0

echo "migrating..."
cargo run -q -p unfolding-adapters --example migrate

pids=()
# Each service is a pipeline in a subshell; killing only the subshell would leave cargo/next running.
kill_tree() {
  local child
  for child in $(pgrep -P "$1" 2>/dev/null); do kill_tree "$child"; done
  kill "$1" 2>/dev/null || true
}
cleanup() {
  trap - EXIT INT TERM
  # Only the processes started here; their children (cargo, next) follow the process group.
  for pid in "${pids[@]:-}"; do [ -n "$pid" ] && kill_tree "$pid"; done
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

prefix() { awk -v p="[$1] " '{ print p $0; fflush() }'; }
start() {
  local name="$1"; shift
  ( "$@" 2>&1 | prefix "$name" ) &
  pids+=("$!")
}

start api cargo run -q -p unfolding-app --locked
if [ "$worker" -eq 1 ]; then
  start worker cargo run -q -p unfolding-app --locked -- worker
fi
start web pnpm --filter @unfolding/web dev

echo "waiting for the api..."
for _ in $(seq 1 120); do
  if curl -fsS http://127.0.0.1:3001/health >/dev/null 2>&1; then break; fi
  # The api pid is the first one started; if it is gone the api exited (bad config, port, database).
  if ! kill -0 "${pids[0]}" 2>/dev/null; then echo "the api exited; see the [api] lines above. Stopping." >&2; exit 1; fi
  sleep 1
done
curl -fsS http://127.0.0.1:3001/health >/dev/null 2>&1 || { echo "api did not become healthy; see [api] logs above" >&2; exit 1; }
echo "ready: web http://127.0.0.1:3000  api http://127.0.0.1:3001  (Ctrl+C stops everything started here)"
wait
