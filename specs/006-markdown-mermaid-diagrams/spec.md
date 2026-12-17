# Feature Specification: Mermaid Diagram Rendering in TulStudio Markdown Preview

**Feature Branch**: `006-markdown-mermaid-diagrams`  
**Created**: 2026-12-16  
**Status**: Draft  
**Linked Plan / Tasks**: `P-30` / `T-122`, `T-123`, `T-124`, `T-125`  
**Follow-up to**: [003-markdown-preview](../003-markdown-preview/spec.md) (`P-29`)  
**Input**: User question & request: "is mermaid supported in markdown view? if not create a spec"

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Inline Mermaid Rendering in Preview & Split Modes (Priority: P1)

As a developer reading or authoring architecture documents in TulStudio, I want fenced ` ```mermaid ` code blocks inside `.md`, `.markdown`, and `.mdx` files to render inline as crisp, theme-aware diagrams in **Preview** and **Split** modes, so I can read and iterate on diagrams directly inside `FileEditorPanel` without exporting to a browser or external viewer.

**Why this priority**: Core value of the feature. Without inline rendering of ` ```mermaid ` blocks and theme integration inside `TextView::markdown`, Mermaid remains plain code text.

**Independent Test**: Open a Markdown document containing a ` ```mermaid ` flowchart in `FileEditorPanel`, switch to `Preview` and `Split` modes, confirm the diagram renders visually instead of a raw code block, edit a node label in `Split` mode, and verify the diagram updates from the unsaved buffer within ~200ms without dropping frames.

**Acceptance Scenarios**:

1. **Given** a Markdown file containing one or more ` ```mermaid ` fenced blocks is opened in `Preview` or `Split` mode, **When** `FileEditorPanel` renders the preview, **Then** each `mermaid` block is intercepted via `TextView::markdown_block_parser` and rendered inline as a diagram card (`md-mermaid-card-<idx>`) rather than a generic code fence.
2. **Given** a Markdown file is open in `Split` mode, **When** I edit text inside a ` ```mermaid ` block (without saving to disk), **Then** the diagram re-renders asynchronously off the UI thread after a ~200ms debounce and updates seamlessly using the cached `RenderImage` / canvas surface.
3. **Given** TulStudio's active theme switches (e.g., `Orbit` dark ↔ `Pro Light` ↔ `Phosphor Terminal` ↔ `90's Workstation`), **When** the preview re-renders, **Then** diagram backgrounds, node fills, borders, edge strokes, and text labels automatically adapt to the active `Theme` tokens without restarting or manual refresh.

---

### User Story 2 — Core Diagram Coverage & Graceful Error Fallback (Priority: P1)

As an engineer documenting systems and protocols, I want native offline rendering for the core Mermaid diagram families (`flowchart`/`graph`, `sequenceDiagram`, `stateDiagram`/`stateDiagram-v2`, `classDiagram`, and `erDiagram`), and clean inline error diagnostics when a diagram has syntax errors or uses an unsupported family, so broken blocks while typing never crash or blank out the rest of the document.

**Why this priority**: Architecture docs in `tul-rust` (and standard engineering specs) rely predominantly on flowcharts, sequence diagrams, state machines, class diagrams, and ER diagrams; graceful error fallback is mandatory for live `Split` editing where syntax is momentarily invalid between keystrokes.

**Independent Test**: Render a test Markdown file containing all 5 core Mermaid diagram types plus 1 syntactically invalid `mermaid` block and 1 empty `mermaid` block; verify the 5 valid diagrams render cleanly, the invalid block shows an inline diagnostic banner + raw source fallback, and surrounding Markdown prose renders normally.

**Acceptance Scenarios**:

