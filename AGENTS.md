# Workspace Rule: Unified Planning & Problem Tracking (`tul-plan`)

When working on any task in the `tul-native` workspace, you MUST use the `tul-plan` CLI tool and its unified notebook (`.tul-plan/notebook.json`) instead of tracking work in sporadic or ad-hoc notes.

## Binary Resolution
- Use `./target/debug/tul-plan` from the workspace root.
- If `./target/debug/tul-plan` does not exist yet, build it with:
  `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build -p tul-plan`

## Required Workflow for Every Task

1. **Orient at Start of Task:**
   Run:
   ```sh
   ./target/debug/tul-plan orient
   ```
   Review active plans, unacked `human` notes, open problems, in-progress/blocked/waiting-review tasks, and the top 5 actionable `todo` tasks. Use `tul-plan search <query>` or filtered `task list --plan <P-ID> --priority p1 --status open` to drill down without dumping completed plans.

2. **Plan Before Coding (Unified Planning):**
   - Attach work to an existing Plan (`P-*`) or create one with `tul-plan plan add --title "..." --goal "..." --scope "..." [--spec specs/NNN-feature] [--id-only]`.
   - Create or claim the active task (`tul-plan task add` / `tul-plan task start <ID...>`); use `--status waiting_review` for specs/PRs awaiting human approval and `--depends-on <T-ID,...>` for prerequisite ordering.

3. **Track Problems & Root Causes:**
   - Whenever you hit a bug, blocker, or unexpected failure, log it immediately:
     `tul-plan problem add --plan <P-ID> --task <T-ID> --title "..." --symptom "..." --severity high`
   - Once solved, close it with the root cause and fix:
     `tul-plan problem resolve <B-ID> --root-cause "..." --resolution "..."`

4. **Keep the Notebook Current & Acknowledge Human Notes:**
   - Record key architectural decisions, discoveries, progress milestones, or questions for the user:
     `tul-plan note add --plan <P-ID> --task <T-ID> --kind decision --author agent --body "..."`
   - Acknowledge `human` notes explicitly once handled (`tul-plan note ack <N-ID...>`). Human notes stay surfaced in `orient`/`next` across agent progress notes until acknowledged.

5. **Close Out Cleanly:**
   - After verification passes, commit the logical unit of work first using explicit paths (see **Git Commit Discipline** below), then close the task(s) in `tul-plan` so `--commit auto` records the immutable commit SHA:
     `tul-plan task done <T-ID...> --verify "<exact command & result>" --note "<concise milestone summary>" [--files a.rs,b.rs] [--commit auto] [--start-next] [--complete-plan]`
   - Never run `git commit --amend` after `--commit auto` (amending rewrites the SHA); commit `.tul-plan/notebook.json` and any synced spec checkboxes in a small follow-up `chore(plan): ...` commit (or for trivial Tier 0 doc tasks, close without `--commit auto` and commit together).
   - For spec-linked plans, run `./target/debug/tul-plan spec sync <P-ID>` and verify `./target/debug/tul-plan spec check <P-ID>` exits 0 before marking the plan completed.
   - Use `tul-plan plan show <P-ID>`, `task show <T-ID>`, or `problem show <B-ID>` (and `task add --start`) via the CLI instead of reading `.tul-plan/notebook.json` directly.

## Spec-Driven Development (Spec Kit + `tul-plan`)

