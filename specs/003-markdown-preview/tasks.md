# Tasks: Built-in Markdown Previewer in TulStudio

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/003-markdown-preview/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/003-markdown-preview/plan.md) | **Plan ID**: `P-29`

---

## Phase 1 — Core Markdown Utilities (`T-117`, Priority: P1)

- [x] **T-117**: Create `crates/tul-studio/src/studio/markdown.rs` and export it from `crates/tul-studio/src/studio/mod.rs`:
  - `is_markdown_path` (`.md`, `.markdown`, `.mdx`)
  - `split_frontmatter` (leading `--- ... ---` YAML metadata parsing)
  - `slugify_heading` & `extract_markdown_headings` (`#`–`######`, ignoring fenced code blocks, with 1-based line numbers)
  - `resolve_markdown_link` (workspace relative files + `#L<line>` with `workspace_root` containment check, `#<slug>` anchors, `http(s)://` URLs, and blocking `javascript:` / `data:` / out-of-workspace `file:`)
  - `prepare_markdown_preview` (large-buffer size cap & truncation banner)
  - Unit tests in `studio::markdown::tests`
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib studio::markdown::tests`

## Phase 2 — View Modes & Live Debounced Preview (`T-118`, Priority: P1)

- [x] **T-118**: Add `MarkdownPreviewMode` (`Source`, `Split`, `Preview`) and live preview rendering in `crates/tul-studio/src/studio/panels/file_editor.rs`:
  - Detect `is_markdown` on open and expose toolbar segmented controls (`md-mode-source-btn`, `md-mode-split-btn`, `md-mode-preview-btn`)
  - Render `TextView::markdown` inside a GPUI-invariant scroll container (`flex_1 + min_h_0 + overflow_hidden`, `.flex_none()` children, theme-agnostic tokens)
  - Render leading YAML frontmatter cleanly as a muted metadata header and handle empty documents gracefully
  - Wire ~120ms epoch-debounced preview refresh keyed by `buffer_rev` on live edits in `Split` mode
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`

## Phase 3 — Heading Outline, Links & Commands (`T-119`, Priority: P2)

- [x] **T-119**: Wire Markdown Outline navigation, link routing, and Command Palette / menu shortcuts:
  - Populate `FileEditorPanel` **Outline** sidebar with `extract_markdown_headings` (`H1`–`H6` indentation + line jump + preview scroll jump)
  - Route clicked links via `resolve_markdown_link` (open workspace file at optional line in `FileEditorPanel`, scroll to `#slug` anchor, open `http(s)://` in OS browser, block unsafe URIs)
  - Register `ToggleMarkdownPreview` (`markdown.toggle_preview`, `cmd-shift-v`) and `ToggleMarkdownSplitPreview` (`markdown.toggle_split_preview`) in `commands.rs`, `menus.rs`, and `state/project_ops.rs`
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib && DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`

## Phase 4 — Scroll Sync, Large-File Safeguards & Live Audit (`T-120`, Priority: P2)

- [x] **T-120**: Add Split-mode proportional scroll synchronization, off-thread preprocessing for large files (>256 KB / >5,000 lines), and live UI verification:
  - Implement feedback-loop-safe proportional scroll sync between Source and Preview panes in `Split` mode
  - Offload preprocessing of large buffers onto `cx.background_executor()` with epoch cancellation
  - Build `tul-studio`, open a Markdown file, test `Source` / `Split` / `Preview` + `Outline` via `tul-ctl`, and run `tul-ctl audit --name studio`
  - **Verify**: `tul-ctl audit --name studio` passes with 0 errors and all `P-29` tasks (`T-117`–`T-120`) close cleanly in `tul-plan`
