# Feature Specification: Workspace Find & Replace with Live Diff Preview & Document Symbol Outline

**Feature Branch**: `002-find-replace-and-outline`  
**Created**: 2026-12-16  
**Status**: In Progress  
**Linked Plan / Task**: `P-10` / `T-42`

---

## User Scenarios & Testing

### User Story 1 — Workspace Find & Replace with Live Diff Preview (Priority: P1)
As a developer, I want a dedicated **Search & Replace** panel (`Cmd+Shift+H`) where I can search across the workspace (optionally scoped to a folder, case-sensitive, or whole-word), preview before/after line diffs or open a full `.diff` tab, and apply replacements per-file or across all matching files.

**Acceptance Scenarios**:
1. **Given** `SearchReplacePanel` is open, **When** I type a query and replacement, **Then** `preview_workspace_replace` runs on `cx.background_executor()` with epoch cancellation and displays per-file match counts and before/after line previews.
2. **Given** a file has matches, **When** I click **Diff**, **Then** a unified diff opens in `FileEditorPanel` (with syntax highlighting).
3. **Given** I click **Replace** on a file or **Replace All**, **When** replacements are written to disk, **Then** `ProjectSearchIndex::reindex_file` updates the index and the preview refreshes.

### User Story 2 — Document Symbol Outline (Priority: P1)
As a developer, I want a toggleable **Outline** sidebar in `FileEditorPanel` showing all functions, structs, enums, traits, classes, and constants in the active file, highlighting the symbol at the caret and jumping to any symbol on click.

**Acceptance Scenarios**:
1. **Given** a source file is open, **When** I click **Outline** in the editor toolbar, **Then** a `220px` right-hand sidebar lists extracted symbols with kind badges and line numbers.
2. **Given** the Outline is open, **When** I click a symbol, **Then** the editor scrolls to and focuses that line.

---

## Requirements
- **FR-001**: `search.rs` MUST provide `replace_in_line`, `preview_workspace_replace`, and `apply_workspace_replace` with `case_sensitive`, `whole_word`, and `dir_filter` options.
- **FR-002**: `SearchReplacePanel` MUST be registered as `"search_replace"` in the Left stack, menu, and Command Palette (`Cmd+Shift+H`).
- **FR-003**: `FileEditorPanel` MUST provide a toggleable `Outline` sidebar powered by `extract_symbols_from_str`.
- **NFR-001**: All workspace scanning and file replacement MUST run off the GPUI UI thread (`cx.background_executor()`).
