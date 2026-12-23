# Tasks: tul-rust Platform & TulStudio IDE (Brown-Field Baseline)

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/001-tul-rust-platform/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/001-tul-rust-platform/plan.md)  
**Synced with**: `.tul-plan/notebook.json` (`./target/debug/tul-plan status`)

---

## Completed Baseline Milestones
- [x] **P-1..P-8**: Core security, CLI ergonomics, decoupling, `tul-ui`, `libdevtuls`, `tul-ctl`, `tul-mcp`, `tul-lint`, WASM plugin ABI v1 & ACP Chat PoC.
- [x] **P-13..P-25**: Style/store engine, hot-reload plugins, IDE UI overhaul, `.tulstudio` + Run Configs, `go-lang-rs`, `theme-pack-rs`, `tul-plugin-sdk` DX, event-driven PTY/LSP, intuitive Search Everywhere, 1-click native plugin debugging + Sandbox IDE.
- [x] **P-27**: Per-plugin `Arc<Mutex<WasmPluginInstance>>` + shared `wasmi::Engine`, `.gitignore` for `plugins/*/target/` + large-stage guard, CI hardening.
- [x] **P-26 (14/16 done)**: Editor Plugin ABI v2, `git-studio-rs` v2, Unified & Split Diff Viewer with tree-sitter syntax highlighting, LSP hover + `Cmd+Click` go-to-definition, `InlineText`/`VirtualBlock` rendering, LSP 3.17 Fixes/Rename/Refs UI, and Command Palette `Toggle Git Blame` gutter column.

---

## Active Remaining Backlog (Next Up)
- [ ] **T-42** `[P1]` (`P-10`): M2 (Delta) — Workspace Find & Replace with live diff preview & Document Symbol Outline.
- [ ] **T-101** `[P2]` (`P-26`): Split editor groups (vertical/horizontal), sticky scroll & minimap.
- [ ] **T-102** `[P2]` (`P-26`): Persistent Tree-sitter + SQLite symbol & cross-file reference index.
- [ ] **T-44** `[P3]` (`P-10`): M4 — Headless remote/DevContainer backend split with local 120fps GPUI frontend.
