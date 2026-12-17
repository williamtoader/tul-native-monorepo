# tul-rust Constitution

> Governing principles for Spec-Driven Development (SDD) in `tul-rust`. Every feature specification (`specs/<NNN-feature>/spec.md`), technical plan (`plan.md`), and task list (`tasks.md`) MUST pass a **Constitution Check** against these articles.

## Article I — 120fps Main-Thread Sanctity
- Never block the GPUI UI thread on filesystem I/O, subprocesses, LSP/DAP RPCs, or WASM plugin locks.
- `PluginManager` holds a shared `wasmi::Engine` and per-plugin `Arc<Mutex<WasmPluginInstance>>` handles; UI-thread reads MUST use `try_lock()` or snapshot data on `cx.background_executor()`.

## Article II — Capability-Sandboxed Extensibility
- All plugins execute inside fuel-metered `wasmi` sandboxes with explicit `plugin.toml` permissions (`tool_runners`, `editor_decorate`, `storage`, `lsp`, `dap`, `workspace_read`, `menus`, `panels`).
- Host-side `editor_read` MUST enforce the `is_secret_path` denylist, `WorkspaceEdit` proposals MUST remain gesture-gated, and non-`agy` plugins MUST NOT receive `McpEnvVar` secrets.

## Article III — Inspectable & Testable by Construction
- Every UI panel and interactive control MUST be inspectable and automatable via `libdevtuls` and the zero-GUI `tul-ctl` CLI.
- `.test_support()` MUST always be chained after `.id(...)`; icon-only buttons and switches MUST have `.label(...)` and `.min_w(px(22.0))`.
- Static architecture and dependency rules are enforced by `cargo run -p tul-lint -- --strict`.

## Article IV — Spec-First & Unified Tracking
- Non-trivial features, ABI changes, and architectural refactors MUST start with a Spec Kit directory (`specs/<NNN-feature>/spec.md`, `plan.md`, `tasks.md`) using `.specify/templates/`.
- Every spec MUST link to a `tul-plan` Plan (`P-*`) and synchronize atomic tasks (`T-*`) and bugs (`B-*`) via `./target/debug/tul-plan`.

## Article V — GPUI UI & Resource Invariants
- Every `absolute()` backdrop, modal, or popover MUST call `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`; modal/popover cards MUST also call `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`.
- Direct children of `.overflow_y_scroll().flex_col()` MUST use `.flex_none()`, and root scroll wrappers MUST use `flex_1 + min_h_0 + overflow_hidden`.
- Every `lsp_manager.did_open()` MUST be paired with `Drop -> did_close()`, and `cx.set_menus()` MUST be deferred via `cx.spawn`.

## Article VI — Verification Before Completion
- Prefix all Cargo commands on macOS with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` and chain sequentially (`&&`).
- Build `plugins/*` WASM crates with `--offline --target wasm32-unknown-unknown --release`.
- Never mark a `tul-plan` task `done` without running the relevant `cargo test` suite and verifying live behavior when UI/plugin code changed.
