//! Ergonomic, safe Rust SDK for building TulStudio WASM plugins.
//!
//! Implement [`Plugin`] on your state struct and call [`export_plugin!`] to
//! generate all required WASM exports (`tul_alloc`, `tul_free`, `plugin_init`,
//! `plugin_render`, `plugin_on_event`, `plugin_poll_tick`) with zero `unsafe`
//! in plugin code.

use std::fmt;

pub use tul_plugin_abi::{
    self as abi, host_error, ActiveContext, AgentHandoffRequest, EditorChromeContribution,
    EditorDecoration, EditorLayerUpdate, McpEnvVar, McpServerSpec, OpenFileRequest,
    SegmentedOption, SyntaxPaletteContribution, ThemeContribution, ThemeLayoutContribution, Tone,
    ToolSpawnRequest, UiEvent, UiNode,
};

pub fn txt(text: impl Into<String>, muted: bool, bold: bool, mono: bool) -> UiNode {
    UiNode::Text {
        text: text.into(),
        muted,
        bold,
        mono,
    }
}

pub fn segmented(
    id: impl Into<String>,
    items: &[(&str, &str)],
    active: impl Into<String>,
) -> UiNode {
    UiNode::segmented(
        id,
        items
            .iter()
            .map(|(opt_id, label)| SegmentedOption {
                id: (*opt_id).to_string(),
                label: (*label).to_string(),
            })
            .collect(),
        active,
    )
}

/// Errors returned by [`host`] wrappers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    PermissionDenied,
    InvalidMemory,
    InvalidArgument,
    BufferTooSmall,
    NotFound,
    ToolFailed,
    QuotaExceeded,
    Serialization(String),
    Unknown(i32),
}

impl HostError {
    pub fn from_code(code: i32) -> Self {
        match code {
            host_error::PERMISSION_DENIED => Self::PermissionDenied,
            host_error::INVALID_MEMORY => Self::InvalidMemory,
            host_error::INVALID_ARGUMENT => Self::InvalidArgument,
            host_error::BUFFER_TOO_SMALL => Self::BufferTooSmall,
            host_error::NOT_FOUND => Self::NotFound,
            host_error::TOOL_FAILED => Self::ToolFailed,
            host_error::QUOTA_EXCEEDED => Self::QuotaExceeded,
            other => Self::Unknown(other),
        }
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => write!(f, "{}", host_error::describe(host_error::PERMISSION_DENIED)),
            Self::InvalidMemory => write!(f, "{}", host_error::describe(host_error::INVALID_MEMORY)),
            Self::InvalidArgument => write!(f, "{}", host_error::describe(host_error::INVALID_ARGUMENT)),
            Self::BufferTooSmall => write!(f, "{}", host_error::describe(host_error::BUFFER_TOO_SMALL)),
            Self::NotFound => write!(f, "{}", host_error::describe(host_error::NOT_FOUND)),
            Self::ToolFailed => write!(f, "{}", host_error::describe(host_error::TOOL_FAILED)),
            Self::QuotaExceeded => write!(f, "{}", host_error::describe(host_error::QUOTA_EXCEEDED)),
            Self::Serialization(msg) => write!(f, "serialization error: {msg}"),
            Self::Unknown(code) => write!(f, "host error ({code})"),
        }
    }
}

impl std::error::Error for HostError {}

/// Trait implemented by TulStudio WASM plugins.
pub trait Plugin: Default + 'static {
    /// Called once after the WASM module is instantiated and persisted KV is loaded.
    fn init(&mut self) {}

    /// Render the UI tree for a panel declared in `plugin.toml`.
    fn render(&self, _panel_id: &str) -> UiNode {
        UiNode::empty_state("No Panel UI", "")
    }

    /// Handle a UI interaction event. Return `true` to trigger a re-render.
    fn on_event(&mut self, _event: UiEvent) -> bool {
        false
    }

    /// Handle a menu / command-palette command declared in `plugin.toml`.
    fn on_command(&mut self, _command: &str) -> bool {
        false
    }

    /// Called periodically (~50ms). Return `true` if state changed and UI should re-render.
    fn poll_tick(&mut self) -> bool {
        false
    }
}

/// Safe wrappers over `tul_host` WASM imports.
pub mod host {
    use super::{ActiveContext, HostError, ToolSpawnRequest};
    use serde::{de::DeserializeOwned, Serialize};

