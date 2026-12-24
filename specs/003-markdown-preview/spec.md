# Feature Specification: Built-in Markdown Previewer in TulStudio

**Feature Branch**: `003-markdown-preview`  
**Created**: 2026-12-16  
**Status**: Draft  
**Linked Plan / Tasks**: `P-29` / `T-117`, `T-118`, `T-119`, `T-120`  
**Input**: User description: "create spec: build into tul studio markdown previewer functionality"

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — View Modes (Source, Split, Preview) & Live Rendering (Priority: P1)

As a developer working in TulStudio, I want to view `.md`, `.markdown`, and `.mdx` files in **Source**, **Split** (side-by-side editor and live preview), or **Preview** (full-width rendered document) mode inside `FileEditorPanel`, so I can read documentation cleanly and see real-time formatting updates as I type without switching to an external viewer.

**Why this priority**: Core value of the feature. Without view mode switching and live rendering of the active buffer, no Markdown preview capability exists.

**Independent Test**: Open any `.md` file (e.g., `README.md`) in `FileEditorPanel`, switch between `Source`, `Split`, and `Preview` toolbar buttons, and edit the Markdown buffer in `Split` mode to confirm the preview updates from the unsaved in-memory buffer within ~120ms.

**Acceptance Scenarios**:

1. **Given** a `.md`, `.markdown`, or `.mdx` file is open in `FileEditorPanel`, **When** the editor toolbar renders, **Then** a segmented mode toggle (`Source | Split | Preview`) is visible (`md-mode-source-btn`, `md-mode-split-btn`, `md-mode-preview-btn`), defaulting to `Source`.
2. **Given** a Markdown file is in `Source` mode, **When** I click `Preview`, **Then** the code editor is replaced by a full-width, scrollable, selectable GFM document view rendering headings, paragraphs, lists, task lists, tables, blockquotes, horizontal rules, and fenced code blocks.
3. **Given** a Markdown file is in `Split` mode, **When** I type or modify text in the left-hand source editor (without saving to disk), **Then** the right-hand preview pane refreshes automatically after a ~120ms debounce using the live in-memory buffer.
4. **Given** a non-Markdown file (e.g., `.rs`, `.ts`, `.diff`) is open, **When** the toolbar renders, **Then** the `Source | Split | Preview` controls are not shown.

---

### User Story 2 — Command Palette & Keyboard Shortcuts (Priority: P1)

As a keyboard-first user, I want to toggle Markdown Preview and Split Preview via `Cmd+Shift+V` and the Command Palette / application menu, so I can switch modes without reaching for the mouse.

**Why this priority**: Matches standard IDE muscle memory (`Cmd+Shift+V`) and integrates cleanly with TulStudio's command and menu system.

**Independent Test**: Focus an open `.md` file in `FileEditorPanel`, press `Cmd+Shift+V` (or invoke `markdown.toggle_preview` / `markdown.toggle_split_preview` from the Command Palette), and verify the mode toggles deterministically.

**Acceptance Scenarios**:

1. **Given** an open Markdown file in `Source` or `Split` mode, **When** I press `Cmd+Shift+V` or run `Toggle Markdown Preview` (`markdown.toggle_preview`), **Then** `FileEditorPanel` switches to `Preview` mode; invoking it again returns to `Source` mode.
2. **Given** an open Markdown file, **When** I run `Toggle Markdown Split Preview` (`markdown.toggle_split_preview`) from the Command Palette or menu, **Then** `FileEditorPanel` toggles between `Split` and `Source` modes.
3. **Given** a non-Markdown file is active, **When** `markdown.toggle_preview` or `markdown.toggle_split_preview` is invoked, **Then** the command safely no-ops without modifying editor state.

---

### User Story 3 — Markdown Heading Outline & Navigation (Priority: P2)

As a developer reading or editing long specifications and READMEs, I want the `FileEditorPanel` **Outline** sidebar to display the hierarchical Markdown heading tree (`#` through `######`) with line numbers, so I can jump directly to any section.

**Why this priority**: TulStudio already provides an `Outline` sidebar in `FileEditorPanel`; populating it with Markdown headings gives immediate structural navigation for docs using the existing UI pattern.

**Independent Test**: Open a multi-section `.md` file, toggle **Outline**, verify headings H1–H6 appear in document order with nesting indentation and line numbers (ignoring `#` inside fenced code blocks), and click a heading to jump to its line.

**Acceptance Scenarios**:

