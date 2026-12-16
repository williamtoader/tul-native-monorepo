# TulStudio Plugin SDK (`tul-plugin-sdk`)

Write TulStudio WASM plugins in safe Rust with zero `unsafe` boilerplate.

## 1. Headless Theme Pack (5 lines of Rust)

Declare your themes in `plugin.toml` (`[permissions] themes = true`, `[[themes]]`), then:

```rust
use tul_plugin_sdk::prelude::*;

#[derive(Default)]
struct MyThemePack;

impl Plugin for MyThemePack {
    fn init(&mut self) {
        host::log_info("MyThemePack loaded");
    }
}

export_plugin!(MyThemePack);
```

## 2. Headless Language Support (LSP + DAP + Syntax)

Declare `[[languages]]`, `[[lsp_servers]]`, and `[[dap_adapters]]` in `plugin.toml` (`permissions.lsp = true`, `permissions.dap = true`) so TulStudio integrates Tree-sitter highlighting, LSP diagnostics/completions, and DAP debugging directly into the native editor, status bar, and Debugger panel.

## 3. Interactive Panel Plugin

```rust
use tul_plugin_sdk::prelude::*;

#[derive(Default)]
struct CounterPlugin {
    count: i32,
}

impl Plugin for CounterPlugin {
    fn init(&mut self) {
        self.count = host::kv::get_json("count").unwrap_or(0);
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        UiNode::column(8.0, 10.0, vec![
            UiNode::bold_text(format!("Count: {}", self.count)),
            UiNode::primary_button("inc", "Increment"),
        ])
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        if matches!(event, UiEvent::Click { ref id } if id == "inc") {
            self.count += 1;
            let _ = host::kv::set_json("count", &self.count);
            return true;
        }
        false
    }
}

export_plugin!(CounterPlugin);
```

## 4. Build & Hot-Reload

```sh
cargo build --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/<crate>.wasm plugin.wasm
./target/debug/tul-ctl reload-plugin --name studio-manual <plugin-id>
```
