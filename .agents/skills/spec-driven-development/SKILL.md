---
name: spec-driven-development
description: Spec-Driven Development (SDD) workflow using GitHub Spec Kit (.specify/) integrated with tul-plan for tul-native. Use when specifying new features, refactoring subsystems, or updating brown-field specs.
---

# Spec-Driven Development (Spec Kit + `tul-plan`)

Use this skill whenever designing or implementing a non-trivial feature, ABI change, or subsystem refactor in `tul-native`.

## Key Locations
- **Constitution:** `.specify/memory/constitution.md`
- **Templates:** `.specify/templates/{spec-template.md, plan-template.md, tasks-template.md, checklist-template.md}`
- **Helper Scripts:** `.specify/scripts/` (`create-new-feature.sh`, `setup-plan.sh`, `setup-tasks.sh`, `check-prerequisites.sh`)
- **Brown-Field Baseline:** `specs/001-tul-native-platform/{spec.md, plan.md, tasks.md}`
- **Upstream Reference:** `vendor/spec-kit`

## Spec Tiers
- **Tier 0** (trivial single-file fix / helper script): `tul-plan` task only (no Spec Kit directory).
- **Tier 1** (focused feature / ABI change): concise `specs/<NNN-feature>/` (`spec.md`, `plan.md`, `tasks.md`) + `tul-plan` plan linked via `--spec`.
- **Tier 2** (architectural refactor / multi-crate migration): full Spec Kit directory + coupling audit + mandatory human review gate tracked with task status `waiting_review`.

## Workflow
1. **Constitution Check:** Read `.specify/memory/constitution.md` and ensure the proposed work respects all 8 articles (120fps main-thread sanctity, capability-sandboxed WASM plugins, inspectable/testable construction, spec-first tracking, GPUI/theme invariants, verification & PR-grade atomic commits, Boy Scout discipline, and framework-agnostic/multi-project isolation).
2. **Specify (`spec.md`):**
   - Create `specs/<NNN-feature-name>/spec.md` from `.specify/templates/spec-template.md`.
   - Focus strictly on **what** and **why**: prioritized user stories (`P0`–`P2`), acceptance scenarios, functional/non-functional requirements (`FR-*`, `NFR-*`), and edge cases.
3. **Plan (`plan.md`):**
   - Create `specs/<NNN-feature-name>/plan.md` from `.specify/templates/plan-template.md`.
   - Document technical context, exact crate/file scope, data/state contracts, and a **Constitution Check** table.
4. **Tasks (`tasks.md` + `tul-plan`):**
   - Create `specs/<NNN-feature-name>/tasks.md` from `.specify/templates/tasks-template.md`.
   - Create or link the corresponding `tul-plan` Plan via `./target/debug/tul-plan plan add --spec specs/<NNN-feature-name>` (or `plan update <P-ID> --spec ...`).
   - Import top-level checklist items idempotently with `./target/debug/tul-plan task import --plan <P-ID> [--dry-run]`.
5. **Implement, Verify, Commit & Sync:**
   - Execute tasks in order, log any blockers via `tul-plan problem add`, and verify each logical unit with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`, `cargo run -p tul-lint -- --strict`, and `--offline` WASM builds.
   - Commit each verified logical change/wave atomically like a standalone PR using explicit paths (`git add <paths>`, never `git add -A` or stray runtime/target artifacts), a **Conventional Commits 1.0.0** message (`<type>(<scope>)[!]: <description>` with `BREAKING CHANGE:` / `Refs:` / `Spec:` trailers), and an updated `CHANGELOG.md` entry under `## [Unreleased]` (**Keep a Changelog 1.1.0**) for user-facing changes.
   - Close out with `./target/debug/tul-plan task done <T-ID...> --verify "..." --commit auto [--complete-plan]`, sync `tasks.md` checkboxes and `spec.md` `Status:` header via `./target/debug/tul-plan spec sync <P-ID>`, and verify zero drift with `./target/debug/tul-plan spec check <P-ID>`. Commit `.tul-plan/notebook.json` and synced spec files in a small `chore(plan): ...` commit (never `git commit --amend` after `--commit auto`).