- **Reference & Templates:** `vendor/spec-kit` (cloned upstream reference), `.specify/templates/` (`spec-template.md`, `plan-template.md`, `tasks-template.md`), and `.specify/memory/constitution.md` (the project's 8 governing articles).
- **Spec Tiers (When to Write a Spec):**
  - **Tier 0** (trivial single-file fix / helper script): `tul-plan` task only (no Spec Kit directory).
  - **Tier 1** (focused feature / ABI change): concise `specs/<NNN-feature>/` (`spec.md`, `plan.md`, `tasks.md`) + `tul-plan` plan linked via `--spec`.
  - **Tier 2** (architectural refactor / multi-crate migration): full Spec Kit directory + coupling audit + mandatory human review gate tracked with task status `waiting_review`.
- **Brown-Field Baseline:** `specs/001-tul-native-platform/` documents the current `tul-native` workspace, architecture, and known gaps.
- **Lifecycle:**
  1. **Constitution Check:** Verify the design against `.specify/memory/constitution.md`.
  2. **Specify:** Author `spec.md` (what & why, user stories, acceptance criteria — no premature implementation).
  3. **Plan:** Author `plan.md` (technical context, crate/file scope, contracts, Constitution Check gate).
  4. **Tasks:** Author `tasks.md`, link the plan via `tul-plan plan add --spec specs/<NNN-feature>`, and import checklist items with `tul-plan task import --plan <P-ID> [--dry-run]`.
  5. **Implement, Verify, Commit & Sync:** Execute tasks sequentially, run `cargo test` / `tul-lint --strict` / `--offline` WASM builds, commit each verified logical change atomically like a standalone PR, record `--commit auto` in `tul-plan task done`, sync checkboxes & `Status:` with `tul-plan spec sync <P-ID>`, and confirm zero drift via `tul-plan spec check <P-ID>`.

## Boy Scout Rule (Continuous Quality & Testing)

Whenever you read, edit, or review code and encounter implementations written in poor taste, violating Constitution/UI invariants, or lacking appropriate tests, follow the triage workflow in `.agents/skills/boy-scout-rule/SKILL.md`:

- **Simple & localized (Tier 0 — fix immediately):** First run a Chesterton's Fence check (comments, `tul-plan search`, `git log -S`). If within the stop-loss cap (`<= ~80–100 LOC` net diff in already-touched files + test module, zero public API/ABI/schema/UX changes), clean it up and add regression-grade tests immediately, verify with `cargo test` and `cargo run -p tul-lint -- --strict`, commit the cleanup in its own dedicated `refactor(...)` / `test(...)` commit separate from the primary feature/fix commit whenever separable, and label it separately in `tul-plan` (`note add --kind discovery` or `task done --note`) and your summary.
- **Complicated, cross-cutting, or high-risk (Tier 1 / Tier 2 — raise issues & create a spec):** Do not hack around it, exceed the stop-loss cap, or derail the active task. Deduplicate via `tul-plan search`, raise issues with `tul-plan problem add`, author a Spec Kit proposal (`specs/<NNN-cleanup>/{spec.md, plan.md, tasks.md}` — adding a `crates/tul-lint` ratchet rule for recurring classes of violation), link a `draft` plan (`tul-plan plan add --status draft --spec ...`), import tasks (`tul-plan task import --plan <P-ID>`), gate Tier 2 refactors with `--status waiting_review`, and surface the `B-*` / `P-*` IDs and spec path to the user.

## Git Commit Discipline (PR-Grade Atomic Commits)

Treat every git commit as if it were an actual Pull Request ready for independent code review, `git bisect`, and clean `git revert`:

- **One Logical Change per Commit:** Scope every commit to a single cohesive unit of work (one task/wave `T-*`, one bugfix `B-*`, one spec/doc update, one plugin change, or one Path A Boy Scout cleanup). Never bundle unrelated tasks, mixed refactors, or multi-feature mega-commits (`v0.0.x`-style dumps); commit each verified unit immediately upon completion before moving to the next task.
- **Explicit Staging Only (Never Blind `git add -A` / `git add .`):** Stage only the exact files belonging to the current change (`git add <explicit paths>` or `git add -p`) and inspect `git status` + `git diff --cached --stat` before committing. Never stage unrelated dirty files, local runtime state (`.tulstudio/workspace.json`, `.tulstudio/plugins/*/kv.json`), `.DS_Store`, or `plugins/*/target/**` build intermediates (for WASM plugins, stage only plugin source + rebuilt `plugin.wasm`).
- **Green & Buildable at Every Commit:** Every commit MUST compile and pass its relevant `cargo test` suite, `cargo run -p tul-lint -- --strict`, and `--offline` WASM build (when applicable) before running `git commit`.
- **Conventional Commits 1.0.0 Specification (Mandatory):** Every commit message MUST conform to [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):
  - Format: `<type>[optional (<scope>)][optional !]: <description>` (`<= 72` chars, lowercase imperative summary, single space after `:`, no trailing period).
  - Allowed types: `feat` (SemVer `MINOR`), `fix` (SemVer `PATCH`), `build`, `chore`, `ci`, `docs`, `perf`, `refactor`, `revert`, `style`, `test`.
  - Breaking changes MUST use `!` immediately before `:` (e.g., `feat(tul-plugin-abi)!: ...`) and/or a `BREAKING CHANGE: <description>` footer (SemVer `MAJOR`).
  - For non-trivial changes, include a blank line followed by a concise body (**Why/What**, **Verification**) and git-trailer footers separated by a blank line (`Refs: P-XX, T-YYY`, `Fixes: B-ZZ`, `Spec: specs/NNN-feature`, `BREAKING CHANGE: ...`; hyphenate multi-word tokens except `BREAKING CHANGE`).
- **`tul-plan` Ordering & SHA Integrity:** Commit the verified code/doc change *first*, then run `tul-plan task done <T-ID...> --commit auto` (and `tul-plan spec sync <P-ID>` / `spec check <P-ID>`). Never `git commit --amend` after `--commit auto` (which invalidates the stored SHA); commit `.tul-plan/notebook.json` and synced spec files in a small `chore(plan): ...` commit (or close trivial Tier 0 doc tasks without `--commit auto` and commit together).
- **Boy Scout Separation:** Keep Path A Boy Scout cleanups in a dedicated `refactor(<scope>): ...` or `test(<scope>): ...` commit separate from the primary feature/fix commit whenever separable.
- **Remote & History Safety:** Never run `git push`, force-push, or rewrite shared history unless the user explicitly asks.

## Changelog Discipline (Keep a Changelog 1.1.0)

Maintain `CHANGELOG.md` at the repository root following [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html):

- Keep `## [Unreleased]` at the top, followed by dated release sections `## [X.Y.Z] - YYYY-MM-DD` in reverse chronological order.
- Group entries strictly under the standardized headings (omit empty headings): `### Added`, `### Changed`, `### Deprecated`, `### Removed`, `### Fixed`, `### Security`.
- Write concise, human-readable entries (never raw git-log dumps), referencing `P-*`/`T-*`/`B-*`/`Spec NNN` where helpful.
- Every user-facing `feat`, `fix`, `perf`, breaking change (`!`/`BREAKING CHANGE`), removal, or security hardening commit MUST update `CHANGELOG.md` under `## [Unreleased]`.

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
