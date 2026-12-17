---
name: spec-driven-development
description: Spec-Driven Development (SDD) workflow using GitHub Spec Kit (.specify/) integrated with tul-plan for tul-rust. Use when specifying new features, refactoring subsystems, or updating brown-field specs.
---

# Spec-Driven Development (Spec Kit + `tul-plan`)

Use this skill whenever designing or implementing a non-trivial feature, ABI change, or subsystem refactor in `tul-rust`.

## Key Locations
- **Constitution:** `.specify/memory/constitution.md`
- **Templates:** `.specify/templates/{spec-template.md, plan-template.md, tasks-template.md, checklist-template.md}`
- **Helper Scripts:** `.specify/scripts/` (`create-new-feature.sh`, `setup-plan.sh`, `setup-tasks.sh`, `check-prerequisites.sh`)
- **Brown-Field Baseline:** `specs/001-tul-rust-platform/{spec.md, plan.md, tasks.md}`
- **Upstream Reference:** `vendor/spec-kit`

## Workflow
1. **Constitution Check:** Read `.specify/memory/constitution.md` and ensure the proposed work respects all 6 articles (120fps main-thread sanctity, capability-sandboxed WASM plugins, inspectable/testable construction, spec-first tracking, GPUI invariants, and verification before completion).
2. **Specify (`spec.md`):**
   - Create `specs/<NNN-feature-name>/spec.md` from `.specify/templates/spec-template.md`.
   - Focus strictly on **what** and **why**: prioritized user stories (`P0`–`P2`), acceptance scenarios, functional/non-functional requirements (`FR-*`, `NFR-*`), and edge cases.
3. **Plan (`plan.md`):**
   - Create `specs/<NNN-feature-name>/plan.md` from `.specify/templates/plan-template.md`.
   - Document technical context, exact crate/file scope, data/state contracts, and a **Constitution Check** table.
4. **Tasks (`tasks.md` + `tul-plan`):**
   - Create `specs/<NNN-feature-name>/tasks.md` from `.specify/templates/tasks-template.md`.
   - Create or link the corresponding `tul-plan` Plan (`P-*`) and atomic Tasks (`T-*`) via `./target/debug/tul-plan`.
5. **Implement & Verify:**
   - Execute tasks in order, log any blockers via `tul-plan problem add`, and verify with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test` + `--offline` WASM builds before closing out `tul-plan`.
