# Technical Plan: Workspace Find & Replace & Document Symbol Outline

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/002-find-replace-and-outline/spec.md) | **Task**: `T-42` (`P-10`)

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | `preview_workspace_replace` & `apply_workspace_replace` run on `cx.background_executor()` with `AtomicU64` epoch cancellation | PASS |
| **II. Capability-Sandboxed Extensibility** | Native IDE panel; no plugin permissions weakened | PASS |
| **III. Inspectable & Testable** | Unit tests for `replace_in_line` & `preview_and_apply_workspace_replace`; panel registered in `WorkspaceModel` | PASS |
| **IV. Spec-First & Unified Tracking** | `specs/002-find-replace-and-outline/` synced with `T-42` | PASS |
| **V. GPUI UI & Resource Invariants** | Scrollable `.flex_col()` uses `flex_1 min_h_0 overflow_hidden` + `.flex_none()` children | PASS |
| **VI. Verification Before Completion** | `cargo test -p tul-studio --lib` + `cargo build -p tul-studio` | PASS |

## Scope
- `crates/tul-studio/src/studio/search.rs`: `ReplaceOptions`, `FileReplacePreview`, `replace_in_line`, `preview_workspace_replace`, `apply_workspace_replace` + unit tests.
- `crates/tul-studio/src/studio/panels/search_replace.rs`: `SearchReplacePanel` GPUI view.
- `crates/tul-studio/src/studio/panels/mod.rs`, `layout.rs`, `commands.rs`, `menus.rs`, `state/project_ops.rs`, `main.rs`: registration & shortcut (`cmd-shift-h`).
- `crates/tul-studio/src/studio/panels/file_editor.rs`: `outline_open` toggle + `220px` Outline sidebar.
