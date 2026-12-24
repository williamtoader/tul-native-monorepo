---
name: boy-scout-rule
description: >-
  Enforces the Boy Scout Rule in tul-native: leave every touched area cleaner and
  better tested than you found it. Use whenever reading, editing, or reviewing
  code and encountering poor-taste implementations, brittle hacks,
  Constitution or GPUI invariant violations, or missing test coverage.
---

# Boy Scout Rule (Continuous Quality & Testing)

## Core Principle

Leave every file and module you touch cleaner, simpler, and better tested than you found it—**without** silently derailing the active task or hiding sweeping unrelated refactors inside a focused change.

## Signals of Poor Taste & Missing Testing

Flag and triage code whenever you spot:

1. **Constitution, Security, or GPUI Invariant Violations** (`.specify/memory/constitution.md`):
   - Blocking filesystem I/O, subprocesses, LSP/DAP RPCs, or WASM locks on the GPUI UI thread.
   - Missing `.occlude()` / `.on_scroll(|_, _, cx| cx.stop_propagation())` on `absolute()` backdrops, modals, or popovers (or missing `.on_mouse_down` stop-propagation on cards).
   - `.test_support()` chained without a preceding `.id(...)`.
   - Theme-specific layout branching (e.g., `if theme.is_orbit`), missing `.label(...)` on icon-only controls, or buttons narrower than `22px`.
   - Leaked `lsp_manager.did_open()` handles (missing `Drop -> did_close()`), synchronous `cx.set_menus()` inside `Entity::update`, or `window.remove_window()` inside `render()`.
   - Unbounded allocations/framing, secret-path bypasses, or unsafe `innerHTML` rendering with untrusted data.
2. **Poor-Taste Implementations**:
   - `.unwrap()` / `.expect()` on fallible runtime input where graceful error handling belongs.
   - Silently swallowed errors that mask real failures.
   - Duplicated logic that drifts between files/crates instead of sharing a single helper.
   - Dead, unreachable, or misleading code, comments, or unused abstractions.
   - Fragile stringly-typed parsing or ad-hoc hacks where a typed invariant belongs.
3. **Missing or Weak Tests**:
   - Parsers, state machines, locking/concurrency paths, ABI/DTO serialization, or bug fixes lacking unit or regression tests.
   - Existing tests that assert nothing meaningful or skip obvious edge cases (empty/malformed input, cycles, errors, legacy schema fields).
   - Flaky or unreasonably slow tests encountered while running verification.
4. **Stale Specs & Broken Tooling Artifacts**:
   - Drifted Spec Kit `Status:` headers or unchecked `tasks.md` lines flagged by `tul-plan spec check`.
   - Broken or misleading helper scripts, run configs, or inline instructions encountered while executing a task.

## Chesterton's Fence Check (Before Refactoring Surprising Code)

Before removing or simplifying code that looks odd, defensive, or redundant:

1. Check adjacent comments and docstrings for platform or re-entrancy constraints (e.g., GPUI `cx.spawn` menu deferrals, `#[serde(default)]` schema shims, WASM/macOS quirks).
2. Run `./target/debug/tul-plan search "<symbol>"` to verify whether it guards a resolved `B-*` bug or active decision note.
3. Run `git log -S "<symbol>" -n 3` when intent is still unclear.
4. Only remove or rewrite it once you understand *why* it existed—or log a `question` note if it remains ambiguous.

## Triage Decision Matrix

| Criteria | Path A — Simple & Localized (Tier 0) | Path B — Complicated / Cross-Cutting (Tier 1 / Tier 2) |
| :--- | :--- | :--- |
| **Scope** | Same touched file(s) or a small local helper + unit tests | Spans multiple modules/crates or touches unrelated subsystems |
| **Stop-loss budget** | `<= ~80–100 LOC` net diff in already-touched files (+ test module) | Exceeds budget or pulls in untouched modules |
| **Contract impact** | Zero public API, ABI, schema, or UX changes | Alters public APIs, plugin ABIs, persisted schemas, or UX |
| **Risk & effort** | Low regression risk; quick, self-contained fix | Needs new test harness, migration, or design review; would derail active task |
| **Action** | **Fix immediately** with tests | **Raise `tul-plan` issues + create a Spec Kit proposal** |

> **Hard Stop-Loss Escalation:** If a Path A cleanup begins exceeding `~80–100 LOC` net diff or spilling into untouched files/modules, **stop immediately**, keep the primary task clean, and escalate the finding to **Path B**.

