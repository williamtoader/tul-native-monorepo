# tul-native Constitution

> Governing principles for Spec-Driven Development (SDD) in `tul-native`. Every Tier 1 and Tier 2 feature specification (`specs/<NNN-feature>/spec.md`), technical plan (`plan.md`), and task list (`tasks.md`) MUST pass a **Constitution Check** against these articles.

## Core Principles

### Article I — 120fps Main-Thread Sanctity

- UI-thread code MUST NEVER block the GPUI main thread on filesystem I/O, subprocesses, LSP/DAP RPCs, or contended WASM plugin locks.
- `PluginManager` holds a shared `wasmi::Engine` and per-plugin `Arc<Mutex<WasmPluginInstance>>` handles; UI-thread reads MUST use `try_lock()` or read snapshots produced on `cx.background_executor()`.
- Production `render()` methods MUST NOT call blocking `std::fs::*` APIs (`tul-lint W003`), and `cx.background_executor().spawn` tasks MUST NOT call `std::thread::sleep` (`tul-lint W001`; use `executor.timer(...).await`).
- Host snapshot and context-capture hooks MUST read current frame state without invoking `window.draw()`.
- IDE panels MUST subscribe via domain-scoped state observers rather than monolithic root-state observation so high-frequency updates (cursor movement, terminal ticks, background indexing) do not trigger workspace-wide re-renders.
- Subprocess and WASM output pipelines MUST stream in bounded chunks (`max_bytes` draining with watchdog timeouts) rather than draining unbounded buffers in one shot.

*Rationale:* Native desktop responsiveness is a primary product differentiator; single-frame stalls, lock contention, or oversized buffer drains degrade editing and debugging ergonomics immediately.

### Article II — Capability-Sandboxed Extensibility

- All plugins MUST execute inside fuel-metered `wasmi` sandboxes governed by explicit `plugin.toml` permissions (`tool_runners`, `editor_decorate`, `storage`, `lsp`, `dap`, `workspace_read`, `menus`, `panels`, `themes`, `devtools_read`, `clipboard`, and future ABI capabilities such as `surface_host` / `loopback_ipc`).
- Host-side `editor_read`, context-capture (`host_get_active_context`), `LocalHistoryStore`, and plugin export APIs MUST enforce the `is_secret_path` denylist and path-traversal validation; `WorkspaceEdit` proposals MUST remain gesture-gated; non-`agy` plugins MUST NOT receive `McpEnvVar` secrets.
- Guest WASM runtimes (including Go WASI plugins) MUST bound heap allocation comfortably below host linear-memory caps, recover panics across FFI boundaries, and surface WASI stderr diagnostics on traps.
- Language plugins MUST remain headless (contributing LSP, DAP, and editor decorations without dedicated side panels).
- Persisted JSON, manifest, layout, and plugin ABI schemas MUST evolve via backward-compatible additive `#[serde(default)]` fields so existing workspaces, notebooks, and compiled `.wasm` plugins continue loading without breakage.

*Rationale:* Zero-trust capability boundaries let first- and third-party plugins extend the IDE safely without crashing the host or leaking secrets.

### Article III — Inspectable & Testable by Construction

- Every UI panel, modal, toolbar, and interactive control MUST be inspectable and automatable via `libdevtuls`, `tul-ctl`, and `tul-mcp`.
- Every `.test_support()` call MUST be chained after `.id(...)` (`tul-lint E003`; omitting `.id(...)` causes a fatal non-unwinding panic in `prepaint`).
- Icon-only `Button`s and `Switch`es MUST declare accessible `.label(...)` text and maintain at least `22px` hit width (`.min_w(px(22.0))`); interactive chrome controls MUST provide tooltips (with live keybinding hints via `tooltip_with_shortcut` where bound); `EmptyState` CTA IDs MUST be namespaced so they never collide with toolbar IDs.
- Custom-rendered or rasterized text controls (such as Retina `RenderImage` tab titles) MUST expose `.test_text(...)` for DevTools queries, and established `tul-ctl` element IDs (`ide-topbar*`, `ide-project-tabs*`, etc.) MUST remain stable across chrome refactors.
- Host self-inspection (`attach_if_env`) MUST remain cleanly decoupled from optional target-app DevTools plugins so `tul-studio` remains inspectable even when DevTools plugins are disabled.
- Static architectural invariants MUST be enforced by `cargo run -p tul-lint -- --strict`.

*Rationale:* Built-in observability enables deterministic E2E testing, AI-agent verification, and accessibility compliance without fragile coordinate-based automation.

