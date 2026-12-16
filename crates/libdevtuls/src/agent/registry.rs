use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::{px, rgb, rgba, App, Div, Styled};

use crate::protocol::{RpcError, StyleOverrideDto};

type StateReader = Arc<dyn Fn(&App) -> serde_json::Value + Send + Sync>;
type CommandHandler =
    Arc<dyn Fn(serde_json::Value, &mut App) -> Result<serde_json::Value, String> + Send + Sync>;

#[derive(Default)]
struct DevToolsRegistry {
    states: HashMap<String, StateReader>,
    commands: HashMap<String, CommandHandler>,
    styles: HashMap<String, StyleOverrideDto>,
}

fn registry() -> &'static Mutex<DevToolsRegistry> {
    static REGISTRY: OnceLock<Mutex<DevToolsRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(DevToolsRegistry::default()))
}

/// Registers an opt-in read-only state inspector readable via DevTools (`state("<name>")`).
pub fn register_state<F>(name: impl Into<String>, reader: F)
where
    F: Fn(&App) -> serde_json::Value + Send + Sync + 'static,
{
    if let Ok(mut reg) = registry().lock() {
        reg.states.insert(name.into(), Arc::new(reader));
    }
}

pub fn list_registered_states() -> Vec<String> {
    let Ok(reg) = registry().lock() else {
        return Vec::new();
    };
    let mut keys: Vec<String> = reg.states.keys().cloned().collect();
    keys.sort();
    keys
}

pub fn read_registered_state(name: &str, cx: &App) -> Result<serde_json::Value, RpcError> {
    let reader = {
        let reg = registry()
            .lock()
            .map_err(|e| RpcError::new("registry_error", e.to_string()))?;
        reg.states.get(name).cloned()
    };
    match reader {
        Some(f) => Ok(f(cx)),
        None => Err(RpcError::new(
            "state_not_found",
            format!("No registered state {name:?}"),
        )),
    }
}

/// Registers an opt-in DevTools command callable via `tul-ctl cmd` or JS `cmd(name, args)`.
pub fn register_command<F>(name: impl Into<String>, handler: F)
where
    F: Fn(serde_json::Value, &mut App) -> Result<serde_json::Value, String> + Send + Sync + 'static,
{
    if let Ok(mut reg) = registry().lock() {
        reg.commands.insert(name.into(), Arc::new(handler));
    }
}

pub fn list_registered_commands() -> Vec<String> {
    let Ok(reg) = registry().lock() else {
        return Vec::new();
    };
    let mut keys: Vec<String> = reg.commands.keys().cloned().collect();
    keys.sort();
    keys
}

pub fn invoke_registered_command(
    name: &str,
    args: serde_json::Value,
    cx: &mut App,
) -> Result<serde_json::Value, RpcError> {
    let handler = {
        let reg = registry()
            .lock()
            .map_err(|e| RpcError::new("registry_error", e.to_string()))?;
        reg.commands.get(name).cloned()
    };
    match handler {
        Some(f) => f(args, cx).map_err(|e| RpcError::new("command_failed", e)),
        None => Err(RpcError::new(
            "command_not_found",
            format!("No registered command {name:?}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_list_commands_sorted() {
        register_command("test.zeta", |v, _| Ok(v));
        register_command("test.alpha", |_, _| Ok(serde_json::json!({ "ok": true })));
        let cmds = list_registered_commands();
        let pos_a = cmds.iter().position(|c| c == "test.alpha").expect("alpha");
        let pos_z = cmds.iter().position(|c| c == "test.zeta").expect("zeta");
        assert!(pos_a < pos_z);
    }
}

pub fn style_override_for(id: &str) -> Option<StyleOverrideDto> {
    registry()
        .lock()
        .ok()
        .and_then(|reg| reg.styles.get(id).cloned())
}

pub fn set_style_override(id: impl Into<String>, style: Option<StyleOverrideDto>) {
    if let Ok(mut reg) = registry().lock() {
        let key = id.into();
        match style {
            Some(s) => {
                reg.styles.insert(key, s);
            }
            None => {
                reg.styles.remove(&key);
            }
        }
    }
}

pub fn list_style_overrides() -> HashMap<String, StyleOverrideDto> {
    registry()
        .lock()
        .map(|reg| reg.styles.clone())
        .unwrap_or_default()
}

fn parse_hex_color(hex: &str) -> Option<gpui_kit::Rgba> {
    let raw = hex.trim().trim_start_matches('#');
    match raw.len() {
        6 => u32::from_str_radix(raw, 16).ok().map(rgb),
        8 => u32::from_str_radix(raw, 16).ok().map(rgba),
        _ => None,
    }
}

/// Applies any active DevTools runtime style override registered for `id`.
pub fn apply_style_override(id: &str, mut el: Div) -> Div {
    let Some(s) = style_override_for(id) else {
        return el;
    };
    if let Some(bg) = s.bg_hex.as_deref().and_then(parse_hex_color) {
        el = el.bg(bg);
    }
    if let Some(fg) = s.text_hex.as_deref().and_then(parse_hex_color) {
        el = el.text_color(fg);
    }
    if let Some(bc) = s.border_hex.as_deref().and_then(parse_hex_color) {
        el = el.border_1().border_color(bc);
    }
    if let Some(pad) = s.padding_px {
        el = el.p(px(pad));
    }
    if let Some(mar) = s.margin_px {
        el = el.m(px(mar));
    }
    if let Some(op) = s.opacity {
        el = el.opacity(op.clamp(0.0, 1.0));
    }
    if let Some(w) = s.width_px {
        el = el.w(px(w.max(0.0)));
    }
    if let Some(h) = s.height_px {
        el = el.h(px(h.max(0.0)));
    }
    el
}

