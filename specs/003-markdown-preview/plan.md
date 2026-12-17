# Technical Plan: Built-in Markdown Previewer in TulStudio

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/003-markdown-preview/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/003-markdown-preview/tasks.md) | **Plan ID**: `P-29` (`T-117`, `T-118`, `T-119`, `T-120`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Debounced (~120ms) epoch-checked preview snapshots keyed by `buffer_rev`; large-buffer preprocessing runs off the UI thread on `cx.background_executor()` | PASS |
| **II. Capability-Sandboxed Extensibility** | Native TulStudio feature (`crates/tul-studio`); link resolver clamps relative paths inside `project_root` (`is_secret_path` / traversal check) and blocks `javascript:` / `data:` URIs | PASS |
| **III. Inspectable & Testable** | Stable IDs (`md-mode-source-btn`, `md-mode-split-btn`, `md-mode-preview-btn`, `file-editor-md-preview`), `.label(...)`, `.min_w(px(22.0))`, `.test_support()` chained after `.id(...)`; pure unit tests in `studio::markdown::tests` | PASS |
| **IV. Spec-First & Unified Tracking** | `specs/003-markdown-preview/{spec.md, plan.md, tasks.md}` synced with `tul-plan` Plan `P-29` and Tasks `T-117`–`T-120` | PASS |
| **V. GPUI UI & Resource Invariants** | Scrollable preview container uses `flex_1 + min_h_0 + overflow_hidden` with `.flex_none()` children inside `.overflow_y_scroll().flex_col()`; existing `did_open()` / `Drop -> did_close()` preserved | PASS |
| **VI. Verification Before Completion** | `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict`, and live `tul-ctl audit --name studio` | PASS |

---

## Technical Context & Architecture

1. **Rendering Engine Reuse**:
   - Reuse `gpui_kit::component::text::TextView::markdown(id, content).selectable(true)` (already proven in `crates/tul-studio/src/studio/panels/plugin_panel.rs`) inside `FileEditorPanel`.
   - Avoid adding a WebView or duplicate Markdown parser unless a concrete GFM/link-click gap is discovered during implementation.
2. **Pure Preprocessing & Link Module (`crates/tul-studio/src/studio/markdown.rs`)**:
   - `is_markdown_path(path: &Path) -> bool`: detects `.md`, `.markdown`, `.mdx` (case-insensitive).
   - `split_frontmatter(src: &str) -> (Option<Vec<(String, String)>>, &str)`: extracts leading `--- ... ---` YAML key/value metadata cleanly without breaking body rendering.
   - `slugify_heading(title: &str) -> String`: GitHub-style lowercase hyphenated anchor slug with duplicate-heading suffixing (`-1`, `-2`, …).
   - `extract_markdown_headings(src: &str) -> Vec<MarkdownHeading>`: scans ATX headings (`#`–`######`), skipping fenced code blocks (` ``` ` / `~~~`), returning `{ level, title, slug, line }`.
   - `resolve_markdown_link(href: &str, doc_path: &Path, workspace_root: &Path) -> MarkdownLinkTarget`: resolves `#slug`, relative workspace files (with optional `#L123` line extraction, rejecting path escapes outside `workspace_root`), `http(s)://` URLs, and blocks unsafe schemes (`javascript:`, `data:`, `file:` outside workspace).
   - `prepare_markdown_preview(src: &str, max_bytes: usize) -> PreparedMarkdown`: splits frontmatter, extracts headings, and applies graceful truncation notice if `src.len() > max_bytes`.
3. **Editor Integration (`crates/tul-studio/src/studio/panels/file_editor.rs`)**:
   - Add `is_markdown: bool`, `md_mode: MarkdownPreviewMode` (`Source` default, `Split`, `Preview`), `md_preview_state: MarkdownPreviewState`, and `md_preview_scroll_handle: ScrollHandle`.
   - Toolbar renders `md-mode-source-btn`, `md-mode-split-btn`, and `md-mode-preview-btn` when `self.is_markdown` (and `!self.is_diff`).
   - Buffer edits in `Split` mode increment `buffer_rev` and schedule a ~120ms debounced snapshot update via `cx.spawn` + epoch check; `Preview` mode snapshots immediately on mode switch.
   - In `Split` mode, render `EditorState` on the left (`flex_1 min_w_0`) and the preview column on the right (`flex_1 min_w_0`), separated by a `1px` `theme.border` divider, with proportional scroll synchronization guarded against feedback loops.
   - In `Outline` sidebar, when `self.is_markdown`, populate items from `md_preview_state.headings` with `H1`–`H6` level indentation and line jump on click.
4. **Commands, Menus & Shortcuts**:
   - Register `ToggleMarkdownPreview` (`markdown.toggle_preview`, `cmd-shift-v`) and `ToggleMarkdownSplitPreview` (`markdown.toggle_split_preview`) in `commands.rs`, `menus.rs`, and wire handling into `StudioState` / `FileEditorPanel` via `editor_command_seq`.

---

## Exact File Scope

- `crates/tul-studio/src/studio/markdown.rs` *(new)* — Pure Markdown path detection, frontmatter parsing, heading/slug extraction, link target resolution & security validation, large-file cap helper, and unit tests.
- `crates/tul-studio/src/studio/mod.rs` — Export `pub mod markdown;`.
- `crates/tul-studio/src/studio/panels/file_editor.rs` — `MarkdownPreviewMode`, toolbar mode buttons, debounced preview rendering (`TextView::markdown`), frontmatter metadata header, Split & Preview layouts, Outline heading integration, and proportional scroll sync.
- `crates/tul-studio/src/studio/commands.rs`, `crates/tul-studio/src/studio/menus.rs`, `crates/tul-studio/src/studio/state/project_ops.rs` — Command Palette entries, menu actions, and `cmd-shift-v` keybinding.

---

## Verification Strategy

1. **Unit Tests**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib studio::markdown::tests` covering frontmatter, heading/fence skipping, slug deduplication, relative path containment, `#L<line>`, `#slug`, `https://`, and `javascript:` blocking.
2. **Full Workspace Lib & Lint**:
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`
3. **Live UI & Audit Verification**: Build and launch `tul-studio`, open `README.md`, toggle `md-mode-split-btn` / `md-mode-preview-btn` and `Outline` via `tul-ctl`, and run `tul-ctl audit --name studio` with 0 errors.
