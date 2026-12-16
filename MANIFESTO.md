# The `tul` Manifesto: A Next-Gen Desktop Userspace

> **Desktop software should be fast enough to feel like thought, inspectable enough to debug itself, and composable enough that humans and AI agents share the exact same workspace.**

`tul-rust` began as a deterministic docking engine (`tul-core`), a GPUI renderer (`tul-gpui`), and a live DevTools suite (`libdevtuls`, `tul-studio`, `tul-ctl`). It is evolving into something larger: the core developer experience and system UI toolkit for a modern, GPU-accelerated desktop userspace — powering everything from **desktop shells, settings apps, and file managers** to **media editors and enterprise IDEs**.

These eight tenets govern every crate, pixel, protocol, and line of code we ship.

---

## I. Native Speed Is Respect for Human Attention
Every 100ms of Electron startup lag, frame hitch, or layout stutter taxes human flow. We build on **Rust + GPU-accelerated GPUI**, targeting 120fps responsiveness, sub-second CLI tooling, and zero UI-thread blocking I/O. Performance is not an optimization phase at the end; it is a baseline UX contract enforced statically (`tul-lint`) and measured continuously (`tul-studio` Perf Profiler).

## II. Every Window Is Inspectable by Birthright
Web developers never ship blind — they have DOM trees, box-model overlays, contrast checkers, and Playwright traces. Native desktop apps deserve the same birthright. Every `tul` application embeds **`libdevtuls`**: live layout/render trees, automated hit-target and WCAG contrast audits, deterministic JS/TS automation, and DAP/LSP introspection. If a window renders pixels, a human or agent can inspect, audit, and verify it.

## III. One System Toolkit, Every Density
A single design language should unify the **Desktop Shell**, **Settings**, **File Manager**, **Media Editors**, and **IDEs** without forcing them into one cramped or bloated mold. `tul-ui` separates into three clean layers:
- **Layer 0 (Tokens & Surfaces):** Semantic surface roles (including color-neutral media chrome and shell vibrancy) and **three calibrated densities**: `Shell` (`36px`), `Comfortable` (`30px`), and `Compact` (`24px`).
- **Layer 1 (`tul-ui` Core):** Domain-agnostic primitives (toolbars, virtualized lists/trees/grids, inspector rows, command palettes, status bars, dialogs, AccessKit semantics) with zero app-specific leakage.
- **Layer 2 (Domain Kits):** Optional specialized kits (`tul-ui-shell`, `tul-ui-media`, `tul-ui-dev`) built atop Layer 1.

## IV. Spatial Memory & Unwritten Pro-App Ergonomics
Great desktop software feels effortless because it honors the unwritten contracts of IntelliJ, Figma, Blender, and VS Code:
- **Zero layout shift:** Fixed icon slots and tabular numerals prevent controls from jumping during live updates.
- **Escape-hatch discipline:** Every drag cancels on `Escape`; every modal or popover dismisses on `Escape` and backdrop click.
- **Reversibility over interruption:** Prefer instant Undo and non-blocking toasts over modal "Are you sure?" roadblocks.
- **Honest status bars:** Background builds, indexing, and agent runs live in thin, cancellable status strips — never frozen frames.
- **Muscle-memory idioms:** Middle-click closes tabs, double-click maximizes or resets splits, right-click opens scoped context menus.

## V. Capability-Sandboxed Extensibility
An IDE or desktop shell is only as alive as its ecosystem, but plugins must never crash the host or silently exfiltrate user data. Our **WASM Plugin API** (`tul-plugin-abi` + `tul-plugin-host`) runs untrusted extensions in fuel-metered, memory-capped sandboxes with explicit `plugin.toml` capabilities (themes, settings, menus, `tool_runners`, scoped `UiNode` tabs). Write plugins in **Rust, Go, or TypeScript** — if a plugin traps, only its tab degrades.

## VI. Human + Agent Co-Design
We do not bolt AI on as a gimmick, nor do we force agents into brittle screen-scraping loops. Every surface exposes typed, deterministic protocols:
- **ACP (Agent Client Protocol)** for collaborative AI workflows inside the IDE.
- **MCP (`tul-mcp`)** for stateful, RAII-cleaned tool execution.
- **SARIF 2.1.0, JUnit XML & NDJSON traces** for CI and deterministic fault-injection replay (`tul-proto-lab`).
When an interface is clear, typed, and inspectable, both humans and AI agents become 10× more effective.

## VII. Modularity Without Monoliths
Architecture stays clean through strictly acyclic layering:
`tul-core` (pure layout) → `tul-gpui` (docking + themes) → `tul-ui` (system UI primitives) → apps (`tul-studio`, `tul-paint`, shell, settings, files).
Meanwhile, CLI, CI, DAP, lint, planning, and MCP crates (`tul-ctl`, `tul-dap`, `tul-lint`, `tul-plan`, `tul-mcp`) carry **zero GUI dependencies**, keeping builds fast and headless automation rock-solid.

## VIII. Verification Over Hope
We do not rely on "it looks fine on my screen":
- **Mutation fuzzing** (`tul-layout-fuzz`) stress-tests thousands of layout transitions against strict invariants.
- **Static analysis** (`tul-lint`) catches GPUI/Taffy footguns before code ever runs.
- **Visual & geometry matrices** (`tul-ctl matrix` + `audit --contrast`) verify every theme × viewport combination.
- **Unified planning** (`tul-plan`) keeps plans, root causes, decisions, and verification proofs in one shared notebook for humans and agents alike.