### Article IV — Spec-First & Unified Tracking

- All engineering work MUST be tracked in `.tul-plan/notebook.json` via `./target/debug/tul-plan` rather than ad-hoc notes, applying formal **Spec Tiers**:
  - **Tier 0** (trivial single-file fix or helper script): `tul-plan` task only (no Spec Kit directory; avoid spec theater).
  - **Tier 1** (focused feature, UI surface, or ABI extension): concise `specs/<NNN-feature>/{spec.md, plan.md, tasks.md}` linked to a `tul-plan` Plan (`--spec`).
  - **Tier 2** (architectural refactor or multi-crate migration): full Spec Kit directory plus a pre-code coupling audit and mandatory human review gate tracked with task status `waiting_review`.
- `spec.md` MUST focus on user-visible behavior, prioritized user stories, acceptance scenarios, and edge cases (`what` and `why`), while `plan.md` owns exact Rust types, file layouts, state contracts, and the Constitution Check table.
- Prerequisite ordering MUST be declared via `--depends-on`, and spec-linked plans MUST import tasks via `tul-plan task import`, synchronize checkboxes and `Status:` headers via `tul-plan spec sync <P-ID>`, and pass `tul-plan spec check <P-ID>` (exit 0) before closing the plan.
- `human` steering notes MUST remain surfaced until explicitly acknowledged via `tul-plan note ack <N-ID...>` rather than being masked by subsequent agent progress notes.
- All notebook read-modify-write mutations MUST be serialized through `NotebookStore::update_locked`, resolving external I/O (such as `git rev-parse`) before acquiring the lockfile.

*Rationale:* Tiered specs prevent both under-designed refactors and unnecessary boilerplate while eliminating drift between Markdown specs and live execution tracking.

### Article V — GPUI UI, Theme & Resource Invariants

- Every `absolute()` backdrop, modal, or popover MUST call `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`; modal and popover cards MUST also call `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`.
- Context menus MUST use the shared viewport-clamped `tul_ui::context_menu` primitive behind a single active context-menu slot per window so menus never stack or clip off-screen.
- Direct children of `.overflow_y_scroll().flex_col()` MUST use `.flex_none()`, and root scroll wrappers MUST use `flex_1 + min_h_0 + overflow_hidden`; keep only homogeneous rows inside `.track_scroll(&handle)`.
- Layout and padding MUST remain strictly theme-agnostic (never branch on specific themes such as `if theme.is_orbit`); derive colors, surfaces, radii, and spacing from semantic `tul_gpui::Theme` tokens.
- Integrated transparent titlebars (`FullSizeContentView`) MUST guard interactive controls with `cx.stop_propagation()` / `!window.default_prevented()`, read `window.is_fullscreen()` dynamically on every render, keep OS window titles synchronized via `window.set_window_title(...)`, and preserve non-macOS `WindowControlArea` controls.
- Resource and re-entrancy invariants are non-negotiable:
  - Never call `window.remove_window()` synchronously inside `render()` (`tul-lint E001`; defer via `window.defer` or `cx.spawn`).
  - Always defer `cx.set_menus()` via `cx.spawn` (never synchronously inside `Entity::update`).
  - Always pair `lsp_manager.did_open()` with `Drop -> did_close()`.
  - Always call `cx.drop_image()` when evicting or replacing cached `RenderImage`s (including `1:1` physical-pixel tab title caches).
  - Bind scoped `actions!` via `cx.bind_keys` + `.key_context(...)` for key interception (do not rely on `capture_key_down` + `prevent_default()` to intercept `Tab`/`TabPrev`).
  - Never inject untrusted text via `innerHTML` in HTML/web UIs or Mermaid docs; use `textContent` / escaped rendering.

*Rationale:* GPUI layout collapse, event bleed, re-entrancy panics, and GPU texture leaks are subtle and costly to debug; encoding them as hard invariants prevents recurrence.

### Article VI — Verification Before Completion

