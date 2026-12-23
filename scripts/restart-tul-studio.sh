#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"

echo "==> Building tul-studio (release)..."
cargo build --release -p tul-studio

BIN="$ROOT_DIR/target/release/tul-studio"
LOG_FILE="${TUL_STUDIO_LOG:-/tmp/tul-studio.log}"

# Stop any running tul-studio IDE instance (without matching this script or tul-studio-demo-app)
PIDS="$(pgrep -f 'target/(release|debug)/tul-studio( |$)' || true)"
if [[ -n "$PIDS" ]]; then
    echo "==> Stopping running tul-studio instance(s): $PIDS"
    for pid in $PIDS; do
        kill "$pid" 2>/dev/null || true
    done

    for _ in {1..30}; do
        if ! pgrep -f 'target/(release|debug)/tul-studio( |$)' >/dev/null 2>&1; then
            break
        fi
        sleep 0.2
    done

    REMAINING="$(pgrep -f 'target/(release|debug)/tul-studio( |$)' || true)"
    if [[ -n "$REMAINING" ]]; then
        echo "==> Force killing remaining instance(s): $REMAINING"
        for pid in $REMAINING; do
            kill -9 "$pid" 2>/dev/null || true
        done
    fi
fi

echo "==> Launching $BIN ..."
nohup "$BIN" "$@" >"$LOG_FILE" 2>&1 &
NEW_PID=$!
echo "==> tul-studio started (PID $NEW_PID, log: $LOG_FILE)"
