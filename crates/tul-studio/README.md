# TulStudio — GPUI Sandbox & Playwright-Style Test Suite

**TulStudio** (`tul-studio`) is a desktop testing studio and Rust automation library for [GPUI](https://www.gpui.dev/) applications built on `tul-gpui`, `tul-core`, and `gpui-kit`. It launches GPUI applications in isolated OS subprocesses, inspects live widget trees, dispatches real GPUI pointer/keyboard events, resizes native windows, captures offscreen Metal PNG screenshots, and lets you author tests either interactively in the Studio GUI or programmatically in Rust with a Playwright-style `Page` / `Locator` / `expect` API.

---

## Architecture

```text
┌───────────────────────────────────────────────────────────┐
│        TulStudio Desktop App  OR  `cargo test`            │
│  • 7 docked TulRUST panels (Preview, Inspector, Script,   │
│    Rust Codegen, Trace, Console, Sandbox Launcher)        │
│  • `SandboxSession`, `Page`, `Locator`, `expect(...)`     │
│  • Localhost TCP server on 127.0.0.1:0 + UUIDv4 token     │
└──────────────────────────▲────────────────────────────────┘
                           │ NDJSON over loopback TCP
                           │ (Hello / Request / Response / Event)
┌──────────────────────────▼────────────────────────────────┐
│              Sandboxed GPUI Subprocess                    │
│  • `tul_studio::agent::attach_if_env(cx)`                 │
│  • `StudioOverlayPlugin` (`RootPlugin`):                  │
│      - Pick Locator hover & click overlay                 │
│      - Record mode click + keystroke capture              │
│      - Playback highlight bounding boxes                  │
│  • `gpui-base` `test_support` snapshots & text queries    │
│  • Native window resize + Metal `render_to_image()` PNG   │
└───────────────────────────────────────────────────────────┘
```

- **Out-of-process sandboxing**: Target GPUI apps run in their own OS process and native OS window. A crash, panic, or layout glitch in the target app never crashes TulStudio or the test runner.
- **Zero overhead in normal runs**: `tul_studio::agent::attach_if_env(cx)` checks `TUL_STUDIO_ADDR` and `TUL_STUDIO_SESSION` and immediately returns `false` when unset.
- **Loopback + token authentication**: `SandboxSession::launch` binds `127.0.0.1:0` and generates a per-session UUIDv4 token. Incoming TCP connections must send a matching `WireMessage::Hello` (`protocol_version == 1`) before any RPC is accepted.

---

## Quick Start

### 1. Build Workspace Binaries

`SandboxSession` and TulStudio's launcher prefer prebuilt sibling binaries in `target/debug/` before falling back to `cargo run`. Build the workspace first so all target apps (`tul-studio-demo-app`, `tul-demo`, `tul-paint`) launch immediately:

```bash
cargo build --workspace
```

### 2. Launch TulStudio GUI

```bash
cargo run -p tul-studio --bin tul-studio
```

Inside TulStudio:
1. Select **Sandbox Demo App** (or **TulRUST Demo**, **TulPaint**, or **Custom Command**) in the left **Sandbox** panel.
2. Click **Launch**. A native OS window opens for the target app, and **Live Preview** + **Inspector & Locators** populate automatically.
3. Click **Run Active Script** to execute the default `Demo App — Profile Form Flow` script and inspect step timings and screenshots in **Test Trace**.

### 3. Launch the Built-In Demo Target Standalone

```bash
cargo run -p tul-studio --bin tul-studio-demo-app
```

---

## Instrumenting Your GPUI App

To make any GPUI Kit application testable by TulStudio:

### 1. Add `tul-studio` and Enable `gpui-kit/test-support`

```toml
[dependencies]
gpui-kit = { version = "0.11.0", features = ["test-support"] }
tul-studio = { path = "../tul-studio" } # or workspace = true
```

### 2. Attach the Agent at Startup

Call `tul_studio::agent::attach_if_env(cx)` immediately after `gpui_kit::init(cx)` and open your windows through `gpui_kit::open_window(...)` so `Root` and `StudioOverlayPlugin` mount automatically:

```rust
use gpui_kit::{App, AppContext, WindowOptions};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            tul_studio::agent::attach_if_env(cx);

            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| MyAppView::new(window, cx))
            })
            .expect("failed to open window");
        });
}
```

### 3. Annotate Custom Elements for Inspection

Built-in `gpui-component` widgets (`Button`, `Checkbox`, `Switch`, `Input`, `Editor`, etc.) already emit `test_support` metadata. For custom `div()` elements that you want to locate or assert on, attach `.id(...)`, `.test_support()`, and (for readable text assertions) `.test_text(...)`:

```rust
use gpui_kit::base::TestTextExt as _;
use gpui_kit::{div, InteractiveElement, ParentElement, TestSupportExt as _};

div()
    .id("status-banner")
    .test_support()
    .child(div().test_text(status.clone()).child(status))
```

---

## Rust Playwright API (`Page`, `Locator`, `expect`)

Write end-to-end tests in standard Rust `#[test]` functions using `SandboxSession`, `Page`, `Locator`, and `expect`:

```rust
use std::time::Duration;
use tul_studio::{expect, LaunchConfig, SandboxSession};

#[test]
fn profile_form_flow() -> Result<(), String> {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(5)),
    )?;

    let page = session.page();

    expect(page.get_by_id("submit-btn")).to_be_disabled()?;

    page.get_by_id("name-input").fill("Ada Lovelace")?;
    page.get_by_id("email-input").fill("ada@analytical.org")?;
    page.get_by_id("terms-checkbox").click()?;

    expect(page.get_by_id("terms-checkbox")).to_be_checked()?;
    expect(page.get_by_id("submit-btn")).to_be_enabled()?;
    page.get_by_id("submit-btn").click()?;

    expect(page.get_by_id("status-banner"))
        .to_contain_text("Saved Ada Lovelace (ada@analytical.org)")?;

    page.resize(820.0, 620.0)?;
    expect(page.get_by_id("viewport-readout")).to_contain_text("820x620")?;

    let png = page.screenshot_png()?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    session.shutdown();
    Ok(())
}
```

### `LaunchConfig` & `SandboxSession`

| Method | Description |
| --- | --- |
| `LaunchConfig::binary(path)` | Launch a compiled executable directly (20s startup timeout, 5s default action timeout). |
| `LaunchConfig::cargo_bin(pkg, bin)` | Launch via `cargo run -p <pkg> --bin <bin>` (60s startup timeout). |
| `LaunchConfig::command(prog, args)` | Launch an arbitrary command and argument list. |
| `resolve_workspace_binary(pkg, bin)` | Uses sibling binary next to `current_exe()` when present, falling back to `cargo_bin`. |
| `.with_viewport(w, h)` | Sets `TUL_STUDIO_VIEWPORT` so the target window resizes on mount. |
| `.with_working_dir(dir)` / `.with_env(k, v)` | Sets child process working directory and extra environment variables. |
| `.with_startup_timeout(dur)` / `.with_default_timeout(dur)` | Configures connection handshake timeout and default Playwright auto-wait timeout. |
| `session.page()` / `session.page_at(idx)` | Returns a `Page` bound to window `0` or window index `idx`. |
| `session.run_script(&script, progress_cb)` | Executes a `TestScript`, returning a `RunTrace` (captures automatic PNG screenshot on failure). |
| `session.logs()` / `session.drain_events()` | Reads captured child `Stdout`/`Stderr`/`Studio` logs and streamed `AgentEvent`s. |
| `session.shutdown()` | Sends graceful `Shutdown` RPC, waits briefly for exit, then kills/reaps the child (`Drop` calls this automatically). |

### `Page` Methods

- **Locators**: `locator(query)`, `get_by_id(id)`, `get_by_role(role, name)` / `get_by_role_exact`, `get_by_label(label)` / `get_by_label_exact`, `get_by_text(text)` / `get_by_text_exact`, `get_by_placeholder(ph)` / `get_by_placeholder_exact`.
- **Inspection & Windows**: `ping()`, `windows()`, `snapshot()`, `resize(width, height)`, `with_timeout(dur)`.
- **Raw Input**: `press(key)`, `type_text(text)`, `click_point(x, y)`, `drag_points(from, to, steps)`.
- **Visual & Overlay**: `screenshot_png()`, `screenshot_base64()`, `set_mode(AgentMode)`, `highlight(bounds, label, duration_ms)`.

### `Locator` Combinators & Actions

- **Refinement**: `.within(scope_query)`, `.filter_text(text, exact)`, `.filter_visible()`, `.first()`, `.last()`, `.nth(index)`, `.with_timeout(dur)`.
- **Actions (auto-waiting, strict mode)**:
  - `.click()`, `.double_click()`, `.right_click()`, `.click_with(button, click_count, modifiers)`
  - `.hover()`, `.fill(value)` (clicks, sends `secondary-a` + `backspace`, types text), `.type_text(text)`
  - `.drag_to(&target)`, `.scroll(delta_x, delta_y)`
- **Queries**: `.element()`, `.all()`, `.count()`, `.wait_for_visible()`, `.wait_for_hidden()`.

### Auto-Waiting & Strict Mode

- Actions and `expect(...)` assertions poll every **25ms** until the condition succeeds or the locator's timeout expires, returning a diagnostic containing the locator expression and last failure reason.
- **Strict mode**: If a locator matches more than one element for a single-target action or assertion, TulStudio fails immediately with a `Strict locator violation` instead of waiting out the timeout. Narrow ambiguous locators using `.within(...)`, `.filter_text(...)`, `.first()`, `.last()`, or `.nth(i)`.

### `expect(locator)` Assertions

| Rust Method | `AssertionKind` Variant | Semantics |
| --- | --- | --- |
| `.to_be_visible()` | `ToBeVisible` | Single match with `visible == true`. |
| `.to_be_hidden()` | `ToBeHidden` | Zero visible matches (missing or hidden passes). |
| `.to_exist()` | `ToExist` | At least one matching element exists in snapshot. |
| `.to_have_count(n)` | `ToHaveCount { count }` | Exact match count equals `n`. |
| `.to_have_text(t)` | `ToHaveText { text, exact: true }` | Single match whose `text` or `label` equals `t`. |
| `.to_contain_text(t)` | `ToHaveText { text, exact: false }` | Single match whose `text` or `label` contains `t` (case-insensitive). |
| `.to_have_value(v)` | `ToHaveValue { value }` | Single match whose `value` equals `v`. |
| `.to_be_checked()` / `.to_be_unchecked()` | `ToBeChecked { expected }` | Single match checkbox/switch state matches `expected`. |
| `.to_be_disabled()` / `.to_be_enabled()` | `ToBeDisabled { expected }` | Single match disabled state matches `expected`. |
| `.to_be_focused()` | `ToBeFocused` | Single match has `focused == Some(true)`. |
| `.to_have_bounds_min(w, h)` | `ToHaveBoundsMin { min_width, min_height }` | Single match bounds satisfy `width >= w && height >= h`. |

---

## TulStudio Desktop GUI

TulStudio uses `tul-gpui`'s tiling/stacking layout engine with 7 docked panels (all resizable, reorderable, minimizable, and popout-capable):

| Panel ID | Title | Capabilities |
| --- | --- | --- |
| `launcher` | **Sandbox** | File picker (`Browse App…` / `Cmd+Shift+O`) for any executable or macOS `.app` bundle (defaults to TulStudio's own binary for instant dogfooding), optional CLI args & working dir, viewport presets (`1280×800`, `1440×900`, `1024×768`, `800×600`, `390×844`) or custom `W×H`, Launch/Restart/Stop, Agent Mode (`Idle` / `Pick Locator` / `Record`), and 6 TulRUST themes. |
| `preview` | **Live Preview** | Displays live Metal-rendered PNG frames (`RenderImage`) from the sandbox window, multi-window switcher, quick Refresh / Screenshot / Pick Locator / Record controls, hover coordinates, and Trace step screenshot inspection. |
| `inspector` | **Inspector & Locators** | Filterable widget tree snapshot showing role, `#id`, label/text, and bounds. Clicking an element highlights it in the live sandbox window, computes the best Playwright locator (`suggest_for_element`), and offers 1-click `+ Click`, `+ Expect Visible`, `+ Expect Text`, `+ Fill`, and `Run Click` actions. |
| `script_editor` | **Test Script** | Mode toggle between **TypeScript (V8)** (default, with `Demo Form TS`, `Tasks & Resize TS`, `TulPaint Smoke TS` presets + **Sync Steps → TS**) and **JSON Steps** (interactive step list + live JSON `Editor` synced with recording & Inspector). |
| `codegen` | **Rust Codegen** | Live generated Rust `#[test]` function (`generate_rust_test`) with one-click **Copy Rust Test** clipboard export. |
| `trace` | **Test Trace** | Live streaming `PASS`/`FAIL` status, per-step duration, matched element metadata, assertion error details, copy-to-clipboard for trace/errors, and clickable failure/step screenshots. |
| `perf` | **Performance & Insights** | Live 500ms profiler & 12× burst benchmark measuring Ping/Snapshot/Metal Capture p50/p95/p99 latencies, estimated capture FPS, CPU%, RSS memory, UI tree complexity, automated optimization insights, and Markdown/JSON report export. |
| `console` | **Console & Logs** | Filterable (`All`, `Stdout`, `Stderr`, `Studio`) monospace output stream from the sandboxed child process and Studio runner. |

### Interactive Recording & Locator Picking

- **Pick Locator**: Activates a crosshair overlay (`StudioOverlayPlugin`) in the target OS window. Hovering highlights the smallest enclosing element with its suggested Rust locator; clicking locks that element into the **Inspector & Locators** panel and returns to `Idle`.
- **Record**: Captures pointer clicks (left/double/right) during `DispatchPhase::Capture` and keyboard input via `observe_keystrokes`, streaming `AgentEvent::RecordedStep` back to TulStudio. Consecutive untargeted `TypeText` keystrokes are automatically coalesced via `append_recorded_step`, updating both the JSON **Test Script** and **Rust Codegen** live.

---

## Declarative JSON `TestScript` Format

Scripts edited in **Test Script** or passed to `session.run_script(&script, ...)` use a serde JSON format:

```json
{
  "name": "Demo App — Profile Form Flow",
  "description": "Validates form fill, checkbox gating on Submit, and banner confirmation.",
  "viewport": [1100.0, 760.0],
  "steps": [
    {
      "action": "assert",
      "locator": { "kind": "by_id", "id": "submit-btn" },
      "assertion": { "action": "to_be_disabled", "expected": true }
    },
    {
      "action": "fill",
      "locator": { "kind": "by_id", "id": "name-input" },
      "value": "Ada Lovelace"
    },
    {
      "action": "click",
      "locator": { "kind": "by_id", "id": "terms-checkbox" }
    },
    {
      "action": "click",
      "locator": { "kind": "by_id", "id": "submit-btn" }
    },
    {
      "action": "assert",
      "locator": { "kind": "by_id", "id": "status-banner" },
      "assertion": {
        "action": "to_have_text",
        "text": "Saved Ada Lovelace",
        "exact": false
      }
    },
    {
      "action": "resize",
      "width": 820.0,
      "height": 620.0
    },
    {
      "action": "screenshot",
      "name": "profile-submitted"
    }
  ]
}
```

Supported `TestStep` actions: `resize`, `click`, `double_click`, `right_click`, `hover`, `fill`, `type_text`, `press`, `drag_to`, `scroll`, `wait_ms`, `screenshot`, `assert`.

---

## Embedded V8 / TypeScript E2E Engine (`denoshim`)

TulStudio embeds Deno's V8 + TypeScript engine via [`denoshim`](https://crates.io/crates/denoshim) (`js_engine` module), allowing you to write Playwright-style TypeScript tests with top-level `await`, interfaces/types, loops, and `console.log` output streamed to **Console & Logs**:

```ts
interface Profile {
  name: string;
  email: string;
}

const profile: Profile = { name: "Ada Lovelace", email: "ada@analytical.org" };

await test("Demo App — Profile Form Flow", async () => {
  await page.resize(1100, 760);
  await page.getById("name-input").fill(profile.name);
  await page.getById("email-input").fill(profile.email);
  await page.getById("terms-checkbox").click();
  await page.getById("submit-btn").click();
  await expect(page.getById("status-banner")).toContainText("Saved Ada Lovelace");
});
```

- **Exposed globals**: `page` (`getById`, `getByTestId`, `getByRole`, `getByLabel`, `getByText`, `getByPlaceholder`, `getByPath`, `locator`, `press`, `typeText`, `clickPoint`, `dragPoints`, `resize`, `waitForTimeout`, `screenshot`, `snapshot`, `windows`, `highlight`, `setMode`), `Locator` (`click`, `doubleClick`, `rightClick`, `hover`, `fill`, `typeText`, `dragTo`, `scroll`, `within`, `filterText`, `filterVisible`, `first`, `last`, `nth`, `all`, `count`, `textContent`, `bounds`), `expect` (auto-waiting locator assertions + value matchers), and `test(name, fn)`.
- **Sandboxed & bounded**: Scripts run on a dedicated OS thread with no filesystem, network, or environment permissions and enforce `JsRunOptions::timeout` via V8 `Terminator::deadline`.
- **Open Test Suite Folder (`Cmd+O` / `File → Open Test Suite Folder…` / `Open Folder…` button)**: Loads all `.ts`, `.mts`, `.js`, `.mjs`, and `.json` scripts in a folder into the Studio **SUITE** bar with **Run Suite** (`Cmd+Shift+Enter`), **Reload**, and per-script pass/fail badges.
- **Rust API**:
  - `run_js_test(&session, source, JsRunOptions::default(), Some(progress_cb)) -> RunTrace`
  - `load_suite_folder(dir)` / `run_suite_script(&session, &suite_script, opts, progress_cb)`
  - `generate_ts_test(&script) -> String` (also wired to **Sync Steps → TS** in the Studio UI).

### Workspace TypeScript E2E Suites

| App | Suite Folder | Integration Test |
| --- | --- | --- |
| `tul-studio-demo-app` | `crates/tul-studio/e2e/demo-app` | `cargo test -p tul-studio --test js_engine_tests` |
| `tul-studio` (dogfood) | `crates/tul-studio/e2e/studio` | `cargo test -p tul-studio --test js_engine_tests` |
| `tul-demo` | `crates/tul-demo/e2e` | `cargo test -p tul-demo --test e2e_ts_tests` |
| `tul-paint` | `crates/tul-paint/e2e` | `cargo test -p tul-paint --test e2e_ts_tests` |

---

## Wire Protocol & Environment Variables

When `SandboxSession::launch` spawns a target app, it injects:

| Variable | Purpose |
| --- | --- |
| `TUL_STUDIO_ADDR` | Ephemeral loopback address (`127.0.0.1:<port>`) the agent connects to. |
| `TUL_STUDIO_SESSION` | Per-session UUIDv4 authentication token required in `WireMessage::Hello`. |
| `TUL_STUDIO_VIEWPORT` | Optional initial window size (`<width>x<height>`) applied when the window opens. |

Messages are newline-delimited JSON (`WireMessage`, tagged by `"type"`):
- `hello`: `{ "type": "hello", "protocol_version": 1, "session_token": "...", "app_name": "...", "pid": 1234 }`
- `request`: `{ "type": "request", "id": 1, "request": { "method": "list_windows" } }`
- `response`: `{ "type": "response", "id": 1, "result": { "Ok": { "kind": "windows", "data": [...] } } }`
- `event`: `{ "type": "event", "event": { "event": "recorded_step", "step": { ... } } }`

---

## Testing & Troubleshooting

### Running the Test Suite

```bash
# Run all TulStudio unit, IPC, end-to-end, and Studio dogfood tests
cargo test -p tul-studio

# Run only pure locator/script/protocol unit tests (no OS window)
cargo test -p tul-studio --test locator_and_script_tests

# Run localhost TCP mock IPC tests (no OS window)
cargo test -p tul-studio --test ipc_playwright_tests

# Run real subprocess end-to-end tests against tul-studio-demo-app
cargo test -p tul-studio --test e2e_sandbox_test

# Run TulStudio dogfood test (launches tul-studio, clicks Launch, verifies Live Preview)
cargo test -p tul-studio --test studio_dogfood_test
```

### Common Tips

- **Stale target binaries**: Running `cargo run -p tul-studio --bin tul-studio` only rebuilds the `tul-studio` binary. After changing target apps or `tul-studio`'s library/protocol, run `cargo build --workspace` so prebuilt binaries in `target/debug/` stay in sync.
- **Element not appearing in Inspector**: Verify the target app enabled `gpui-kit/test-support`, opened its window with `gpui_kit::open_window(...)`, and added `.id(...).test_support()` on custom `div()` containers.
- **Strict locator violation**: If a locator matches multiple widgets, refine it with `.within(LocatorQuery::by_id("parent"))`, `.filter_text(...)`, or `.first()` / `.nth(idx)`.