1. **Given** a valid `flowchart` / `graph` (`TD`, `LR`, `BT`, `RL`), `sequenceDiagram`, `stateDiagram` / `stateDiagram-v2`, `classDiagram`, or `erDiagram` block, **When** rendered in `Preview` or `Split` mode, **Then** nodes, labels, subgraphs/participants, directional arrowheads, and edge labels lay out cleanly with readable contrast and zero overlapping text.
2. **Given** a ` ```mermaid ` block with a syntax error (e.g., mid-edit in `Split` mode) or an empty body, **When** rendered, **Then** the card displays a non-intrusive inline diagnostic banner (line/reason when available) above the collapsible raw Mermaid source, and if a previous valid render exists for that block index during live editing, optionally keeps or gracefully transitions without flickering or panicking.
3. **Given** a ` ```mermaid ` block using an unsupported diagram type (e.g., `gantt`, `mindmap`, `gitGraph`, `timeline`) when no CLI fallback is enabled, **When** rendered, **Then** the card clearly indicates `"Unsupported Mermaid diagram type: <kind>"` and displays the syntax-highlighted raw Mermaid source.

---

### User Story 3 — Interactive Diagram Controls (Source Toggle, Copy, Zoom Lightbox, Export) (Priority: P2)

As a reader reviewing complex architecture diagrams, I want per-diagram controls to toggle between Diagram and Source view, copy the Mermaid source, open a pan/zoom lightbox modal for large diagrams, and export the rendered diagram as PNG or SVG, so I can inspect dense graphs and reuse diagrams easily.

**Why this priority**: Complex system flowcharts and sequence diagrams can exceed the narrow width of a `Split` pane; zoom/pan, source toggle, copy, and export make the feature genuinely productive.

**Independent Test**: Click the Diagram/Source toggle (`md-mermaid-toggle-source-0`), Copy (`md-mermaid-copy-0`), Zoom (`md-mermaid-zoom-0`), and Export (`md-mermaid-export-0`) controls on a rendered diagram card; verify each action behaves deterministically and the Zoom modal closes on `Escape` or backdrop click while isolating scroll events.

**Acceptance Scenarios**:

1. **Given** a rendered Mermaid card (`md-mermaid-card-<idx>`), **When** I click `Source` (`md-mermaid-toggle-source-<idx>`), **Then** the card switches in-place to show the raw Mermaid source without altering the underlying file; clicking `Diagram` restores the rendered visual.
2. **Given** a rendered Mermaid card, **When** I click `Copy` (`md-mermaid-copy-<idx>`), **Then** the block's raw Mermaid source is copied to the system clipboard and brief visual feedback is shown.
3. **Given** a rendered Mermaid card, **When** I click `Zoom` (`md-mermaid-zoom-<idx>`), **Then** an overlay lightbox modal opens with `.occlude()` and scroll/click isolation, supporting zoom in/out/reset (`+`, `-`, `100%`, wheel/drag pan) and closing on `Escape` or `Close` (`md-mermaid-lightbox-close`).
4. **Given** a rendered Mermaid card, **When** I click `Export` (`md-mermaid-export-<idx>`), **Then** a native save dialog exports the diagram as `.svg` or `.png` (rasterized at crisp 2× Retina scale).

---

### User Story 4 — Optional Local `mmdc` CLI Fallback for Extended Diagram Types (Priority: P3)

As a power user who has `@mermaid-js/mermaid-cli` (`mmdc`) installed locally and occasionally authors `gantt`, `mindmap`, `gitGraph`, or `timeline` diagrams, I want an opt-in setting to delegate unsupported diagram types to a local `mmdc` binary on a background thread, so I can view extended Mermaid types offline without introducing a bundled Chromium/Node runtime into TulStudio.

**Why this priority**: Keeps TulStudio's binary lean and zero-network by default while offering an escape hatch for the long tail of Mermaid diagram families.

**Independent Test**: Enable `mermaid_use_cli_fallback` in `StudioSettings` pointing to a mock or real `mmdc` executable, open a `.md` file containing a `gitGraph` block, confirm `mmdc` executes via `cx.background_executor()` with a temp file and timeout (never shell interpolation), and verify the output renders inline.

**Acceptance Scenarios**:

1. **Given** `mermaid_use_cli_fallback` is disabled (default), **When** any Markdown file is previewed, **Then** TulStudio spawns zero external processes and makes zero network requests.
2. **Given** `mermaid_use_cli_fallback` is enabled with a configured `mermaid_cli_path`, **When** a diagram type unsupported by the native renderer is encountered, **Then** TulStudio invokes the configured binary directly via `Command::new` (argv-only, no shell), enforces a hard timeout (e.g., 5s), cleans up temporary files, and caches the resulting raster/SVG output.

