# `tul-plan`

Zero-runtime-dependency (`std` + `serde` + `serde_json`) unified planning, task, problem, and decision-note notebook CLI with Spec Kit sync and a local web UI.

Tracks project state in `.tul-plan/notebook.json` (override with `TUL_PLAN_FILE=/path/to/notebook.json`), serialized safely across processes via `NotebookStore::update_locked`.

## Core Commands

```bash
# Compact startup orientation (active plans, unacked human notes, open problems, next 5)
./target/debug/tul-plan orient

# Search & filtered listing
./target/debug/tul-plan search "<query>"
./target/debug/tul-plan task list --plan P-26 --priority p1 --status open
./target/debug/tul-plan note list --author human --unacked

# Plan, task, problem & note lifecycle
./target/debug/tul-plan plan add --title "..." --goal "..." --scope "..." [--spec specs/NNN-feature] [--id-only]
./target/debug/tul-plan task start <T-ID...>
./target/debug/tul-plan task done <T-ID...> --verify "<cmd & result>" --note "..." [--commit auto] [--complete-plan]
./target/debug/tul-plan problem add --title "..." --symptom "..." --severity high
./target/debug/tul-plan problem resolve <B-ID> --root-cause "..." --resolution "..."
./target/debug/tul-plan note ack <N-ID...>

# Spec Kit bidirectional sync & drift check
./target/debug/tul-plan task import --plan <P-ID> [--dry-run]
./target/debug/tul-plan spec sync <P-ID> [--dry-run]
./target/debug/tul-plan spec check [P-ID]

# Export & local web UI (loopback 127.0.0.1:7337 by default)
./target/debug/tul-plan export --out notebook.md
./scripts/start-tul-plan-web.sh
```

## Key Features

- **Review Gates & Dependencies**: `waiting_review` task status and DAG-validated `--depends-on` ordering.
- **Explicit Human Note Ack**: Unacknowledged `human` notes stay surfaced in `orient`/`next` until explicitly closed via `note ack`.
- **Safe Web UI**: Bounded HTTP framing (`16 KiB` headers / `1 MiB` body), locked mutations, and `textContent`-only DOM rendering.

## Testing

```bash
cargo test -p tul-plan
```

## Back

See [`specs/README.md`](../../specs/README.md), [`plugins/tul-plan-rs`](../../plugins/tul-plan-rs), and the root [README.md](../../README.md).