    #[cfg(target_arch = "wasm32")]
    mod ffi {
        #[link(wasm_import_module = "tul_host")]
        unsafe extern "C" {
            pub fn host_log(level_ptr: i32, level_len: i32, msg_ptr: i32, msg_len: i32) -> i32;
            pub fn host_toast(kind_ptr: i32, kind_len: i32, msg_ptr: i32, msg_len: i32) -> i32;
            pub fn host_get_setting(key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32)
                -> i32;
            pub fn host_set_setting(key_ptr: i32, key_len: i32, val_ptr: i32, val_len: i32)
                -> i32;
            pub fn host_kv_get(key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32) -> i32;
            pub fn host_kv_set(key_ptr: i32, key_len: i32, val_ptr: i32, val_len: i32) -> i32;
            pub fn host_clipboard_write(ptr: i32, len: i32) -> i32;
            pub fn host_get_active_context(out_ptr: i32, out_cap: i32) -> i32;
            pub fn host_tool_spawn(req_ptr: i32, req_len: i32) -> i32;
            pub fn host_tool_write(handle: i32, ptr: i32, len: i32) -> i32;
            pub fn host_tool_poll_read(handle: i32, out_ptr: i32, out_cap: i32) -> i32;
            pub fn host_tool_kill(handle: i32) -> i32;
            pub fn host_editor_set_layer(ptr: i32, len: i32) -> i32;
            pub fn host_open_file(ptr: i32, len: i32) -> i32;
            pub fn host_preview_theme(ptr: i32, len: i32) -> i32;
            pub fn host_capture_snapshot(include_screenshot: i32) -> i32;
            pub fn host_agent_handoff(ptr: i32, len: i32) -> i32;
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), not(feature = "native-debug")))]
    mod ffi {
        use tul_plugin_abi::host_error;
        pub unsafe fn host_log(_: i32, _: i32, _: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_toast(_: i32, _: i32, _: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_get_setting(_: i32, _: i32, _: i32, _: i32) -> i32 { host_error::NOT_FOUND }
        pub unsafe fn host_set_setting(_: i32, _: i32, _: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_kv_get(_: i32, _: i32, _: i32, _: i32) -> i32 { host_error::NOT_FOUND }
        pub unsafe fn host_kv_set(_: i32, _: i32, _: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_clipboard_write(_: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_get_active_context(_: i32, _: i32) -> i32 { host_error::NOT_FOUND }
        pub unsafe fn host_tool_spawn(_: i32, _: i32) -> i32 { host_error::TOOL_FAILED }
        pub unsafe fn host_tool_write(_: i32, _: i32, _: i32) -> i32 { host_error::TOOL_FAILED }
        pub unsafe fn host_tool_poll_read(_: i32, _: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_tool_kill(_: i32) -> i32 { 0 }
        pub unsafe fn host_editor_set_layer(_: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_open_file(_: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_preview_theme(_: i32, _: i32) -> i32 { 0 }
        pub unsafe fn host_capture_snapshot(_: i32) -> i32 { 0 }
        pub unsafe fn host_agent_handoff(_: i32, _: i32) -> i32 { 0 }
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-debug"))]
    mod native_proxy {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpStream;
        use std::sync::{Mutex, OnceLock};
        use serde_json::{json, Value};
        use tul_plugin_abi::host_error;

        static PROXY_CONN: OnceLock<Mutex<Option<(TcpStream, BufReader<TcpStream>)>>> =
            OnceLock::new();

        pub fn call(req: Value) -> Value {
            let lock = PROXY_CONN.get_or_init(|| {
                let conn = std::env::var("TUL_PLUGIN_DEBUG_ADDR")
                    .ok()
                    .and_then(|addr| TcpStream::connect(addr).ok())
                    .and_then(|s| s.try_clone().ok().map(|r| (s, BufReader::new(r))));
                Mutex::new(conn)
            });
            let Ok(mut guard) = lock.lock() else {
                return json!({ "ok": false, "code": host_error::TOOL_FAILED });
            };
            let Some((ref mut writer, ref mut reader)) = *guard else {
                return json!({ "ok": false, "code": host_error::NOT_FOUND });
            };
            let Ok(mut line) = serde_json::to_string(&req) else {
                return json!({ "ok": false, "code": host_error::INVALID_ARGUMENT });
            };
            line.push('\n');
            if writer.write_all(line.as_bytes()).is_err() || writer.flush().is_err() {
                return json!({ "ok": false, "code": host_error::TOOL_FAILED });
            }
            let mut resp_line = String::new();
            if reader.read_line(&mut resp_line).is_err() {
                return json!({ "ok": false, "code": host_error::TOOL_FAILED });
            }
            serde_json::from_str(&resp_line)
                .unwrap_or_else(|_| json!({ "ok": false, "code": host_error::TOOL_FAILED }))
        }

        pub unsafe fn read_str(ptr: i32, len: i32) -> String {
            if ptr == 0 || len <= 0 {
                return String::new();
            }
            let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
            String::from_utf8_lossy(slice).into_owned()
        }

        pub unsafe fn write_out(out_ptr: i32, out_cap: i32, data: &[u8]) -> i32 {
            if out_ptr == 0 || out_cap < 0 {
                return host_error::INVALID_MEMORY;
            }
            if data.len() > out_cap as usize {
                return -(data.len() as i32);
            }
            let dst = unsafe { std::slice::from_raw_parts_mut(out_ptr as *mut u8, data.len()) };
            dst.copy_from_slice(data);
            data.len() as i32
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-debug"))]
    mod ffi {
        use super::native_proxy::{call, read_str, write_out};
        use serde_json::{json, Value};
        use tul_plugin_abi::host_error;

        pub unsafe fn host_log(lp: i32, ll: i32, mp: i32, ml: i32) -> i32 {
            let level = unsafe { read_str(lp, ll) };
            let message = unsafe { read_str(mp, ml) };
            call(json!({ "op": "host_log", "level": level, "message": message }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_toast(kp: i32, kl: i32, mp: i32, ml: i32) -> i32 {
            let kind = unsafe { read_str(kp, kl) };
            let message = unsafe { read_str(mp, ml) };
            call(json!({ "op": "host_toast", "kind": kind, "message": message }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_get_setting(kp: i32, kl: i32, op: i32, oc: i32) -> i32 {
            let key = unsafe { read_str(kp, kl) };
            let resp = call(json!({ "op": "host_get_setting", "key": key }));
            let code = resp["code"].as_i64().unwrap_or(host_error::NOT_FOUND as i64) as i32;
            if code < 0 {
                return code;
            }
            let bytes = serde_json::to_vec(&resp["value"]).unwrap_or_default();
            unsafe { write_out(op, oc, &bytes) }
        }
        pub unsafe fn host_set_setting(kp: i32, kl: i32, vp: i32, vl: i32) -> i32 {
            let key = unsafe { read_str(kp, kl) };
            let raw = unsafe { read_str(vp, vl) };
            let value: Value = serde_json::from_str(&raw).unwrap_or(Value::String(raw));
            call(json!({ "op": "host_set_setting", "key": key, "value": value }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_kv_get(kp: i32, kl: i32, op: i32, oc: i32) -> i32 {
            let key = unsafe { read_str(kp, kl) };
            let resp = call(json!({ "op": "host_kv_get", "key": key }));
            let code = resp["code"].as_i64().unwrap_or(host_error::NOT_FOUND as i64) as i32;
            if code < 0 {
                return code;
            }
            let val = resp["value"].as_str().unwrap_or("");
            unsafe { write_out(op, oc, val.as_bytes()) }
        }
        pub unsafe fn host_kv_set(kp: i32, kl: i32, vp: i32, vl: i32) -> i32 {
            let key = unsafe { read_str(kp, kl) };
            let value = unsafe { read_str(vp, vl) };
            call(json!({ "op": "host_kv_set", "key": key, "value": value }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_clipboard_write(p: i32, l: i32) -> i32 {
            let text = unsafe { read_str(p, l) };
            call(json!({ "op": "host_clipboard_write", "text": text }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_get_active_context(op: i32, oc: i32) -> i32 {
            let resp = call(json!({ "op": "host_get_active_context" }));
            let code = resp["code"].as_i64().unwrap_or(host_error::NOT_FOUND as i64) as i32;
            if code < 0 {
                return code;
            }
            let bytes = serde_json::to_vec(&resp["value"]).unwrap_or_default();
            unsafe { write_out(op, oc, &bytes) }
        }
        pub unsafe fn host_tool_spawn(rp: i32, rl: i32) -> i32 {
            let raw = unsafe { read_str(rp, rl) };
            let req: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            call(json!({ "op": "host_tool_spawn", "request": req }))["code"]
                .as_i64()
                .unwrap_or(host_error::TOOL_FAILED as i64) as i32
        }
        pub unsafe fn host_tool_write(handle: i32, p: i32, l: i32) -> i32 {
            let data = unsafe { read_str(p, l) };
            call(json!({ "op": "host_tool_write", "handle": handle, "data": data }))["code"]
                .as_i64()
                .unwrap_or(host_error::TOOL_FAILED as i64) as i32
        }
        pub unsafe fn host_tool_poll_read(handle: i32, op: i32, oc: i32) -> i32 {
            let resp = call(json!({ "op": "host_tool_poll_read", "handle": handle }));
            let code = resp["code"].as_i64().unwrap_or(host_error::TOOL_FAILED as i64) as i32;
            if code < 0 {
                return code;
            }
            let data = resp["data"].as_str().unwrap_or("");
            unsafe { write_out(op, oc, data.as_bytes()) }
        }
        pub unsafe fn host_tool_kill(handle: i32) -> i32 {
            call(json!({ "op": "host_tool_kill", "handle": handle }))["code"]
                .as_i64()
                .unwrap_or(0) as i32
        }
        pub unsafe fn host_editor_set_layer(ptr: i32, len: i32) -> i32 {
            let raw = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
            let Ok(update) = serde_json::from_slice::<tul_plugin_abi::EditorLayerUpdate>(raw) else {
                return -3;
            };
            call(json!({ "op": "host_editor_set_layer", "update": update }))["code"]
                .as_i64()
                .unwrap_or(-1) as i32
        }
        pub unsafe fn host_open_file(ptr: i32, len: i32) -> i32 {
            let raw = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
            let Ok(req) = serde_json::from_slice::<tul_plugin_abi::OpenFileRequest>(raw) else {
                return -3;
            };
            call(json!({ "op": "host_open_file", "request": req }))["code"]
                .as_i64()
                .unwrap_or(-1) as i32
        }
        pub unsafe fn host_preview_theme(_ptr: i32, _len: i32) -> i32 {
            0
        }
        pub unsafe fn host_capture_snapshot(include_screenshot: i32) -> i32 {
            call(json!({
                "op": "host_capture_snapshot",
                "include_screenshot": include_screenshot != 0
            }))["code"]
            .as_i64()
            .unwrap_or(-1) as i32
        }
        pub unsafe fn host_agent_handoff(ptr: i32, len: i32) -> i32 {
            let raw = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
            let Ok(req) = serde_json::from_slice::<tul_plugin_abi::AgentHandoffRequest>(raw) else {
                return -3;
            };
            call(json!({ "op": "host_agent_handoff", "request": req }))["code"]
                .as_i64()
                .unwrap_or(-1) as i32
        }
    }

    fn check(rc: i32) -> Result<usize, HostError> {
        if rc >= 0 {
            Ok(rc as usize)
        } else {
            Err(HostError::from_code(rc))
        }
    }

    pub fn log(level: &str, msg: &str) {
        unsafe {
            let _ = ffi::host_log(
                level.as_ptr() as i32,
                level.len() as i32,
                msg.as_ptr() as i32,
                msg.len() as i32,
            );
        }
    }

    pub fn log_info(msg: &str) {
        log("info", msg);
    }

    pub fn log_warn(msg: &str) {
        log("warn", msg);
    }

    pub fn log_error(msg: &str) {
        log("error", msg);
    }

    pub fn toast_info(msg: &str) -> Result<(), HostError> {
        let kind = "info";
        let rc = unsafe {
            ffi::host_toast(
                kind.as_ptr() as i32,
                kind.len() as i32,
                msg.as_ptr() as i32,
                msg.len() as i32,
            )
        };
        check(rc).map(|_| ())
    }

    pub fn toast_error(msg: &str) -> Result<(), HostError> {
        let kind = "error";
        let rc = unsafe {
            ffi::host_toast(
                kind.as_ptr() as i32,
                kind.len() as i32,
                msg.as_ptr() as i32,
                msg.len() as i32,
            )
        };
        check(rc).map(|_| ())
    }

    pub mod kv {
        use super::*;

        pub fn get_bytes(key: &str) -> Result<Vec<u8>, HostError> {
            let mut buf = vec![0u8; 256 * 1024];
            let rc = unsafe {
                ffi::host_kv_get(
                    key.as_ptr() as i32,
                    key.len() as i32,
                    buf.as_mut_ptr() as i32,
                    buf.len() as i32,
                )
            };
            let n = check(rc)?;
            buf.truncate(n);
            Ok(buf)
        }

        pub fn set_bytes(key: &str, val: &[u8]) -> Result<(), HostError> {
            let rc = unsafe {
                ffi::host_kv_set(
                    key.as_ptr() as i32,
                    key.len() as i32,
                    val.as_ptr() as i32,
                    val.len() as i32,
                )
            };
            check(rc).map(|_| ())
        }

        pub fn get_json<T: DeserializeOwned>(key: &str) -> Result<T, HostError> {
            let bytes = get_bytes(key)?;
            serde_json::from_slice(&bytes).map_err(|e| HostError::Serialization(e.to_string()))
        }

        pub fn set_json<T: Serialize>(key: &str, val: &T) -> Result<(), HostError> {
            let bytes =
                serde_json::to_vec(val).map_err(|e| HostError::Serialization(e.to_string()))?;
            set_bytes(key, &bytes)
        }
    }

    pub mod settings {
        use super::*;

        pub fn get_json<T: DeserializeOwned>(key: &str) -> Result<T, HostError> {
            let mut buf = vec![0u8; 64 * 1024];
            let rc = unsafe {
                ffi::host_get_setting(
                    key.as_ptr() as i32,
                    key.len() as i32,
                    buf.as_mut_ptr() as i32,
                    buf.len() as i32,
                )
            };
            let n = check(rc)?;
            buf.truncate(n);
            serde_json::from_slice(&buf).map_err(|e| HostError::Serialization(e.to_string()))
        }

        pub fn set_json<T: Serialize>(key: &str, val: &T) -> Result<(), HostError> {
            let bytes =
                serde_json::to_vec(val).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe {
                ffi::host_set_setting(
                    key.as_ptr() as i32,
                    key.len() as i32,
                    bytes.as_ptr() as i32,
                    bytes.len() as i32,
                )
            };
            check(rc).map(|_| ())
        }
    }

    pub mod clipboard {
        use super::*;

        pub fn write(text: &str) -> Result<(), HostError> {
            let rc = unsafe { ffi::host_clipboard_write(text.as_ptr() as i32, text.len() as i32) };
            check(rc).map(|_| ())
        }
    }

    pub mod context {
        use super::*;

        pub fn active() -> Result<ActiveContext, HostError> {
            let mut buf = vec![0u8; 32 * 1024];
            let rc =
                unsafe { ffi::host_get_active_context(buf.as_mut_ptr() as i32, buf.len() as i32) };
            let n = check(rc)?;
            buf.truncate(n);
            serde_json::from_slice(&buf).map_err(|e| HostError::Serialization(e.to_string()))
        }
    }

    pub mod tools {
        use super::*;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct ToolHandle(pub i32);

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum PollChunk {
            Data(Vec<u8>),
            Pending,
            Eof,
        }

        impl ToolHandle {
            pub fn raw(self) -> i32 {
                self.0
            }

            pub fn write(self, data: &[u8]) -> Result<usize, HostError> {
                let rc = unsafe {
                    ffi::host_tool_write(self.0, data.as_ptr() as i32, data.len() as i32)
                };
                check(rc)
            }

            pub fn poll_read(self) -> Result<PollChunk, HostError> {
                let mut buf = vec![0u8; 512 * 1024];
                let rc = unsafe {
                    ffi::host_tool_poll_read(self.0, buf.as_mut_ptr() as i32, buf.len() as i32)
                };
                if rc > 0 {
                    buf.truncate(rc as usize);
                    Ok(PollChunk::Data(buf))
                } else if rc == 0 {
                    Ok(PollChunk::Eof)
                } else if rc == tul_plugin_abi::host_error::NOT_FOUND {
                    Err(HostError::NotFound)
                } else {
                    Ok(PollChunk::Pending)
                }
            }

            pub fn kill(self) -> Result<(), HostError> {
                let rc = unsafe { ffi::host_tool_kill(self.0) };
                check(rc).map(|_| ())
            }
        }

        pub fn spawn(
            program: impl Into<String>,
            args: Vec<String>,
            cwd: Option<String>,
        ) -> Result<ToolHandle, HostError> {
            let req = ToolSpawnRequest {
                program: program.into(),
                args,
                cwd,
            };
            let bytes =
                serde_json::to_vec(&req).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe { ffi::host_tool_spawn(bytes.as_ptr() as i32, bytes.len() as i32) };
            if rc > 0 {
                Ok(ToolHandle(rc))
            } else {
                Err(HostError::from_code(rc))
            }
        }
    }

    pub mod editor {
        use super::{check, ffi};
        use crate::{EditorDecoration, EditorLayerUpdate, HostError};

        pub fn set_layer(
            file_path: impl Into<String>,
            layer_id: impl Into<String>,
            decorations: Vec<EditorDecoration>,
        ) -> Result<(), HostError> {
            let update = EditorLayerUpdate {
                file_path: file_path.into(),
                layer_id: layer_id.into(),
                decorations,
            };
            let bytes =
                serde_json::to_vec(&update).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe {
                ffi::host_editor_set_layer(bytes.as_ptr() as i32, bytes.len() as i32)
            };
            check(rc).map(|_| ())
        }

        pub fn clear_layer(
            file_path: impl Into<String>,
            layer_id: impl Into<String>,
        ) -> Result<(), HostError> {
            set_layer(file_path, layer_id, Vec::new())
        }

        pub fn open_file(path: impl Into<String>, line: Option<u32>) -> Result<(), HostError> {
            let req = crate::OpenFileRequest {
                path: path.into(),
                line,
                content: None,
            };
            let bytes =
                serde_json::to_vec(&req).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe { ffi::host_open_file(bytes.as_ptr() as i32, bytes.len() as i32) };
            check(rc).map(|_| ())
        }

        pub fn open_virtual_doc(
            filename: impl Into<String>,
            content: impl Into<String>,
        ) -> Result<(), HostError> {
            let req = crate::OpenFileRequest {
                path: filename.into(),
                line: None,
                content: Some(content.into()),
            };
            let bytes =
                serde_json::to_vec(&req).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe { ffi::host_open_file(bytes.as_ptr() as i32, bytes.len() as i32) };
            check(rc).map(|_| ())
        }
    }

    pub mod theme {
        use super::{check, ffi, HostError};

        pub fn preview(contrib: &crate::ThemeContribution) -> Result<(), HostError> {
            let bytes =
                serde_json::to_vec(contrib).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe { ffi::host_preview_theme(bytes.as_ptr() as i32, bytes.len() as i32) };
            check(rc).map(|_| ())
        }

        pub fn clear_preview() -> Result<(), HostError> {
            let rc = unsafe { ffi::host_preview_theme(0, 0) };
            check(rc).map(|_| ())
        }
    }

    pub mod workspace {
        use super::{check, ffi, HostError};

        pub fn capture_snapshot(include_screenshot: bool) -> Result<(), HostError> {
            let rc = unsafe { ffi::host_capture_snapshot(i32::from(include_screenshot)) };
            check(rc).map(|_| ())
        }
    }

    pub mod agent {
        use super::{check, ffi, HostError};

        pub fn handoff(prompt: impl Into<String>, open_agent_panel: bool) -> Result<(), HostError> {
            let req = crate::AgentHandoffRequest {
                prompt: prompt.into(),
                open_agent_panel,
            };
            let bytes =
                serde_json::to_vec(&req).map_err(|e| HostError::Serialization(e.to_string()))?;
            let rc = unsafe { ffi::host_agent_handoff(bytes.as_ptr() as i32, bytes.len() as i32) };
            check(rc).map(|_| ())
        }
    }
}

#[doc(hidden)]
pub mod __private {
    use super::{Plugin, UiEvent};

    pub fn alloc(len: i32) -> i32 {
        let size = len.max(1) as usize;
        let mut buf = Vec::<u8>::with_capacity(size);
        let ptr = buf.as_mut_ptr();
        std::mem::forget(buf);
        ptr as i32
    }

    pub unsafe fn free(ptr: i32, len: i32) {
        if ptr != 0 && len > 0 {
            unsafe {
                let _ = Vec::from_raw_parts(ptr as *mut u8, len as usize, len as usize);
            }
        }
    }

    pub unsafe fn read_str(ptr: i32, len: i32) -> String {
        if ptr == 0 || len <= 0 {
            return String::new();
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
        String::from_utf8_lossy(slice).into_owned()
    }

    pub fn render_packed<P: Plugin>(plugin: &P, ptr: i32, len: i32) -> i64 {
        let panel_id = unsafe { read_str(ptr, len) };
        let node = plugin.render(&panel_id);
        let bytes = serde_json::to_vec(&node).unwrap_or_else(|_| b"{}".to_vec());
        let out_len = bytes.len() as i32;
        let out_ptr = alloc(out_len);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr as *mut u8, bytes.len());
        }
        (((out_ptr as u64) << 32) | (out_len as u32 as u64)) as i64
    }

    pub fn dispatch_event<P: Plugin>(plugin: &mut P, ptr: i32, len: i32) -> i32 {
        if ptr == 0 || len <= 0 {
            return 0;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
        let Ok(ev) = serde_json::from_slice::<UiEvent>(slice) else {
            return 0;
        };
        i32::from(plugin.on_event(ev))
    }
}

/// Generate all TulStudio WASM plugin exports for a type implementing [`Plugin`].
#[macro_export]
macro_rules! export_plugin {
    ($plugin_ty:ty) => {
        thread_local! {
            static __TUL_PLUGIN_INSTANCE: ::std::cell::RefCell<$plugin_ty> =
                ::std::cell::RefCell::new(<$plugin_ty as ::std::default::Default>::default());
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn tul_alloc(len: i32) -> i32 {
            $crate::__private::alloc(len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn tul_free(ptr: i32, len: i32) {
            unsafe { $crate::__private::free(ptr, len) }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_init() -> i32 {
            __TUL_PLUGIN_INSTANCE.with(|cell| {
                $crate::Plugin::init(&mut *cell.borrow_mut());
            });
            0
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_render(ptr: i32, len: i32) -> i64 {
            __TUL_PLUGIN_INSTANCE
                .with(|cell| $crate::__private::render_packed(&*cell.borrow(), ptr, len))
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_on_event(ptr: i32, len: i32) -> i32 {
            __TUL_PLUGIN_INSTANCE
                .with(|cell| $crate::__private::dispatch_event(&mut *cell.borrow_mut(), ptr, len))
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_on_command(ptr: i32, len: i32) -> i32 {
            if ptr <= 0 || len <= 0 {
                return 0;
            }
            let bytes = unsafe { core::slice::from_raw_parts(ptr as *const u8, len as usize) };
            let cmd = core::str::from_utf8(bytes).unwrap_or("");
            __TUL_PLUGIN_INSTANCE
                .with(|cell| i32::from($crate::Plugin::on_command(&mut *cell.borrow_mut(), cmd)))
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_on_tick() -> i32 {
            __TUL_PLUGIN_INSTANCE
                .with(|cell| i32::from($crate::Plugin::poll_tick(&mut *cell.borrow_mut())))
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_poll_tick() -> i32 {
            plugin_on_tick()
        }
    };
}

pub mod prelude {
    pub use super::{
        export_plugin, host, segmented, txt, ActiveContext, AgentHandoffRequest,
        EditorChromeContribution, EditorDecoration, EditorLayerUpdate, HostError, Plugin,
        SegmentedOption, SyntaxPaletteContribution, ThemeContribution, ThemeLayoutContribution,
        Tone, UiEvent, UiNode,
    };
}

/// Runs a native debug session for a `Plugin` implementation when compiled with
/// `--features native-debug` on a non-wasm32 target.
///
/// Connects host calls to `TUL_PLUGIN_DEBUG_ADDR` (via `tul-plugin-sdk` proxy),
/// initializes the plugin, renders `default_panel_id`, and runs one `poll_tick`.
#[cfg(all(not(target_arch = "wasm32"), feature = "native-debug"))]
pub fn run_native_debug_session<P: Plugin>(default_panel_id: &str) {
    let mut plugin = P::default();
    plugin.init();
    let _ = plugin.render(default_panel_id);
    let _ = plugin.poll_tick();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct DemoPlugin;
    impl Plugin for DemoPlugin {}

    #[test]
    fn host_error_mapping_and_plugin_defaults_work() {
        assert_eq!(HostError::from_code(-1), HostError::PermissionDenied);
        assert_eq!(HostError::from_code(-5), HostError::NotFound);
        assert_eq!(HostError::from_code(-7), HostError::QuotaExceeded);
        assert_eq!(HostError::from_code(-99), HostError::Unknown(-99));

        let mut p = DemoPlugin;
        p.init();
        assert!(!p.poll_tick());
        assert!(!p.on_event(UiEvent::Click { id: "x".into() }));
        assert_eq!(p.render("main").count_nodes(), 1);
    }
}