- On macOS, every Cargo invocation MUST be prefixed with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` and chained sequentially (`&&`) to avoid build-directory lock contention.
- Never run standalone `cargo test -p tul-gpui` (lacks `gpui-kit` default features); verify GPUI changes via `cargo test --workspace --lib` or `cargo test -p tul-studio --lib` alongside targeted crate tests.
- Out-of-workspace plugins under `plugins/*` MUST build with `--offline --target wasm32-unknown-unknown --release`; when only a `.wasm` artifact changes, hot-reload via `tul-ctl reload-plugin` / `tul-mcp` rather than restarting `tul-studio` (restart only when host Rust code in `crates/` changes).
- Never mark a `tul-plan` task `done` without running the relevant `cargo test` suite, confirming `cargo run -p tul-lint -- --strict` reports 0 errors and 0 warnings, and performing live UI/plugin verification whenever interactive surfaces changed.
- Spec-linked plans MUST pass `./target/debug/tul-plan spec sync <P-ID>` and `./target/debug/tul-plan spec check <P-ID>` before completion.
- Every verified logical unit of work MUST be committed atomically like a standalone Pull Request (`git bisect`-safe and cleanly revertible) before moving to the next task: stage only explicit paths (never blind `git add -A`, local `.tulstudio/` state, or `plugins/*/target/**` intermediates), write commit messages strictly conforming to **Conventional Commits 1.0.0** (`<type>(<scope>)[!]: <description>`, `BREAKING CHANGE:` footers, `Refs:`/`Fixes:`/`Spec:` trailers), update `CHANGELOG.md` under `## [Unreleased]` per **Keep a Changelog 1.1.0** for every user-facing change, commit code before running `tul-plan task done --commit auto` (never `git commit --amend` afterward), and never push or rewrite shared history unless explicitly requested.
- Pre-existing or sandbox-constrained test failures MUST be reported transparently with exact commands and scope—never silently ignored or masked by weakening assertions.

*Rationale:* Disciplined verification catches regressions at the source and keeps the workspace continuously releasable.

### Article VII — Continuous Quality & Boy Scout Discipline

- Engineers and agents MUST leave every touched file and module cleaner, simpler, and better tested than found without silently derailing the active task.
- Before removing or rewriting surprising guards, shims, or platform workarounds, perform a **Chesterton's Fence check** (inspect adjacent comments, `tul-plan search`, and `git log -S`).
- Triage encountered defects strictly by scope:
  - **Path A (Simple & localized):** Fix immediately only when the cleanup fits within `<= ~80–100 LOC` net diff in already-touched files (plus tests) with zero public API, ABI, schema, or UX contract changes. Add regression-grade tests that fail before the fix and pass after, verify with `cargo test` and `tul-lint --strict`, commit the cleanup in a separate dedicated `refactor(...)`/`test(...)` commit from primary feature/fix work whenever separable, and label Boy Scout edits separately in `tul-plan` and summaries.
  - **Path B (Complicated, cross-cutting, or contract-impacting):** Stop immediately rather than exceeding the stop-loss budget. Deduplicate via `tul-plan search`, file a `tul-plan problem add`, author a Spec Kit proposal linked to a `draft` plan, and include a **`crates/tul-lint` static ratchet rule** whenever the defect represents a recurring class of violation.
- Prefer simplicity and YAGNI: delete dead or unused abstractions, ABI fields, and UI controls rather than carrying speculative complexity forward.

*Rationale:* Bounded incremental cleanup prevents architectural rot while the stop-loss cap and static lint ratchet stop refactors from hijacking feature delivery.

### Article VIII — Framework-Agnostic Core, Declarative Layout & Multi-Project Isolation

- `tul-studio` core MUST remain a clean, framework-agnostic polyglot IDE; language support, VCS, theme packs, steering feedback, and framework-specific DevTools belong in toggleable, capability-sandboxed plugins with graceful legacy layout-alias migration rather than hardcoded core menus, panels, or default run configs.
- Docking, splitting, and tab-drop policies (`disableSplit`, `disabledSplitDirections`, `disableTabDrop`, `TabPosition::{Left, Right, Bottom}`) MUST be modeled declaratively in `tul-core` schema/engine and enforced uniformly across `tul-gpui` and all host applications (`tul-studio`, `tul-paint`, `tul-demo`) instead of custom activity rails or app-specific hacks.
- Multi-project windowing (`StudioAppRegistry`, `ProjectSession`, `ide-project-tabs`) MUST guarantee clean session isolation: switching projects (`set_project_root`) MUST persist outgoing state, stop scoped terminals/debug/sandbox sessions, clear transient editor/LSP/decoration state, and restore only the incoming project's layout; merging or detaching project windows MUST transfer ownership without tearing down transferred sessions or breaking active-window menu/agent routing.

*Rationale:* Clear boundaries between core shell, declarative layout engine, and plugins allow `tul-native` to scale from a single IDE into a composable desktop application platform.

## Platform & Security Constraints

- **Core Stack:** Rust workspace built on `gpui-kit 1.0.0` (`gpui 0.3.0`, `gpui-component 1.0.0`, `gpui-base 1.0.0`), `wasmi` WASM runtime, `tul-core` layout engine, and zero-external-runtime-dependency `tul-plan` (`std` + `serde` + `serde_json`).
- **System-Toolkit Layering:** Shared UI libraries (`tul-ui`, `tul-gpui`, `tul-style`, `tul-store`) follow a 3-tier design—Layer 0 semantic tokens and density tiers, Layer 1 domain-agnostic accessible components with `libdevtuls` semantics, and Layer 2 optional domain kits.
- **Transport & Process Security:**
  - Never pass bearer tokens or secrets on process `argv` (use `0o600` files or secure channels; `B-1`).
  - Bound all RPC/IPC/HTTP framing (`16 MiB` max `Content-Length`, `8 KiB` max header line, `32` max headers in DAP/LSP readers; `16 KiB` headers / `1 MiB` body in `tul-plan` HTTP server; loopback `127.0.0.1` default; `B-3`).
  - Avoid `.lock().unwrap()` in DAP/LSP transports (`tul-lint W002`; recover poisoned locks cleanly).
  - Never shell out to `stty` in `tul-ctl` (`tul-lint E002`; use native `libc::termios` with signal restoration; `B-2`), and preserve terminal mouse-mode bitmasks (`1000|1002|1003`) plus DEC `?1007` alternate scroll in PTY views (`B-7`).
- **Cross-Platform Parity:** macOS is the primary development target, with Linux and Windows compatibility guarded via explicit `#[cfg(...)]` boundaries and audited via `tul-lint xcheck`.

## Development Workflow & Quality Gates

1. **Orient:** Start every session with `./target/debug/tul-plan orient`, review unacked `human` notes and active plans, and claim or create tasks before editing code.
2. **Multi-Perspective Design:** Frame non-trivial behavior sequentially through **Business Analyst** (goals/outcomes), **UX Designer** (workflows/edge cases/a11y), and **Senior Engineer** (maintainability/performance/invariants) lenses.
3. **Specify & Gate:** For Tier 1/2 work, author `spec.md`, `plan.md` (with an 8-article **Constitution Check** table), and `tasks.md`, link via `tul-plan plan add --spec`, and import checklist items via `tul-plan task import`. Tier 2 refactors MUST pause at a `waiting_review` human gate before implementation.
4. **Execute & Triage:** Implement in dependency-ordered waves, log any unexpected failures immediately via `tul-plan problem add` (and resolve with root cause), and apply Article VII Boy Scout triage to incidental debt.
5. **Verify, Commit & Close Out:** Run sequential `DEVELOPER_DIR=... cargo test`, `--offline` WASM builds, `cargo run -p tul-lint -- --strict`, and live `tul-ctl`/`tul-mcp` checks when UI/plugins changed; update `CHANGELOG.md` under `## [Unreleased]` (**Keep a Changelog 1.1.0**) for user-facing changes; stage explicit paths and create a PR-grade **Conventional Commits 1.0.0** commit for the single logical change; then run `tul-plan task done --verify "..." --commit auto`, `tul-plan spec sync` + `spec check`, `tul-plan note ack`, and commit notebook/spec metadata cleanly (without amending the code commit SHA).

## Governance

- **Supremacy:** This Constitution supersedes ad-hoc practices across `tul-native`. Any justified exception for a specific feature MUST be documented explicitly in that feature's `plan.md` Constitution Check table with scope and expiration/remediation criteria.
- **Versioning Policy:** Constitutional versions follow Semantic Versioning (`MAJOR.MINOR.PATCH`):
  - **MAJOR:** Removal or backward-incompatible redefinition of an existing article or mandatory gate.
  - **MINOR:** Addition of new articles/sections or materially expanded binding guidance preserving existing article numbering.
  - **PATCH:** Clarifications, wording improvements, or typo fixes with no semantic change.
- **Amendment Procedure:** Amendments MUST update `.specify/memory/constitution.md` with an updated `Version` and `Last Amended` ISO date (`YYYY-MM-DD`), record a `decision` note in `tul-plan`, and include a temporary Sync Impact Report comment for review prior to commit. `MAJOR` amendments require explicit human approval before ratification.
- **Compliance & Runtime Guidance:** Every Tier 1/2 `plan.md` and code review MUST verify compliance against Articles I–VIII; recurring static invariants MUST be promoted into `crates/tul-lint`. Day-to-day operational instructions live in `AGENTS.md`, `.agents/skills/spec-driven-development/SKILL.md`, and `.agents/skills/boy-scout-rule/SKILL.md`.

**Version**: 1.2.0 | **Ratified**: 2026-12-16 | **Last Amended**: 2026-12-24
