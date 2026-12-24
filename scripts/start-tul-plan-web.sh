#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"

BIN="$ROOT_DIR/target/debug/tul-plan"
if [[ ! -x "$BIN" || "${TUL_PLAN_REBUILD:-0}" == "1" ]]; then
    echo "==> Building tul-plan (debug)..."
    cargo build -p tul-plan
fi

HOST="${TUL_PLAN_HOST:-127.0.0.1}"
PORT="${TUL_PLAN_PORT:-7337}"

HAS_HOST=0
HAS_PORT=0
for arg in "$@"; do
    case "$arg" in
        --host|--host=*) HAS_HOST=1 ;;
        --port|--port=*) HAS_PORT=1 ;;
    esac
done

ARGS=(serve)
if [[ "$HAS_HOST" -eq 0 ]]; then
    ARGS+=(--host "$HOST")
fi
if [[ "$HAS_PORT" -eq 0 ]]; then
    ARGS+=(--port "$PORT")
fi
ARGS+=("$@")

echo "==> Starting tul-plan web server (${ARGS[*]})..."
exec "$BIN" "${ARGS[@]}"