1. **Given** a Markdown file is open, **When** I click **Outline**, **Then** the `220px` right-hand Outline sidebar lists ATX headings (`#`–`######`) with level indicators and 1-based line numbers, excluding `#` lines inside fenced code blocks (` ``` ` / `~~~`).
2. **Given** the Outline sidebar is open in `Source` or `Split` mode, **When** I click a heading entry, **Then** the source editor scrolls to and places the caret on that heading's line (and in `Split`/`Preview` mode, scrolls the preview toward that section).

---

### User Story 4 — Smart Link & Image Handling (Priority: P2)

As a reader of project documentation, I want links inside the Markdown preview to route intelligently—opening workspace files in TulStudio, jumping to in-document headings, or opening external URLs in the system browser—while blocking unsafe URI schemes.

**Why this priority**: Documentation frequently links to source files, line numbers, sibling docs, and external references; dead or unsafe links degrade the reading experience.

**Independent Test**: Click a relative file link (`./specs/001-tul-native-platform/spec.md#L10`), an in-document anchor (`#requirements`), an `https://` link, and a `javascript:` link inside a test Markdown document; verify each routes or blocks as specified.

**Acceptance Scenarios**:

1. **Given** a Markdown preview containing a relative workspace link (e.g., `../crates/tul-studio/src/lib.rs` or `README.md#L42`), **When** I click the link, **Then** TulStudio resolves it relative to the current document (clamped within the workspace root) and opens the target file in `FileEditorPanel` at the optional line number.
2. **Given** a Markdown preview containing an in-document fragment link (`#my-heading`), **When** I click the link, **Then** the preview (and source editor in `Split` mode) scrolls to the matching heading slug without opening a new tab.
3. **Given** a Markdown preview containing an `http://` or `https://` link, **When** I click the link, **Then** TulStudio opens the URL in the host OS default browser.
4. **Given** a link with an unsupported or unsafe scheme (`javascript:`, `data:`, `file:` outside workspace), **When** clicked or parsed, **Then** navigation is blocked and no external action or workspace escape occurs.

---

### User Story 5 — Split Scroll Synchronization & Frontmatter Handling (Priority: P3)

As an author editing long Markdown documents in `Split` mode, I want proportional scroll synchronization between the source editor and preview pane, and clean rendering of YAML frontmatter (`---`), so editing feels cohesive and structured metadata does not clutter the body.

**Why this priority**: Quality-of-life polish once core viewing, commands, outline, and link routing work.

**Independent Test**: Open a 200-line Markdown file with YAML frontmatter in `Split` mode, scroll the source editor halfway down, verify the preview pane tracks proportionally, and verify the frontmatter block renders as a compact metadata card/callout instead of raw dashes and `---` horizontal rules.

**Acceptance Scenarios**:

1. **Given** a Markdown file starting with `--- ... ---` YAML frontmatter, **When** rendered in `Split` or `Preview` mode, **Then** the frontmatter is separated from the body and rendered cleanly as a compact metadata header/callout rather than misinterpreted as setext headings.
2. **Given** `Split` mode is active, **When** I scroll the source editor, **Then** the preview scroll offset follows proportionally without feedback-loop jitter; disabling/overriding manually scrolling the preview does not fight the user.

---

### Edge Cases

- **Empty file**: An empty `.md` file in `Preview` or `Split` mode displays a clean muted empty-state hint (`"Empty Markdown document"`) instead of a blank void or crash.
- **Unsaved / dirty buffer**: Preview always reflects `editor_state`'s current in-memory text (`buffer_rev`), never stale on-disk contents.
- **Large Markdown files**: Files exceeding 256 KB or 5,000 lines MUST preprocess off the UI thread and render with graceful truncation/chunking notice so GPUI stays at 120fps without main-thread stalls.
- **Malformed Markdown**: Unclosed fenced code blocks, unclosed emphasis markers, or uneven GFM tables MUST render gracefully without panics or layout overflow.
- **Missing local images or broken relative paths**: Non-existent relative links/images MUST fail gracefully (inline fallback/error tooltip) without panicking or blocking the UI thread.
- **Theme switching**: Switching between `orbit`, `light`, `dark`, or plugin themes MUST immediately update preview typography, surfaces, code block backgrounds, and borders using theme-agnostic tokens.
- **Tab / panel disposal**: Closing a Markdown tab MUST clean up any pending debounce tasks and paired `lsp_manager.did_open()` / `did_close()` state.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (View Modes)**: `FileEditorPanel` MUST detect Markdown files (`.md`, `.markdown`, `.mdx`) via `is_markdown_path` and expose a `Source | Split | Preview` mode switcher in the toolbar using inspectable controls (`md-mode-source-btn`, `md-mode-split-btn`, `md-mode-preview-btn`), defaulting to `Source`.
- **FR-002 (Live Debounced Preview)**: In `Split` and `Preview` modes, `FileEditorPanel` MUST render the active buffer's live in-memory Markdown content using `gpui_kit::component::text::TextView::markdown`, debouncing buffer-change re-renders (~120ms) and keying cached preprocessing by `buffer_rev` + theme name.
- **FR-003 (GFM Support)**: Preview rendering MUST support CommonMark + GitHub Flavored Markdown elements: ATX/Setext headings (`H1`–`H6`), bold/italic/strikethrough/inline code, ordered/unordered/task lists, blockquotes, horizontal rules, tables, links, and fenced code blocks.
- **FR-004 (YAML Frontmatter)**: Leading YAML frontmatter delimited by `---` MUST be parsed via `split_frontmatter` and rendered as a compact collapsible or muted metadata header rather than body prose.
- **FR-005 (Heading Outline)**: `extract_markdown_headings` MUST extract `#`–`######` headings (ignoring fenced code blocks) with level, title, slug, and 1-based line number, and populate the `FileEditorPanel` **Outline** sidebar when viewing Markdown files.
- **FR-006 (Link Resolution & Safety)**: `resolve_markdown_link` MUST classify link targets into workspace-relative file (with optional `#L<line>`), in-document `#<slug>` anchor, external `http(s)://` URL, or `Blocked`; workspace file links MUST canonicalize and verify containment within `project_root`, and unsafe schemes (`javascript:`, `data:`, out-of-workspace `file:`) MUST be blocked.
- **FR-007 (Commands & Shortcuts)**: TulStudio MUST register `ToggleMarkdownPreview` (`markdown.toggle_preview`, bound to `cmd-shift-v`) and `ToggleMarkdownSplitPreview` (`markdown.toggle_split_preview`) in `commands.rs` and `menus.rs`.
- **FR-008 (Inspectability)**: Mode buttons, preview container, and outline heading items MUST carry stable `.id(...)` + `.label(...)` / `.test_support()` hooks so `tul-ctl` (`layout`, `click`, `audit`, `shot`) can inspect and automate every control.

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: Preprocessing (frontmatter extraction, heading indexing, and large-file truncation) for buffers above threshold MUST NOT block the GPUI UI thread; rapid typing in `Split` mode MUST coalesce via epoch/revision-checked debounce.
- **NFR-002 (GPUI Layout & Scroll Invariants)**: Preview and Split scroll containers MUST follow `flex_1 + min_h_0 + overflow_hidden` at the wrapper level and `.flex_none()` for direct children inside `.overflow_y_scroll().flex_col()`, with selectable text and zero horizontal overflow bleed.
- **NFR-003 (Theme-Agnostic Styling)**: All preview surfaces, borders, code blocks, and frontmatter cards MUST derive colors strictly from `cx.theme()` tokens (`crates/tul-gpui/src/theme.rs`) without theme-name branching.
- **NFR-004 (Observability & Quality)**: `tul-studio` library tests and `cargo run -p tul-lint -- --strict` MUST pass with zero new warnings or lint violations.

### Key Entities

- **`MarkdownPreviewMode`**: Enum `{ Source, Split, Preview }` controlling `FileEditorPanel` layout when `is_markdown` is true.
- **`MarkdownHeading`**: Struct `{ level: u8, title: String, slug: String, line: u32 }` representing a navigable section in the Outline sidebar and `#slug` anchor target.
- **`MarkdownLinkTarget`**: Enum `{ WorkspaceFile { path: PathBuf, line: Option<u32> }, Anchor(String), ExternalUrl(String), Blocked(String) }` representing resolved link destinations.
- **`MarkdownPreviewState`**: Per-panel state tracking `mode`, `snapshot_text`, `frontmatter`, `headings`, `rendered_rev`, `pending_epoch`, and `preview_scroll_handle`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Users can open any `.md` file and switch between `Source`, `Split`, and `Preview` modes in 1 click or via `Cmd+Shift+V` (`markdown.toggle_preview`).
- **SC-002**: Typing in `Split` mode updates the rendered preview from unsaved buffer text within ~120–200ms without dropping frames or blocking input on files up to 5,000 lines.
- **SC-003**: 100% of unit tests for `is_markdown_path`, `split_frontmatter`, `extract_markdown_headings`, `slugify_heading`, and `resolve_markdown_link` (including workspace traversal rejection and unsafe URI blocking) pass in `cargo test -p tul-studio --lib`.
- **SC-004**: `tul-ctl audit --name studio` reports 0 contrast, clipping, or missing-label/ID errors across `Source`, `Split`, and `Preview` views.

---

## Assumptions

- `gpui_kit::component::text::TextView::markdown` (already used in `PluginPanel` for `UiNode::Markdown`) provides the baseline CommonMark/GFM GPUI rendering engine, avoiding introducing an external webview or duplicate Markdown parser dependency unless gaps require extension.
- Embedded raw HTML blocks inside `.mdx`/`.md` files are rendered safely as plain/escaped text or stripped rather than executed.
- Mermaid diagram image/SVG rendering inside Markdown code blocks is out of scope for v1 (fenced `mermaid` blocks render as syntax-highlighted/styled code blocks; interactive Mermaid rendering can be added as a follow-up enhancement).
