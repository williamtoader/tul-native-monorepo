# Tasks: Mermaid Diagram Rendering in TulStudio Markdown Preview

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/006-markdown-mermaid-diagrams/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/006-markdown-mermaid-diagrams/plan.md) | **Plan ID**: `P-30`

---

## Phase 1 — Core Mermaid Engine (`T-122`, Priority: P1)

- [x] **T-122**: Create `crates/tul-studio/src/studio/mermaid.rs` and export it from `crates/tul-studio/src/studio/mod.rs`:
  - `classify_mermaid_header` & complexity guards (`MAX_MERMAID_BYTES`, `MAX_MERMAID_NODES`, `MAX_MERMAID_EDGES`)
  - Parsers and layout engines for `flowchart`/`graph`, `sequenceDiagram`, `stateDiagram`/`stateDiagram-v2`, `classDiagram`, and `erDiagram`
  - `MermaidPalette::from_theme(&tul_gpui::Theme)` for theme-agnostic dark/light styling
  - Self-contained SVG emitter and BGRA `RenderImage` rasterizer + graceful parse error diagnostics
  - Unit tests in `studio::mermaid::tests`
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib studio::mermaid::tests`

## Phase 2 — `TextView::markdown` Integration & Resource Lifecycle (`T-123`, Priority: P1)

- [x] **T-123**: Integrate Mermaid block parsing, rendering, and caching into `crates/tul-studio/src/studio/panels/file_editor.rs`:
  - Wire `TextView::markdown_block_parser` and `TextView::markdown_block_renderer("mermaid", ...)` in `render_markdown_preview`
  - Implement bounded `MermaidCache` keyed by `(content_hash, theme_id, scale_factor_x100)` with background rendering on `cx.background_executor()` and ~200ms edit debouncing in `Split` mode
  - Release evicted and panel-owned `Arc<RenderImage>` instances via `cx.drop_image(...)` on eviction, theme change, and `Drop`
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`

## Phase 3 — Interactive Controls, Lightbox & Optional CLI Fallback (`T-124`, Priority: P2)

- [x] **T-124**: Add per-diagram interactive controls, zoom lightbox modal, export, and optional local `mmdc` fallback:
  - Card toolbar with `md-mermaid-toggle-source-<idx>` (Diagram/Source), `md-mermaid-copy-<idx>`, `md-mermaid-zoom-<idx>`, and `md-mermaid-export-<idx>` (PNG/SVG)
  - Lightbox overlay (`md-mermaid-lightbox`) adhering to GPUI modal invariants (`.occlude()`, scroll & mouse-down stop-propagation, `.id(...)` before `.test_support()`, zoom/pan, `Escape` close)
  - Optional `mermaid_use_cli_fallback` & `mermaid_cli_path` settings in `crates/tul-studio/src/studio/settings.rs` and argv-only background `mmdc` runner with 5s timeout
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib && DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`

## Phase 4 — Theme, Live Editing & `tul-ctl` Audit Verification (`T-125`, Priority: P2)

- [x] **T-125**: End-to-end verification across themes, live `Split` editing, malformed/oversized diagrams, and `tul-ctl`:
  - Test all 5 core diagram families, empty/malformed blocks, and theme switching (`Orbit` ↔ `Light`)
  - Exercise `md-mermaid-card-*`, `md-mermaid-toggle-source-*`, `md-mermaid-zoom-*`, and `md-mermaid-lightbox` via `tul-ctl`
  - Run `tul-ctl audit --name studio` with 0 errors and close out `P-30` (`T-122`–`T-125`) in `tul-plan`
  - **Verify**: `tul-ctl audit --name studio` passes with 0 errors and all `cargo test -p tul-studio --lib` tests pass