### Path A — Simple & Localized (Fix Immediately)

1. Pass the **Chesterton's Fence Check** above before editing surprising code.
2. Refactor the poor-taste code cleanly in place within the stop-loss budget (`<= ~80–100 LOC` net diff, already-touched files + test module, zero contract changes).
3. Add focused unit or regression tests meeting the **Regression-Strength Bar**:
   - Assert the specific invariant or edge case so the test would **fail before the fix and pass after** (no shallow `assert!(res.is_ok())` check-the-box tests).
   - Never weaken, silence, or delete an existing assertion without an explicit `tul-plan` decision note explaining why.
4. Verify sequentially:
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p <crate>` (or `--workspace --lib` / `tul-studio --lib`; never standalone `cargo test -p tul-gpui`).
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`
5. Commit Path A Boy Scout cleanups in a **dedicated commit** conforming to **Conventional Commits 1.0.0** (`refactor(<scope>): ...` or `test(<scope>): ...`) separate from the primary feature/fix commit whenever separable (using explicit `git add <paths>` or `git add -p`), update `CHANGELOG.md` under `## [Unreleased]` if user-visible (**Keep a Changelog 1.1.0**), record the cleanup in `tul-plan` (`tul-plan note add --kind discovery --body "..."` or in `--note` when calling `tul-plan task done`), and **label Boy Scout edits separately** from the primary task changes in your final summary.

### Path B — Complicated / Cross-Cutting (Raise Issues + Create Spec)

1. **Deduplicate first:** Search existing records before creating new ones:
   ```sh
   ./target/debug/tul-plan search "<keyword>"
   ```
2. **Raise structured issues in `tul-plan`:**
   ```sh
   ./target/debug/tul-plan problem add \
     --title "<concise defect or tech-debt title>" \
     --symptom "<what is wrong and where (file:line)>" \
     --severity medium|high|critical
   ```
   (Attach `--plan <P-ID>` / `--task <T-ID>` when related to active work.)
3. **Author a Spec Kit directory** following [spec-driven-development](../spec-driven-development/SKILL.md):
   - Create `specs/<NNN-cleanup-name>/{spec.md, plan.md, tasks.md}` from `.specify/templates/`.
   - Include a **Constitution Check** against `.specify/memory/constitution.md` and an explicit test/verification strategy.
   - **`tul-lint` Ratchet:** If the finding represents a *recurring* class of violation (e.g., missing `.occlude()`, raw `innerHTML`, unbounded reads, blocking UI-thread calls), include a task to add a static rule in `crates/tul-lint` so the anti-pattern cannot regress.
4. **Link a `draft` plan and import tasks into `tul-plan`:**
   ```sh
   ./target/debug/tul-plan plan add --status draft --spec specs/<NNN-cleanup-name> \
     --title "<title>" --goal "<goal>" --scope "<crates/files>"
   ./target/debug/tul-plan task import --plan <P-ID>
   ```
   - For **Tier 2** architectural refactors, add a human review gate task with `--status waiting_review`.
5. **Report clearly to the user:** List the raised problem ID(s) (`B-*`), draft plan ID (`P-*`), spec path, and recommended next step—then finish the original task cleanly.

## Guardrails & Verification Checklist

- **Diff & commit hygiene:** Commit Path A Boy Scout cleanups in their own PR-style **Conventional Commits 1.0.0** `refactor(<scope>): ...` / `test(<scope>): ...` commit separate from primary feature/fix commits whenever separable (explicit paths or `git add -p`, never bundled into a mega-commit), update `CHANGELOG.md` if user-visible, and label them separately in final summaries and `tul-plan` notes.
- Never bury sweeping unrelated refactors inside an active feature or bugfix diff; obey the `~80–100 LOC` Path A stop-loss cap.
- Always run the Chesterton's Fence check before removing surprising guards, shims, or workarounds.
- Every Path A fix leaves regression-grade test coverage strictly stronger (fail-before/pass-after) and passes both `cargo test` and `tul-lint --strict` with zero new warnings.
- Every Path B finding is persisted in `tul-plan` (`B-*` + `draft` `P-*` + `specs/<NNN-...>/`)—plus a `crates/tul-lint` ratchet task when the anti-pattern is recurring—so it is never lost in chat history.
- Before claiming completion on any Boy Scout cleanup, confirm `tul-plan` reflects the exact outcome (`note add` / `task done` for Path A, or `problem add` + `plan add --spec` + `task import` for Path B).
