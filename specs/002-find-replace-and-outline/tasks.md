# Tasks: Workspace Find & Replace & Document Symbol Outline

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/002-find-replace-and-outline/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/002-find-replace-and-outline/plan.md)

- [ ] **1.** Add `ReplaceOptions`, `FileReplacePreview`, `replace_in_line`, `preview_workspace_replace`, `apply_workspace_replace`, and unit tests in `crates/tul-studio/src/studio/search.rs`.
- [ ] **2.** Create `SearchReplacePanel` in `crates/tul-studio/src/studio/panels/search_replace.rs` and wire into `panels/mod.rs`, `layout.rs`, `commands.rs`, `menus.rs`, `state/project_ops.rs`, and `main.rs`.
- [ ] **3.** Add toggleable Document Symbol Outline sidebar to `FileEditorPanel` in `crates/tul-studio/src/studio/panels/file_editor.rs`.
- [ ] **4.** Verify with `cargo test -p tul-studio --lib` and `cargo build -p tul-studio`, restart `tul-studio`, and close `T-42` in `tul-plan`.
