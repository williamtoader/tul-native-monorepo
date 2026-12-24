# Spec-Driven Development (`specs/`)

Feature specifications, technical plans, and task checklists for `tul-native`, managed with **Spec Kit** (`.specify/`) and synchronized against `.tul-plan/notebook.json` via [`tul-plan`](../crates/tul-plan/README.md).

All Tier 1 and Tier 2 specs must pass a **Constitution Check** against the 8 governing articles in [`.specify/memory/constitution.md`](../.specify/memory/constitution.md) (`v1.2.0`).

## Spec Tiers

| Tier | When to Use | Required Artifacts |
| --- | --- | --- |
| **Tier 0** | Trivial single-file fix or helper script | `tul-plan` task only (no `specs/` directory). |
| **Tier 1** | Focused feature, UI surface, or ABI extension | Concise `spec.md`, `plan.md`, `tasks.md` linked via `tul-plan plan add --spec`. |
| **Tier 2** | Architectural refactor or multi-crate migration | Full spec + coupling audit + mandatory `waiting_review` human gate. |

## Sync & Drift Commands

```bash
# Import top-level checklist items from tasks.md into tul-plan (idempotent)
./target/debug/tul-plan task import --plan <P-ID> [--dry-run]

# Sync task completion checkboxes and spec.md Status header from tul-plan
./target/debug/tul-plan spec sync <P-ID> [--dry-run]

# Verify zero drift between specs/ and .tul-plan/notebook.json (exits non-zero on drift)
./target/debug/tul-plan spec check [P-ID]
```

## Specification Index

| # | Spec | Plan | Status | Documents |
| --- | --- | --- | --- | --- |
| 001 | `tul-native` Platform & TulStudio Baseline | `P-10`, `P-26` | Active Baseline | [spec](001-tul-native-platform/spec.md) · [plan](001-tul-native-platform/plan.md) · [tasks](001-tul-native-platform/tasks.md) |
| 002 | Workspace Find & Replace + Document Outline | `P-10` | In Progress | [spec](002-find-replace-and-outline/spec.md) · [plan](002-find-replace-and-outline/plan.md) · [tasks](002-find-replace-and-outline/tasks.md) |
| 003 | Built-in Markdown Previewer | `P-29` | Draft | [spec](003-markdown-preview/spec.md) · [plan](003-markdown-preview/plan.md) · [tasks](003-markdown-preview/tasks.md) |
| 004 | Git Studio WASM Plugin (`git-studio-rs`) | `P-26` | Active Baseline | [spec](004-git-studio-plugin/spec.md) · [plan](004-git-studio-plugin/plan.md) · [tasks](004-git-studio-plugin/tasks.md) |
| 005 | Debugger Subsystem (`tul-dap` & `DebuggerPanel`) | `P-10`, `P-25` | Active Baseline | [spec](005-debugger-subsystem/spec.md) · [plan](005-debugger-subsystem/plan.md) · [tasks](005-debugger-subsystem/tasks.md) |
| 006 | Mermaid Diagram Rendering in Markdown Preview | `P-30` | Draft | [spec](006-markdown-mermaid-diagrams/spec.md) · [plan](006-markdown-mermaid-diagrams/plan.md) · [tasks](006-markdown-mermaid-diagrams/tasks.md) |
| 007 | Viewport-Constrained Scrollable Overflow Menu | `P-32` | Draft | [spec](007-overflow-menu-viewport-scroll/spec.md) · [plan](007-overflow-menu-viewport-scroll/plan.md) · [tasks](007-overflow-menu-viewport-scroll/tasks.md) |
| 008 | IDE & Plugin UI Polish & Render Architecture | `P-33` | Draft | [spec](008-ide-ui-polish-and-architecture/spec.md) · [plan](008-ide-ui-polish-and-architecture/plan.md) · [tasks](008-ide-ui-polish-and-architecture/tasks.md) |
| 009 | Menu Bar Menus, Context Menus & Tooltips | `P-34` | Implemented | [spec](009-menus-context-menus-and-tooltips/spec.md) · [plan](009-menus-context-menus-and-tooltips/plan.md) · [tasks](009-menus-context-menus-and-tooltips/tasks.md) |
| 010 | P-26 P1 IDE Wave | `P-26` | Draft | [spec](010-p26-p1-ide-wave/spec.md) · [plan](010-p26-p1-ide-wave/plan.md) · [tasks](010-p26-p1-ide-wave/tasks.md) |
| 011 | Decouple Tul Framework Tooling into Plugin | `P-26` / `T-162` | Draft | [spec](011-decouple-tul-framework-plugin/spec.md) · [plan](011-decouple-tul-framework-plugin/plan.md) · [tasks](011-decouple-tul-framework-plugin/tasks.md) |
| 012 | Theme API Parity & Plugin Color Pickers | `P-35` | Approved | [spec](012-theme-api-parity-and-color-pickers/spec.md) · [plan](012-theme-api-parity-and-color-pickers/plan.md) · [tasks](012-theme-api-parity-and-color-pickers/tasks.md) |
| 013 | `tul-plan` DX, Spec Kit Sync & Concurrency | `P-36` | Completed | [spec](013-tul-plan-dx-and-spec-sync/spec.md) · [plan](013-tul-plan-dx-and-spec-sync/plan.md) · [tasks](013-tul-plan-dx-and-spec-sync/tasks.md) |
| 014 | Development Steering Feedback Plugin | `P-38` | Completed | [spec](014-feedback-steer-plugin/spec.md) · [plan](014-feedback-steer-plugin/plan.md) · [tasks](014-feedback-steer-plugin/tasks.md) |
| 015 | P-37 UX Polish, Stack Policies & Multi-Project | `P-37` | Active | [spec](015-p37-ux-polish-and-multi-project/spec.md) · [plan](015-p37-ux-polish-and-multi-project/plan.md) · [tasks](015-p37-ux-polish-and-multi-project/tasks.md) |
| 016 | Integrated Native Titlebar & IDE Top Bar | `P-39` | Completed | [spec](016-integrated-titlebar-topbar/spec.md) · [plan](016-integrated-titlebar-topbar/plan.md) · [tasks](016-integrated-titlebar-topbar/tasks.md) |
