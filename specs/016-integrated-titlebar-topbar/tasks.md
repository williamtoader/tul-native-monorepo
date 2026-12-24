---
description: "Task list for Spec 016 — Integrated Native Titlebar & IDE Top Bar"
---

# Tasks: Integrated Native Titlebar & IDE Top Bar

**Input**: Design documents from `/specs/016-integrated-titlebar-topbar/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md)

## Phase 1: Window Configuration & Integrated Header Row

- [x] Configure transparent FullSizeContentView titlebar options with centered traffic lights and app-owned drag in crates/tul-studio/src/studio/window_manager.rs [T-195]
- [x] Implement integrated titlebar drag, double-click zoom, and dynamic fullscreen traffic-light inset for single-project (ide-topbar) and multi-project (ide-project-tabs) modes in crates/tul-studio/src/studio/root.rs [T-196]
- [x] Ensure interactive top-bar controls and project tabs prevent accidental window moves/zooms and preserve all tul-ctl element IDs and popover alignment [T-197]

## Phase 2: Verification & Cross-Window Audit

- [x] Add unit tests for titlebar options, fullscreen inset collapse, and single/multi-project top-row layout, then verify with cargo test, tul-lint --strict, and live macOS inspection [T-198]