---

### Edge Cases

- **Empty or whitespace-only `mermaid` block**: Displays a clean muted hint (`"Empty Mermaid diagram"`) without crashing or spawning background work.
- **Unclosed ` ```mermaid ` fence while typing**: Handled gracefully by the Markdown parser as a regular unclosed code block until the closing fence is typed, or parsed safely without panics.
- **Oversized diagram (>200 nodes, >150 edges, or >32 KB single block)**: Enforces node/edge/byte bounds with an explicit `"Diagram exceeds complexity limit"` fallback notice + raw source view so layout/rasterization cannot stall memory or CPU.
- **High-DPI / Retina displays**: Rasterized `RenderImage` surfaces scale by `window.scale_factor()` (cached per `(content_hash, theme_id, scale_factor_x100)`) so lines and labels stay razor-sharp on 1× and 2× displays.
- **Tab / panel disposal & cache eviction**: All `Arc<RenderImage>` instances evicted from the LRU cache or dropped on `FileEditorPanel::drop` MUST call `cx.drop_image(...)` to prevent GPU texture leaks.
- **Security & isolation**: Zero remote CDN fetches (`cdn.jsdelivr.net` etc. are strictly forbidden); no `<script>` or HTML `<foreignObject>` execution; optional `mmdc` invocation uses argv-only `Command::new` (never `sh -c`) and rejects relative/untrusted workspace-local binaries unless explicitly configured in user `StudioSettings`.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Custom Markdown Block Hook)**: `FileEditorPanel` MUST integrate Mermaid block detection into `TextView::markdown` using `markdown_block_parser` (matching fenced code blocks with language `mermaid`, case-insensitive) and `markdown_block_renderer("mermaid", ...)` so Mermaid blocks render inline alongside surrounding GFM prose, headings, lists, and tables.
- **FR-002 (Native Offline Renderer)**: `crates/tul-studio/src/studio/mermaid.rs` MUST implement a self-contained, zero-network Mermaid parser, layout engine, and renderer supporting `flowchart` / `graph` (`TD`/`TB`, `LR`, `RL`, `BT`, node shapes `[rect]`, `(round)`, `{diamond}`, `((circle))`, `([stadium])`, subgraphs, and labeled edges `-->`, `---`, `-.->`, `==>`), `sequenceDiagram` (participants/actors, sync/async/dashed messages, activations, `loop`/`alt`/`note` blocks), `stateDiagram` / `stateDiagram-v2` (states, `[*]` start/end, transitions, composite states), `classDiagram` (classes, fields/methods, inheritance/composition/association arrows), and `erDiagram` (entities, attributes, cardinality connectors).
- **FR-003 (Theme-Aware Palette)**: Diagram styling (canvas background, node fill/stroke, subgraph fill, edge stroke, arrowhead fill, label foreground, error banner) MUST derive strictly from `tul_gpui::Theme` tokens (`crates/tul-gpui/src/theme.rs`) without theme-name branching.
- **FR-004 (Async Background Rendering & Caching)**: Diagram parsing, layout, and `RenderImage` rasterization MUST execute off the UI thread on `cx.background_executor()`, debounced (~200ms) during live edits and cached in a bounded LRU cache keyed by `(content_hash, theme_id, scale_factor_x100)`.
- **FR-005 (Image Resource Lifecycle)**: Every `RenderImage` evicted from the Mermaid cache or owned by a closed `FileEditorPanel` MUST be released via `cx.drop_image(...)` (matching TulStudio's GPUI resource cleanup invariant).
- **FR-006 (Interactive Card Controls)**: Every rendered Mermaid card MUST provide stable inspectable controls (`md-mermaid-card-<idx>`, `md-mermaid-toggle-source-<idx>`, `md-mermaid-copy-<idx>`, `md-mermaid-zoom-<idx>`, `md-mermaid-export-<idx>`) supporting Diagram/Source toggle, clipboard copy, zoom/pan lightbox modal (`md-mermaid-lightbox`), and PNG/SVG file export.
- **FR-007 (Graceful Diagnostics)**: Parse errors, unsupported diagram types, and complexity-limit overflows MUST render an inline muted/warning diagnostic banner plus raw Mermaid source fallback inside the card without breaking surrounding Markdown rendering.
- **FR-008 (Optional Local CLI Fallback)**: `StudioSettings` MAY expose `mermaid_use_cli_fallback: bool` (default `false`) and `mermaid_cli_path: Option<String>` to render unsupported diagram families via a local `mmdc` binary on `cx.background_executor()` with timeout and temp-file cleanup.

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: `FileEditorPanel::render` MUST never parse, lay out, or rasterize Mermaid diagrams synchronously on the UI thread; cache misses render a compact themed loading placeholder until the background task completes.
- **NFR-002 (GPUI Overlay & Scroll Invariants)**: The Mermaid zoom lightbox modal MUST call `.occlude()`, `.on_scroll(|_, _, cx| cx.stop_propagation())`, and `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` on its card; inline diagram cards inside `file-editor-md-preview` MUST preserve `.flex_none()` sizing with zero horizontal overflow outside the preview column.
- **NFR-003 (Inspectability & Audit Compliance)**: All Mermaid card buttons, toggles, and lightbox controls MUST chain `.id(...)` before `.test_support()`, provide `.label(...)` and `.min_w(px(22.0))` on compact/icon controls, and pass `tul-ctl audit --name studio` with 0 errors.
- **NFR-004 (Verification & Lint)**: `cargo test -p tul-studio --lib` and `cargo run -p tul-lint -- --strict` MUST pass with zero new errors or warnings.

### Key Entities

- **`MermaidDiagramKind`**: Enum `{ Flowchart, Sequence, State, Class, Er, Unsupported(String) }` identifying the diagram family from the block header.
- **`MermaidBlock`**: Struct `{ index: usize, kind: MermaidDiagramKind, source: String, content_hash: u64 }` representing an extracted ` ```mermaid ` fenced block passed through `TextView::markdown_block_parser`.
- **`MermaidRenderKey`**: Struct `{ content_hash: u64, theme_id: ThemeId, scale_factor_x100: u16 }` serving as the LRU cache key.
- **`MermaidRenderResult`**: Enum `{ Ready { image: Arc<RenderImage>, svg: String, width: u32, height: u32 }, Error { message: String }, Unsupported { kind: String } }`.
- **`MermaidCache`**: Bounded per-panel (or shared) LRU cache storing `MermaidRenderKey -> MermaidRenderResult` plus per-block UI state (`show_source`, active `zoom_block_idx`, zoom scale, pan offset).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Opening a Markdown document (including [tul-studio-architecture.html](file:///Users/madnerd/tul-rust/docs/tul-studio-architecture.html) diagrams ported to `.md`, or a spec with flowchart + sequence + state + class + ER blocks) in `Preview` or `Split` mode renders all 5 core Mermaid diagram types inline with crisp typography and theme-matched colors.
- **SC-002**: Typing inside a ` ```mermaid ` block in `Split` mode updates the diagram within ~200–350ms without UI frame drops, and transient syntax errors while typing display inline diagnostics without crashing or clearing valid surrounding prose.
- **SC-003**: 100% of unit tests in `studio::mermaid::tests` (header classification, flowchart/sequence/state/class/ER parsing & layout bounds, complexity cap enforcement, SVG/raster output, and error diagnostics) pass in `cargo test -p tul-studio --lib`.
- **SC-004**: `tul-ctl audit --name studio` reports 0 errors across `Preview`, `Split`, Diagram/Source toggle, and Zoom lightbox states.

---

## Assumptions

- `gpui_kit::component::text::TextView::markdown_block_parser` and `TextView::markdown_block_renderer` (verified present in `gpui-component` 0.12.0) allow intercepting fenced `mermaid` code AST nodes cleanly without replacing `TextView::markdown`.
- Native offline rendering targets SVG/vector generation (or direct `tiny-skia` / `resvg` rasterization to BGRA `RenderImage`) so diagrams work offline in sandboxed environments and export cleanly to both `.svg` and `.png`.
- Note on `specs/003-markdown-preview/spec.md`: `003-markdown-preview` explicitly deferred Mermaid diagram rendering to a follow-up enhancement; this spec (`006-markdown-mermaid-diagrams`) defines that enhancement.
