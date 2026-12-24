# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `tul-gpui` / `tul-studio` / `tul-plugin-abi` / `theme-designer-rs`: reusable searchable `FontPicker` dropdown (`FontPickerItem`, `UiNode::FontPicker`) across Settings (Editor Font & Terminal Font) and Theme Designer (`font_family` / `mono_font_family`), plus Linux UI, monospace, terminal, SVG, and glyph/emoji font fallback chains (`LINUX_UI_FONT_FALLBACKS`, `LINUX_MONO_FONT_FALLBACKS`, `LINUX_GLYPH_FALLBACKS`, `Theme::with_resolved_fonts`) (`P-41`, `T-200`, `T-201`, `T-202`).
- `tul-plan`: cross-process lockfile concurrency (`NotebookStore::update_locked`), rich CLI filters, `search`, `orient`, `status --compact`, batch `task start`/`done`, `--id-only`, `waiting_review` review gates, `depends_on` DAG validation, explicit `note ack`, Spec Kit `task import`/`spec sync`/`spec check`, locked REST API + Web UI parity, and `scripts/start-tul-plan-web.sh` (`P-36`, Spec 013).
- `feedback-steer-rs`: first-party development steering plugin with `Cmd+Shift+.` binding, `ActiveContext` capture (file/cursor/selection/panel/theme), layout snapshot & PNG screenshot capture via `libdevtuls`, and one-click agent handoff (`P-38`, Spec 014).
- `tul-core` / `tul-gpui` / `tul-paint` / `tul-studio`: declarative stack layout policies (`SplitDirection`, `disableSplit`, `disabledSplitDirections`, `disableTabDrop`) enforced on `tul-studio` sidebars and `tul-paint` toolstrip (`P-37`, `T-186`, `T-189`, Spec 015).
- `tul-plugin-abi` / `tul-studio` / plugins: `UiNode::TextArea` auto-expanding multi-line input with `(submit_on_enter, secondary, shift)` submit gating, adopted in `tul-plan-rs`, `feedback-steer-rs`, and `acp-chat-go`; persistent target plan selector in `tul-plan-rs` (`P-37`, `T-187`, Spec 015).
- `tul-studio`: multi-project window management (`StudioAppRegistry`, `ProjectSession`), open-project prompt modal (`This Window` / `New Window` / `New Tab` / `Cancel`), clean project switching (`set_project_root`), and top-bar multi-project tab bar (`ide-project-tabs`) with `MergeAllProjectWindows`, `NextProjectTab`, and `PrevProjectTab` (`P-37`, `T-190`, `T-191`, Spec 015).
- `tul-studio`: integrated transparent macOS `FullSizeContentView` titlebar merging native window chrome with `ide-topbar` / `ide-project-tabs`, dynamic fullscreen inset (`78px` -> `12px`), app-owned drag/double-click zoom, OS title synchronization, and non-macOS `WindowControlArea` controls (`P-39`, Spec 016).
- Governance & SDD: `CHANGELOG.md` (Keep a Changelog 1.1.0), `boy-scout-rule` skill, PR-grade Conventional Commits 1.0.0 discipline, and SDD Constitution `v1.2.0` (`Articles I`–`VIII`).
- Licensing & public-repo notices: `THIRD_PARTY_NOTICES.md` and explicit MIT license metadata across all first-party Rust plugins and `plugins/acp-chat-go` (preserving `patches/gpui_platform_macos` under Apache-2.0).
- Documentation: overhauled root `README.md` and `crates/tul-studio/README.md` (updated `wasmi`, Go 1.25 `wasip1/wasm`, all 8 plugins, multi-project tabs, integrated titlebar), and added READMEs for `plugins/`, `specs/`, and core/UI/DevTools/DAP/CLI/lint/paint crates.

### Changed

- `tul-studio`: on Linux only, replaced the wide center command-palette button in `ide-topbar` with the interactive `AppMenuBar` and moved a compact `Search` button (`ide-topbar-palette`) into the trailing controls (`P-40`, `T-199`).
- `tul-gpui`: unified horizontal and vertical tab title rendering onto a `1:1` physical-pixel CoreText + CoreGraphics `RenderImage` pipeline on macOS (with exact `1:1` SVG fallback elsewhere), disabled LCD font-smoothing dilation to eliminate Retina bloom, applied `theme.tab_gap` to vertical strips, and matched vertical tab axis padding/close-button spacing to horizontal tabs (`P-37`, `T-188`, `T-192`, `T-193`, Spec 015).
- **BREAKING**: renamed trademarked theme IDs in `plugins/theme-pack-rs` (`monokai-pro` → `spectrum-pro`, `dracula` → `obsidian-violet`) while preserving open-source palette names; scrubbed third-party brand labels across `libdevtuls`, `tul-studio`, `acp-chat-go`, docs, specs, and `tul-plan` notebook.
- Licensing: updated root `LICENSE` copyright holder to `Wiliam-Ioan Toader` (MIT).
- Branding: renamed project from `tul-rust` (`TulRUST`) to `tul-native` (`TulNative`) across crates, plugins, documentation, specs (`specs/001-tul-native-platform`), governance files, and planning notebook.
- Repository hygiene: hardened `.gitignore`, converted hardcoded local `/Users/madnerd/tul-native` paths in `run-configs.json`, docs, specs, and notebook to relative paths, and purged tracked build artifacts (`linux-fixes-to-be-merged/`, `plugins/*/target/`), Delve `__debug_bin*` binaries, scratch exports, and personal `.tulstudio/` runtime state from `main` history.

### Removed

- **BREAKING**: removed unused 3D retro bevel fields and UI (`retro_bevel_light`, `retro_bevel_dark`, `retro_bevel_enabled`) from `tul_gpui::Theme`, `tul_plugin_abi::ThemeContribution`, `tul-studio`, and `theme-designer-rs`; existing JSON/TOML theme manifests remain compatible via serde unknown-field ignoring (`P-37`, `T-194`, Spec 015).

### Security

- `tul-studio` / `feedback-steer-rs`: enforced `is_secret_path` redaction on `ActiveContext.selection_snippet`, omitted sensitive snippets/MCP servers from captured snapshot files, and gated host snapshot/handoff APIs behind explicit `devtools_read` and `clipboard` plugin permissions (`P-38`, Spec 014).

## [0.0.4] - 2026-12-23

### Changed

- Historical pre-split baseline prior to adopting Conventional Commits 1.0.0 and Keep a Changelog 1.1.0 (see git commit `0e7846a`).
