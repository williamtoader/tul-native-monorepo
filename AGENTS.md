# Workspace Rule: Unified Planning & Problem Tracking (`tul-plan`)

When working on any task in the `tul-rust` workspace, you MUST use the `tul-plan` CLI tool and its unified notebook (`.tul-plan/notebook.json`) instead of tracking work in sporadic or ad-hoc notes.

## Binary Resolution
- Use `./target/debug/tul-plan` from the workspace root.
- If `./target/debug/tul-plan` does not exist yet, build it with:
  `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build -p tul-plan`

## Required Workflow for Every Task

1. **Orient at Start of Task:**
   Run:
   ```sh
   ./target/debug/tul-plan status
   ./target/debug/tul-plan next
   ./target/debug/tul-plan note list --limit 10
   ```
   Review active unified plans, the highest-priority next task, any unread `human` notes, open problems, and recent decisions added via the web UI.

2. **Plan Before Coding (Unified Planning):**
   - Attach work to an existing Plan (`P-*`) or create one with `tul-plan plan add --title "..." --goal "..." --scope "..."`.
   - Create or claim the active task (`tul-plan task add` / `tul-plan task start <ID>`).

3. **Track Problems & Root Causes:**
   - Whenever you hit a bug, blocker, or unexpected failure, log it immediately:
     `tul-plan problem add --plan <P-ID> --task <T-ID> --title "..." --symptom "..." --severity high`
   - Once solved, close it with the root cause and fix:
     `tul-plan problem resolve <B-ID> --root-cause "..." --resolution "..."`

4. **Keep the Notebook Current:**
   - Record key architectural decisions, discoveries, progress milestones, or questions for the user:
     `tul-plan note add --plan <P-ID> --task <T-ID> --kind decision --author agent --body "..."`

5. **Close Out Cleanly:**
   - After verification passes, mark the task done (and optionally log a progress note in one command):
     `tul-plan task done <T-ID> --verify "<exact command & result>" --note "<concise milestone summary>"`
   - Use `tul-plan plan show <P-ID>`, `task show <T-ID>`, or `problem show <B-ID>` (and `task add --start`) via the CLI instead of reading `.tul-plan/notebook.json` directly.

## Spec-Driven Development (Spec Kit + `tul-plan`)

- **Reference & Templates:** `vendor/spec-kit` (cloned upstream reference), `.specify/templates/` (`spec-template.md`, `plan-template.md`, `tasks-template.md`), and `.specify/memory/constitution.md` (the project's 6 governing articles).
- **When to Write a Spec:** Any new multi-file feature, ABI change, or architectural refactor MUST have a feature spec under `specs/<NNN-feature>/` (`spec.md`, `plan.md`, `tasks.md`) before implementation.
- **Brown-Field Baseline:** `specs/001-tul-rust-platform/` documents the current `tul-rust` workspace, architecture, and known gaps.
- **Lifecycle:**
  1. **Constitution Check:** Verify the design against `.specify/memory/constitution.md`.
  2. **Specify:** Author `spec.md` (what & why, user stories, acceptance criteria — no premature implementation).
  3. **Plan:** Author `plan.md` (technical context, crate/file scope, contracts, Constitution Check gate).
  4. **Tasks:** Author `tasks.md` and sync atomic tasks into `tul-plan` (`P-*` / `T-*`).
  5. **Implement & Verify:** Execute tasks sequentially, run `cargo test` / `--offline` WASM builds, and close out in `tul-plan`.

## Build, Test, Plugin & CLI Guardrails

- **Cargo on macOS:** Always prefix Cargo builds/tests with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`. Never run parallel `cargo` invocations (build-dir lock contention) — chain sequentially with `&&`.
- **Workspace Test Scope:** Never run standalone `cargo test -p tul-gpui` (lacks `gpui-kit` default features); run `cargo test --workspace --lib` or `cargo test -p tul-studio --lib`.
- **Out-of-Workspace Plugins:** Build `plugins/*` crates with `--offline` inside the sandbox (`cargo build --offline --target wasm32-unknown-unknown --release`).
- **Hot-Reload Plugins:** When only a `.wasm` plugin changes, rebuild `plugin.wasm` and hot-reload via `tul-ctl reload-plugin --name <session> <plugin_id>` (or `tul-mcp`) instead of restarting `tul-studio`. Only restart `tul-studio` when host Rust code in `crates/` changes.
- **Sandbox vs GUI / Loopback:** Keep `cargo build`/`test` sandboxed; run GUI launches (`./target/debug/tul-studio`), loopback IPC (`tul-ctl`, `dlv dap`, `agy acp`), and `git checkout` outside the sandbox only when needed.
- **`tul-ctl` & Shell Quirks:** Subcommand goes first (`tul-ctl click --name <session> --id <id>`); `--filter` is substring (not regex). `rg` may not be in `PATH` (use `grep -rn`) and quote globs in `zsh` (`'--include=*.rs'`).
- **Safe `edit_file` Targets:** Always include unique surrounding lines in `Target` to prevent multi-match edits.
- **HTML / Mermaid Docs:** Escape `<`/`>` as `&lt;`/`&gt;` inside `.mermaid` blocks, restore via `el.textContent` (never `innerHTML`), and never put literal `;` or `->` inside `sequenceDiagram` notes/messages.

## GPUI & `tul-studio` UI Invariants

- **Overlays, Modals & Popovers:** Every `absolute()` backdrop, modal, or popover MUST call `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`; modal/popover cards MUST also call `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` so backdrops do not swallow `on_click` or bleed scroll events to underlying editors.
- **`.test_support()` Requires `.id(...)`:** Always chain `.id(...)` before `.test_support()`; omitting it causes a fatal non-unwinding abort in `prepaint`.
- **Scrollable Flex Columns:** Direct children inside `.overflow_y_scroll().flex_col()` MUST use `.flex_none()` (plus `.min_h(...)` / `.overflow_x_hidden()` as needed) or Taffy collapses them to 0px; root scroll wrappers need `flex_1` + `min_h_0` + `overflow_hidden`. Keep only homogeneous rows inside `.track_scroll(&handle)`.
- **Key Interception:** `capture_key_down` + `prevent_default()` does not stop `gpui_component` `root::Tab` / `TabPrev`; bind scoped `actions!` via `cx.bind_keys` + `.key_context(...)`.
- **Theme-Agnostic Layout & Real Tokens:** Never branch layout/padding on specific themes (e.g. `if theme.is_orbit`). Check `crates/tul-gpui/src/theme.rs` for real fields (`bg_tab_active`, `text_secondary`, `border_active_stack`, `bg_header`).
- **Audit & Accessibility:** Give icon-only `Button`s and `Switch`es `.label(...)`, keep compact buttons `>= 22px` wide (`.min_w(px(22.0))`), and namespace `EmptyState` CTA IDs so they never collide with toolbar buttons.
- **Re-entrancy & Resource Cleanup:** Defer `cx.set_menus()` via `cx.spawn` (never call synchronously inside `Entity::update`); never call `window.remove_window()` inside `render()`; call `cx.drop_image()` when replacing `RenderImage`s; pair every `lsp_manager.did_open()` with `Drop -> did_close()`.
- **Plugin & Layout UX:** Keep language plugins headless (no dedicated side panel) and use native `TabPosition::{Left, Right, Bottom}` instead of custom activity rails.
