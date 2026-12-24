# `libdevtuls`

Shared GPUI DevTools runtime, NDJSON IPC broker, layout/accessibility auditor, declarative E2E test runner, and embedded V8 JS/TS REPL engine.

## Capabilities

- **In-App Agent (`agent` feature)**: Embed `attach_if_env(cx)` after `gpui_kit::init(cx)` to make any GPUI app inspectable and automatable over authenticated loopback IPC.
- **Snapshot & Screenshot Capture**: Exposes `capture_current_frame_snapshot` (non-draw live UI tree inspection) and `capture_active_window_png` (background PNG encoding).
- **Declarative E2E API (`runner`, `locator`, `script`, `codegen`)**: Rust `SandboxSession`, `LaunchConfig`, `Page`, `Locator`, and auto-waiting `expect(...)` assertions plus TypeScript/Rust test code generation.
- **Embedded V8 JS/TS Engine (`js_engine`, `repl`)**: Sandboxed JavaScript/TypeScript E2E execution powered by `denoshim` with live `RunTrace` streaming.
- **Audits & Diffs (`audit`, `diff`, `perf`)**: Hit-target checks, WCAG contrast audits, text-overlap/nesting verification, pixel PNG diffs, structural layout diffs, and latency/CPU/RSS sampling.

## Security Defaults

- Loopback-only IPC with per-session auth tokens (stored in `0o600` target metadata, never passed on process `argv`).
- Bounded message framing to prevent oversized allocations.

## Back

See [`tul-ctl`](../tul-ctl/README.md), [`tul-mcp`](../tul-mcp/README.md), and the root [README.md](../../README.md).
