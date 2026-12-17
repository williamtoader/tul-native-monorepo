# Technical Plan: Mermaid Diagram Rendering in TulStudio Markdown Preview

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/006-markdown-mermaid-diagrams/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/006-markdown-mermaid-diagrams/tasks.md) | **Plan ID**: `P-30` (`T-122`, `T-123`, `T-124`, `T-125`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Mermaid parsing, graph layout, and rasterization run exclusively on `cx.background_executor()` with ~200ms edit debouncing and `(content_hash, theme_id, scale_factor_x100)` LRU caching | PASS |
| **II. Capability-Sandboxed Extensibility** | Native offline renderer makes zero network requests; optional `mmdc` fallback is opt-in, invokes configured binary via argv-only `Command::new` with a 5s timeout and isolated temp dir | PASS |
| **III. Inspectable & Testable** | Stable IDs (`md-mermaid-card-<idx>`, `md-mermaid-toggle-source-<idx>`, `md-mermaid-copy-<idx>`, `md-mermaid-zoom-<idx>`, `md-mermaid-export-<idx>`, `md-mermaid-lightbox`), `.test_support()` after `.id(...)`, `.label(...)` + `.min_w(px(22.0))`, unit tests in `studio::mermaid::tests` | PASS |
| **IV. Spec-First & Unified Tracking** | `specs/006-markdown-mermaid-diagrams/{spec.md, plan.md, tasks.md}` synced with `tul-plan` Plan `P-30` and Tasks `T-122`–`T-125` | PASS |
| **V. GPUI UI & Resource Invariants** | Zoom lightbox modal calls `.occlude()`, `.on_scroll` stop-propagation, and `.on_mouse_down` stop-propagation; evicted/dropped `RenderImage`s call `cx.drop_image(...)`; inline cards respect `.flex_none()` inside scroll containers | PASS |
| **VI. Verification Before Completion** | `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict`, and live `tul-ctl audit --name studio` across themes and zoom lightbox | PASS |

---

## Technical Context & Architecture

1. **Markdown AST Block Interception (`gpui_kit::component::text::TextView`)**:
   - In `FileEditorPanel::render_markdown_preview` (`crates/tul-studio/src/studio/panels/file_editor.rs`), attach `.markdown_block_parser(...)` and `.markdown_block_renderer("mermaid", ...)` to `TextView::markdown`.
   - `markdown_block_parser` inspects `markdown::mdast::Node::Code(code)` where `code.lang.as_deref().is_some_and(|l| l.eq_ignore_ascii_case("mermaid"))`, returning `Some(MarkdownNode)` tagged `"mermaid"` carrying the block source and deterministic hash/index.
   - `markdown_block_renderer("mermaid", ...)` renders a themed `div` card (`md-mermaid-card-<idx>`) looking up `(content_hash, theme_id, scale_factor_x100)` in the panel's `MermaidCache`:
     - Cache hit (`Ready`): displays the `img(...)` backed by `Arc<RenderImage>` constrained to container width (`max_w_full()`, aspect-preserved) plus toolbar controls (`Diagram | Source`, `Copy`, `Zoom`, `Export`).
     - Cache hit (`Error` / `Unsupported`): displays an inline diagnostic banner + syntax-styled/monospaced raw Mermaid source.
     - Cache miss: displays a compact placeholder (`"Rendering Mermaid diagram…"`) and triggers background render if not already in-flight.

2. **Native Offline Mermaid Engine (`crates/tul-studio/src/studio/mermaid.rs`)**:
   - **Header & Guardrails**: `classify_mermaid_header(src) -> MermaidDiagramKind`, complexity guards (`MAX_MERMAID_BYTES = 32 * 1024`, `MAX_MERMAID_NODES = 200`, `MAX_MERMAID_EDGES = 300`).
   - **Parser & Layout**:
     - `flowchart` / `graph` (`TD`/`TB`/`LR`/`RL`/`BT`): layered Sugiyama-style topological rank assignment, barycenter crossing reduction, subgraph bounding boxes, orthogonal/curved edge routing with arrowhead placement and edge label pills.
     - `sequenceDiagram`: participant header/footer boxes, vertical lifelines, ordered message arrows (solid/dashed/async), activation bars, `loop`/`alt`/`opt`/`note` frames.
     - `stateDiagram` / `stateDiagram-v2`: `[*]` start/end circles, rounded state boxes, composite state containers, transition arrows with labels.
     - `classDiagram`: 3-compartment UML boxes (name, fields, methods), inheritance/composition/aggregation/dependency markers.
     - `erDiagram`: entity boxes with attribute rows and crow's-foot cardinality connectors (`||--o{`, `}o--||`, etc.).
   - **Theme Palette & Rendering**:
     - `MermaidPalette::from_theme(theme: &tul_gpui::Theme)` maps `bg_panel`, `bg_editor`, `bg_header`, `border`, `border_active_stack`, `text_primary`, `text_secondary`, and `accent` to crisp contrast-checked diagram colors.
     - Emits clean self-contained SVG (reusable directly for `.svg` export!) and rasterizes to BGRA `RenderImage` at `scale_factor` (via `resvg`/`tiny-skia` or `usvg` crate evaluated during `T-122` for minimal binary footprint & offline build compatibility).

3. **Interactive Controls & Lightbox Modal (`crates/tul-studio/src/studio/panels/file_editor.rs`)**:
   - Per-block state tracked in `MermaidCache`: `source_visible: HashSet<u64>` (toggle Diagram/Source), `copied_hash: Option<u64>` feedback, and `lightbox: Option<MermaidLightboxState>` (`content_hash`, `zoom: f32`, `pan: (f32, f32)`).
   - `md-mermaid-lightbox` renders as an `absolute().inset_0()` backdrop with `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`, containing a modal card with `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`, zoom `-` / `100%` / `+` buttons, drag-to-pan, and `Escape` / `Close` button.
   - Export button triggers native file save prompt (`cx.prompt_for_new_path`) writing `.svg` or `.png` on a background thread.

4. **Optional Local `mmdc` Fallback (`crates/tul-studio/src/studio/settings.rs` & `mermaid.rs`)**:
   - Opt-in `StudioSettings` fields: `mermaid_use_cli_fallback: bool` (default `false`) and `mermaid_cli_path: Option<String>`.
   - Invoked only for `MermaidDiagramKind::Unsupported(_)` when enabled, via `std::process::Command::new(cli_path)` (no shell), writing input to a unique temp `.mmd` file, reading output `.svg`/`.png` with a 5s timeout, and removing temp files on completion or error.

---

## Exact File Scope

- `crates/tul-studio/src/studio/mermaid.rs` *(new)* — Mermaid diagram classifier, parsers (`flowchart`, `sequence`, `state`, `class`, `er`), layout engine, `MermaidPalette`, SVG + BGRA `RenderImage` generator, complexity guards, optional `mmdc` runner, and unit tests.
- `crates/tul-studio/src/studio/mod.rs` — Export `pub mod mermaid;`.
- `crates/tul-studio/src/studio/panels/file_editor.rs` — `TextView::markdown_block_parser` + `markdown_block_renderer("mermaid", ...)`, `MermaidCache` + `cx.drop_image()` lifecycle, background render scheduling, card toolbar (`Toggle Source`, `Copy`, `Zoom`, `Export`), and `md-mermaid-lightbox` modal.
- `crates/tul-studio/src/studio/settings.rs` *(plus settings UI section if needed)* — Optional `mermaid_use_cli_fallback` and `mermaid_cli_path` settings.
- `Cargo.toml` / `crates/tul-studio/Cargo.toml` *(if `resvg` / `tiny-skia` is added for SVG-to-BGRA rasterization)* — Verify offline/lockfile availability before adding any crate.

---

## Verification Strategy

1. **Unit Tests**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib studio::mermaid::tests` covering all 5 diagram families, header classification, malformed syntax error handling, complexity limits, SVG output validity, and BGRA `RenderImage` generation.
2. **Full Lib & Lint**:
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`
3. **Live UI & Audit Verification**: Launch `tul-studio`, open a Markdown file with multiple Mermaid diagrams, test `Preview` / `Split`, theme switching (`Orbit` / `Light`), `Diagram | Source` toggle, `Zoom` lightbox modal, and run `tul-ctl audit --name studio` with 0 errors.
