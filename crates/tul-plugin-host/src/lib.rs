pub mod debug;
pub mod tools;
pub mod wasi;

pub use debug::{
    HostCallTrace, PluginDebugProxyServer, PluginDebugSnapshot, PluginDebugState, PluginFuelStats,
    TraceKind,
};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;
pub use tul_plugin_abi::{
    ActiveContext, DapContribution, LanguageContribution, LspContribution, McpEnvVar,
    McpServerSpec, MenuContribution, PanelContribution, PluginManifest, ThemeContribution,
    ToolSpawnRequest, UiEvent, UiNode, MAX_UI_NODES,
};
use wasmi::{Caller, Config, Engine, Instance, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

use tools::ToolProcessManager;

pub const DEFAULT_CALL_FUEL: u64 = 500_000_000;
pub const MAX_PLUGIN_MEMORY_BYTES: usize = 64 * 1024 * 1024;
const MAX_KV_BYTES: usize = 5 * 1024 * 1024;

pub fn parse_mcp_config_json(raw: &str) -> Vec<McpServerSpec> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(servers) = val.get("mcpServers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, cfg) in servers {
        if cfg.get("disabled").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(command) = cfg.get("command").and_then(Value::as_str) else {
            continue;
        };
        let args = cfg
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let env = cfg
            .get("env")
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| {
                        v.as_str().map(|s| McpEnvVar {
                            name: k.clone(),
                            value: s.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(McpServerSpec {
            name: name.clone(),
            command: command.to_string(),
            args,
            env,
        });
    }
    out
}

pub fn discover_agy_mcp_servers() -> Vec<McpServerSpec> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let cfg_path = PathBuf::from(home).join(".gemini/config/mcp_config.json");
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return Vec::new();
    };
    parse_mcp_config_json(&raw)
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum StoredKvValue {
    Text(String),
    Bytes(Vec<u8>),
}

fn load_kv_from_disk(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(decoded) = serde_json::from_str::<BTreeMap<String, StoredKvValue>>(&raw) else {
        return BTreeMap::new();
    };
    decoded
        .into_iter()
        .map(|(k, v)| match v {
            StoredKvValue::Text(s) => (k, s.into_bytes()),
            StoredKvValue::Bytes(b) => (k, b),
        })
        .collect()
}

fn save_kv_to_disk(path: &Path, kv: &BTreeMap<String, Vec<u8>>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let encoded: BTreeMap<&String, StoredKvValue> = kv
        .iter()
        .map(|(k, v)| {
            let val = match std::str::from_utf8(v) {
                Ok(s) => StoredKvValue::Text(s.to_string()),
                Err(_) => StoredKvValue::Bytes(v.clone()),
            };
            (k, val)
        })
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&encoded) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

pub struct HostState {
    pub manifest: PluginManifest,
    pub settings: BTreeMap<String, Value>,
    pub kv: BTreeMap<String, Vec<u8>>,
    pub kv_storage_path: Option<PathBuf>,
    pub logs: Vec<(String, String)>,
    pub toasts: Vec<(String, String)>,
    pub clipboard: Option<String>,
    pub active_context: ActiveContext,
    pub tools: ToolProcessManager,
    pub debug: PluginDebugState,
    pub editor_layers: BTreeMap<(String, String), Vec<tul_plugin_abi::EditorDecoration>>,
    pub pending_open_files: Vec<tul_plugin_abi::OpenFileRequest>,
    pub pending_theme_preview: Option<Option<ThemeContribution>>,
    pub pending_snapshot_request: Option<bool>,
    pub pending_agent_handoff: Option<tul_plugin_abi::AgentHandoffRequest>,
    pub pending_ui_events: std::collections::VecDeque<UiEvent>,
    pub native_ui_tree: Option<(u64, UiNode)>,
    pub native_ui_revision: u64,
    limits: StoreLimits,
}

impl HostState {
    fn new(manifest: PluginManifest) -> Self {
        let mut settings = BTreeMap::new();
        for schema in &manifest.settings {
            settings.insert(schema.key.clone(), schema.default.clone());
        }
        Self {
            manifest,
            settings,
            kv: BTreeMap::new(),
            kv_storage_path: None,
            logs: Vec::new(),
            toasts: Vec::new(),
            clipboard: None,
            active_context: ActiveContext::default(),
            tools: ToolProcessManager::default(),
            debug: PluginDebugState::default(),
            editor_layers: BTreeMap::new(),
            pending_open_files: Vec::new(),
            pending_theme_preview: None,
            pending_snapshot_request: None,
            pending_agent_handoff: None,
            pending_ui_events: std::collections::VecDeque::new(),
            native_ui_tree: None,
            native_ui_revision: 0,
            limits: StoreLimitsBuilder::new()
                .memory_size(MAX_PLUGIN_MEMORY_BYTES)
                .build(),
        }
    }

    pub fn new_for_proxy(manifest: PluginManifest, kv_storage_path: Option<PathBuf>) -> Self {
        let mut st = Self::new(manifest);
        if let Some(ref p) = kv_storage_path {
            st.kv = load_kv_from_disk(p);
        }
        st.kv_storage_path = kv_storage_path;
        st.debug.debug_enabled = true;
        st
    }

    fn tool_allowed(&self, program: &str) -> bool {
        let base = Path::new(program)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(program);
        self.manifest
            .permissions
            .tool_runners
            .iter()
            .any(|allowed| allowed == program || allowed == base)
    }
}

fn read_guest_bytes(caller: &Caller<'_, HostState>, ptr: i32, len: i32) -> Result<Vec<u8>, i32> {
    if ptr < 0 || len < 0 || len as usize > 4 * 1024 * 1024 {
        return Err(-2);
    }
    let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") else {
        return Err(-3);
    };
    let mut buf = vec![0u8; len as usize];
    mem.read(caller, ptr as usize, &mut buf).map_err(|_| -4)?;
    Ok(buf)
}

fn write_guest_bytes(
    caller: &mut Caller<'_, HostState>,
    out_ptr: i32,
    out_cap: i32,
    data: &[u8],
) -> i32 {
    if out_ptr < 0 || out_cap < 0 {
        return -2;
    }
    if data.len() > out_cap as usize {
        return tul_plugin_abi::host_error::BUFFER_TOO_SMALL;
    }
    let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") else {
        return -3;
    };
    if mem.write(caller, out_ptr as usize, data).is_err() {
        return -4;
    }
    data.len() as i32
}

fn register_tul_host_imports(linker: &mut Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "tul_host",
            "host_log",
            |mut caller: Caller<'_, HostState>, lvl_ptr: i32, lvl_len: i32, msg_ptr: i32, msg_len: i32| -> i32 {
                let Ok(lvl) = read_guest_bytes(&caller, lvl_ptr, lvl_len) else {
                    return -2;
                };
                let Ok(msg) = read_guest_bytes(&caller, msg_ptr, msg_len) else {
                    return -2;
                };
                let lvl_s = String::from_utf8_lossy(&lvl).into_owned();
                let msg_s = String::from_utf8_lossy(&msg).into_owned();
                caller
                    .data_mut()
                    .debug
                    .record_trace(TraceKind::HostImport, "host_log", format!("{lvl_s}: {msg_s}"), 0, 0, 0);
                caller.data_mut().logs.push((lvl_s, msg_s));
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_toast",
            |mut caller: Caller<'_, HostState>, kind_ptr: i32, kind_len: i32, msg_ptr: i32, msg_len: i32| -> i32 {
                let Ok(kind) = read_guest_bytes(&caller, kind_ptr, kind_len) else {
                    return -2;
                };
                let Ok(msg) = read_guest_bytes(&caller, msg_ptr, msg_len) else {
                    return -2;
                };
                let kind_s = String::from_utf8_lossy(&kind).into_owned();
                let msg_s = String::from_utf8_lossy(&msg).into_owned();
                caller
                    .data_mut()
                    .debug
                    .record_trace(TraceKind::HostImport, "host_toast", format!("{kind_s}: {msg_s}"), 0, 0, 0);
                caller.data_mut().toasts.push((kind_s, msg_s));
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_get_setting",
            |mut caller: Caller<'_, HostState>, key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32| -> i32 {
                if !caller.data().manifest.permissions.settings {
                    return -1;
                }
                let Ok(key_bytes) = read_guest_bytes(&caller, key_ptr, key_len) else {
                    return -2;
                };
                let key = String::from_utf8_lossy(&key_bytes);
                let Some(val) = caller.data().settings.get(key.as_ref()).cloned() else {
                    return -5;
                };
                let json = serde_json::to_vec(&val).unwrap_or_default();
                write_guest_bytes(&mut caller, out_ptr, out_cap, &json)
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_set_setting",
            |mut caller: Caller<'_, HostState>, key_ptr: i32, key_len: i32, val_ptr: i32, val_len: i32| -> i32 {
                if !caller.data().manifest.permissions.settings {
                    return -1;
                }
                let Ok(key_bytes) = read_guest_bytes(&caller, key_ptr, key_len) else {
                    return -2;
                };
                let Ok(val_bytes) = read_guest_bytes(&caller, val_ptr, val_len) else {
                    return -2;
                };
                let Ok(val) = serde_json::from_slice::<Value>(&val_bytes) else {
                    return -6;
                };
                let key = String::from_utf8_lossy(&key_bytes).into_owned();
                caller.data_mut().settings.insert(key, val);
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_kv_get",
            |mut caller: Caller<'_, HostState>, key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32| -> i32 {
                if !caller.data().manifest.permissions.storage {
                    return -1;
                }
                let Ok(key_bytes) = read_guest_bytes(&caller, key_ptr, key_len) else {
                    return -2;
                };
                let key = String::from_utf8_lossy(&key_bytes);
                let Some(val) = caller.data().kv.get(key.as_ref()).cloned() else {
                    return -5;
                };
                write_guest_bytes(&mut caller, out_ptr, out_cap, &val)
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_kv_set",
            |mut caller: Caller<'_, HostState>, key_ptr: i32, key_len: i32, val_ptr: i32, val_len: i32| -> i32 {
                if !caller.data().manifest.permissions.storage {
                    caller.data_mut().debug.record_trace(
                        TraceKind::HostImport,
                        "host_kv_set",
                        "permission denied",
                        -1,
                        0,
                        0,
                    );
                    return -1;
                }
                let Ok(key_bytes) = read_guest_bytes(&caller, key_ptr, key_len) else {
                    return -2;
                };
                let Ok(val_bytes) = read_guest_bytes(&caller, val_ptr, val_len) else {
                    return -2;
                };
                let key = String::from_utf8_lossy(&key_bytes).into_owned();
                let existing_len = caller.data().kv.get(&key).map_or(0, Vec::len);
                let total_bytes: usize = caller.data().kv.values().map(Vec::len).sum();
                if total_bytes.saturating_sub(existing_len) + val_bytes.len() > MAX_KV_BYTES {
                    caller.data_mut().debug.record_trace(
                        TraceKind::HostImport,
                        "host_kv_set",
                        "quota exceeded",
                        -7,
                        0,
                        0,
                    );
                    return -7;
                }
                let val_len_n = val_bytes.len();
                caller.data_mut().kv.insert(key.clone(), val_bytes);
                if let Some(path) = caller.data().kv_storage_path.clone() {
                    save_kv_to_disk(&path, &caller.data().kv);
                }
                caller.data_mut().debug.record_trace(
                    TraceKind::HostImport,
                    "host_kv_set",
                    format!("key={key} ({val_len_n}B)"),
                    0,
                    0,
                    0,
                );
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_clipboard_write",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                if !caller.data().manifest.permissions.clipboard {
                    return -1;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return -2;
                };
                caller.data_mut().clipboard = Some(String::from_utf8_lossy(&bytes).into_owned());
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_get_active_context",
            |mut caller: Caller<'_, HostState>, out_ptr: i32, out_cap: i32| -> i32 {
                if !caller.data().manifest.permissions.workspace_read {
                    return -1;
                }
                let mut ctx = caller.data().active_context.clone();
                if !caller.data().tool_allowed("agy") {
                    ctx.mcp_servers.clear();
                }
                if ctx
                    .active_file
                    .as_deref()
                    .is_some_and(tul_plugin_abi::is_secret_path)
                {
                    ctx.selection_snippet = None;
                }
                let json = serde_json::to_vec(&ctx).unwrap_or_default();
                write_guest_bytes(&mut caller, out_ptr, out_cap, &json)
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_tool_spawn",
            |mut caller: Caller<'_, HostState>, req_ptr: i32, req_len: i32| -> i32 {
                let Ok(req_bytes) = read_guest_bytes(&caller, req_ptr, req_len) else {
                    return -2;
                };
                let Ok(req) = serde_json::from_slice::<ToolSpawnRequest>(&req_bytes) else {
                    return -6;
                };
                if !caller.data().tool_allowed(&req.program) {
                    return -1;
                }
                match caller
                    .data_mut()
                    .tools
                    .spawn(&req.program, &req.args, req.cwd.as_deref())
                {
                    Ok(handle) => handle,
                    Err(err) => {
                        caller.data_mut().logs.push(("error".into(), err));
                        -8
                    }
                }
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_tool_write",
            |mut caller: Caller<'_, HostState>, handle: i32, ptr: i32, len: i32| -> i32 {
                if caller.data().manifest.permissions.tool_runners.is_empty() {
                    return -1;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return -2;
                };
                match caller.data_mut().tools.write_stdin(handle, &bytes) {
                    Ok(n) => n as i32,
                    Err(_) => -8,
                }
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_tool_poll_read",
            |mut caller: Caller<'_, HostState>, handle: i32, out_ptr: i32, out_cap: i32| -> i32 {
                if caller.data().manifest.permissions.tool_runners.is_empty() {
                    return -1;
                }
                match caller.data_mut().tools.poll_read(handle, out_cap.max(0) as usize) {
                    Ok(tools::ToolPoll::Data(bytes)) => {
                        write_guest_bytes(&mut caller, out_ptr, out_cap, &bytes)
                    }
                    Ok(tools::ToolPoll::Eof) => 0,
                    Ok(tools::ToolPoll::Pending) => -9,
                    Err(_) => -5,
                }
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_tool_kill",
            |mut caller: Caller<'_, HostState>, handle: i32| -> i32 {
                if caller.data().manifest.permissions.tool_runners.is_empty() {
                    return -1;
                }
                if caller.data_mut().tools.kill(handle).is_ok() {
                    0
                } else {
                    -8
                }
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_editor_set_layer",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                if !caller.data().manifest.permissions.editor_decorate {
                    return -1;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return -2;
                };
                let Ok(mut update) =
                    serde_json::from_slice::<tul_plugin_abi::EditorLayerUpdate>(&bytes)
                else {
                    return -3;
                };
                if tul_plugin_abi::is_secret_path(&update.file_path) {
                    return -1;
                }
                if update.decorations.len() > 2000 {
                    update.decorations.truncate(2000);
                }
                let key = (update.file_path, update.layer_id);
                if update.decorations.is_empty() {
                    caller.data_mut().editor_layers.remove(&key);
                } else {
                    caller.data_mut().editor_layers.insert(key, update.decorations);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_open_file",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                if !caller.data().manifest.permissions.workspace_read
                    && !caller.data().manifest.permissions.editor_decorate
                {
                    return -1;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return -2;
                };
                let Ok(req) = serde_json::from_slice::<tul_plugin_abi::OpenFileRequest>(&bytes)
                else {
                    return -3;
                };
                if req.content.is_none() && tul_plugin_abi::is_secret_path(&req.path) {
                    return -1;
                }
                caller.data_mut().pending_open_files.push(req);
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_preview_theme",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                if !caller.data().manifest.permissions.themes {
                    return tul_plugin_abi::host_error::PERMISSION_DENIED;
                }
                if len == 0 {
                    caller.data_mut().pending_theme_preview = Some(None);
                    return tul_plugin_abi::host_error::OK;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return tul_plugin_abi::host_error::INVALID_MEMORY;
                };
                let Ok(contrib) = serde_json::from_slice::<ThemeContribution>(&bytes) else {
                    return tul_plugin_abi::host_error::INVALID_ARGUMENT;
                };
                caller.data_mut().pending_theme_preview = Some(Some(contrib));
                tul_plugin_abi::host_error::OK
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_capture_snapshot",
            |mut caller: Caller<'_, HostState>, include_screenshot: i32| -> i32 {
                if !caller.data().manifest.permissions.devtools_read {
                    return tul_plugin_abi::host_error::PERMISSION_DENIED;
                }
                let want_shot = include_screenshot != 0;
                let prev = caller.data().pending_snapshot_request.unwrap_or(false);
                caller.data_mut().pending_snapshot_request = Some(prev || want_shot);
                tul_plugin_abi::host_error::OK
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "tul_host",
            "host_agent_handoff",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                if !caller.data().manifest.permissions.clipboard {
                    return tul_plugin_abi::host_error::PERMISSION_DENIED;
                }
                let Ok(bytes) = read_guest_bytes(&caller, ptr, len) else {
                    return tul_plugin_abi::host_error::INVALID_MEMORY;
                };
                let Ok(req) = serde_json::from_slice::<tul_plugin_abi::AgentHandoffRequest>(&bytes)
                else {
                    return tul_plugin_abi::host_error::INVALID_ARGUMENT;
                };
                if req.prompt.trim().is_empty() {
                    return tul_plugin_abi::host_error::INVALID_ARGUMENT;
                }
                caller.data_mut().pending_agent_handoff = Some(req);
                tul_plugin_abi::host_error::OK
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

pub struct WasmPluginInstance {
    store: Store<HostState>,
    instance: Instance,
}

impl WasmPluginInstance {
    pub fn load_from_bytes(manifest: PluginManifest, wasm_bytes: &[u8]) -> Result<Self, String> {
        Self::load_from_bytes_with_state(manifest, wasm_bytes, None, None)
    }

    pub fn load_from_bytes_with_state(
        manifest: PluginManifest,
        wasm_bytes: &[u8],
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
    ) -> Result<Self, String> {
        Self::load_from_bytes_with_persistence(
            manifest,
            wasm_bytes,
            preserved_settings,
            preserved_kv,
            None,
        )
    }

    pub fn load_from_bytes_with_persistence(
        manifest: PluginManifest,
        wasm_bytes: &[u8],
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
        kv_storage_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        Self::load_from_bytes_with_engine(
            manifest,
            wasm_bytes,
            &engine,
            preserved_settings,
            preserved_kv,
            kv_storage_path,
        )
    }

    pub fn load_from_bytes_with_engine(
        manifest: PluginManifest,
        wasm_bytes: &[u8],
        engine: &Engine,
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
        kv_storage_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        manifest.validate()?;
        let module = Module::new(engine, wasm_bytes)
            .map_err(|e| format!("Failed to compile WASM module {}: {e}", manifest.id))?;

        let mut host_state = HostState::new(manifest);
        if let Some(settings) = preserved_settings {
            for (k, v) in settings {
                host_state.settings.insert(k, v);
            }
        }
        if let Some(kv) = preserved_kv {
            host_state.kv = kv;
        } else if let Some(ref path) = kv_storage_path {
            host_state.kv = load_kv_from_disk(path);
        }
        host_state.kv_storage_path = kv_storage_path;

        let mut store = Store::new(&engine, host_state);
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(DEFAULT_CALL_FUEL)
            .map_err(|e| e.to_string())?;

        let mut linker = Linker::new(&engine);
        wasi::register_wasi_stubs(&mut linker)?;
        register_tul_host_imports(&mut linker)?;

        let instance = linker
            .instantiate(&mut store, &module)
            .and_then(|pre| pre.start(&mut store))
            .map_err(|e| format!("Failed to instantiate WASM plugin: {e}"))?;

        let mut plugin = Self { store, instance };
        if let Ok(reactor_init) = plugin.instance.get_typed_func::<(), ()>(&plugin.store, "_initialize") {
            let _ = plugin.store.set_fuel(DEFAULT_CALL_FUEL);
            reactor_init
                .call(&mut plugin.store, ())
                .map_err(|e| format!("_initialize trapped: {e}"))?;
        }
        if let Ok(init_fn) = plugin.instance.get_typed_func::<(), i32>(&plugin.store, "plugin_init") {
            let _ = plugin.store.set_fuel(DEFAULT_CALL_FUEL);
            let rc = init_fn
                .call(&mut plugin.store, ())
                .map_err(|e| format!("plugin_init trapped: {e}"))?;
            if rc != 0 {
                return Err(format!("plugin_init returned non-zero code {rc}"));
            }
        }
        Ok(plugin)
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, String> {
        Self::load_from_dir_with_state(dir, None, None)
    }

    pub fn load_from_dir_with_state(
        dir: &Path,
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
    ) -> Result<Self, String> {
        Self::load_from_dir_with_persistence(dir, preserved_settings, preserved_kv, None)
    }

    pub fn load_from_dir_with_persistence(
        dir: &Path,
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
        kv_storage_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        Self::load_from_dir_with_engine(
            dir,
            &engine,
            preserved_settings,
            preserved_kv,
            kv_storage_path,
        )
    }

    pub fn load_from_dir_with_engine(
        dir: &Path,
        engine: &Engine,
        preserved_settings: Option<BTreeMap<String, Value>>,
        preserved_kv: Option<BTreeMap<String, Vec<u8>>>,
        kv_storage_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let toml_path = dir.join("plugin.toml");
        let raw_toml = fs::read_to_string(&toml_path)
            .map_err(|e| format!("Failed to read {}: {e}", toml_path.display()))?;
        let manifest = PluginManifest::from_toml(&raw_toml)?;
        let wasm_path = dir.join(&manifest.wasm_path);
        let wasm_bytes = fs::read(&wasm_path)
            .map_err(|e| format!("Failed to read {}: {e}", wasm_path.display()))?;
        Self::load_from_bytes_with_engine(
            manifest,
            &wasm_bytes,
            engine,
            preserved_settings,
            preserved_kv,
            kv_storage_path,
        )
    }

    pub fn manifest(&self) -> &PluginManifest {
        &self.store.data().manifest
    }

    pub fn settings(&self) -> &BTreeMap<String, Value> {
        &self.store.data().settings
    }

    pub fn kv_snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        self.store.data().kv.clone()
    }

    pub fn set_setting(&mut self, key: impl Into<String>, value: Value) {
        self.store.data_mut().settings.insert(key.into(), value);
    }

    pub fn drain_toasts(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.store.data_mut().toasts)
    }

    pub fn drain_open_files(&mut self) -> Vec<tul_plugin_abi::OpenFileRequest> {
        std::mem::take(&mut self.store.data_mut().pending_open_files)
    }

    pub fn take_theme_preview(&mut self) -> Option<Option<ThemeContribution>> {
        self.store.data_mut().pending_theme_preview.take()
    }

    pub fn take_clipboard(&mut self) -> Option<String> {
        self.store.data_mut().clipboard.take()
    }

    pub fn take_snapshot_request(&mut self) -> Option<bool> {
        self.store.data_mut().pending_snapshot_request.take()
    }

    pub fn take_agent_handoff(&mut self) -> Option<tul_plugin_abi::AgentHandoffRequest> {
        self.store.data_mut().pending_agent_handoff.take()
    }

    pub fn set_active_context(&mut self, ctx: ActiveContext) {
        self.store.data_mut().active_context = ctx;
    }

    fn write_guest_payload(&mut self, bytes: &[u8]) -> Result<(i32, i32), String> {
        let alloc = self
            .instance
            .get_typed_func::<i32, i32>(&self.store, "tul_alloc")
            .map_err(|e| format!("Missing tul_alloc export: {e}"))?;
        let ptr = alloc
            .call(&mut self.store, bytes.len() as i32)
            .map_err(|e| format!("tul_alloc trapped: {e}"))?;
        let Some(wasmi::Extern::Memory(mem)) = self.instance.get_export(&self.store, "memory") else {
            return Err("Missing memory export".into());
        };
        mem.write(&mut self.store, ptr as usize, bytes)
            .map_err(|e| format!("Failed writing guest memory: {e}"))?;
        Ok((ptr, bytes.len() as i32))
    }

    fn read_packed_slice(&mut self, packed: i64) -> Result<Vec<u8>, String> {
        if packed < 0 {
            return Err(format!("Plugin returned error code {packed}"));
        }
        let ptr = ((packed as u64) >> 32) as usize;
        let len = ((packed as u64) & 0xffff_ffff) as usize;
        if len > 4 * 1024 * 1024 {
            return Err(format!("Plugin returned oversized buffer ({len} bytes)"));
        }
        let Some(wasmi::Extern::Memory(mem)) = self.instance.get_export(&self.store, "memory") else {
            return Err("Missing memory export".into());
        };
        let mut buf = vec![0u8; len];
        mem.read(&self.store, ptr, &mut buf)
            .map_err(|e| format!("Failed reading guest buffer: {e}"))?;
        if let Ok(free_fn) = self.instance.get_typed_func::<(i32, i32), ()>(&self.store, "tul_free") {
            let _ = free_fn.call(&mut self.store, (ptr as i32, len as i32));
        }
        Ok(buf)
    }

    pub fn set_debug_enabled(&mut self, enabled: bool) {
        self.store.data_mut().debug.debug_enabled = enabled;
    }

    pub fn is_debug_enabled(&self) -> bool {
        self.store.data().debug.debug_enabled
    }

    pub fn set_break_on_host_error(&mut self, enabled: bool) {
        self.store.data_mut().debug.break_on_host_error = enabled;
    }

    pub fn set_record_events(&mut self, enabled: bool) {
        self.store.data_mut().debug.record_events = enabled;
    }

    pub fn clear_debug_trace(&mut self) {
        self.store.data_mut().debug.clear_traces();
    }

    pub fn clear_recorded_events(&mut self) {
        self.store.data_mut().debug.recorded_events.clear();
    }

    pub fn kv_set_debug(&mut self, key: String, value: Vec<u8>) {
        let state = self.store.data_mut();
        state.kv.insert(key.clone(), value);
        if let Some(path) = state.kv_storage_path.clone() {
            save_kv_to_disk(&path, &state.kv);
        }
        state.debug.record_trace(
            TraceKind::Lifecycle,
            "kv_set_debug",
            format!("key={key}"),
            0,
            0,
            0,
        );
    }

    pub fn kv_delete_debug(&mut self, key: &str) {
        let state = self.store.data_mut();
        state.kv.remove(key);
        if let Some(path) = state.kv_storage_path.clone() {
            save_kv_to_disk(&path, &state.kv);
        }
        state.debug.record_trace(
            TraceKind::Lifecycle,
            "kv_delete_debug",
            format!("key={key}"),
            0,
            0,
            0,
        );
    }

    pub fn inspect_snapshot(&self) -> PluginDebugSnapshot {
        let state = self.store.data();
        state.debug.snapshot_from(state)
    }

    pub fn replay_events(&mut self, events: &[UiEvent]) -> Result<usize, String> {
        let prev_record = self.store.data().debug.record_events;
        self.store.data_mut().debug.record_events = false;
        let mut count = 0usize;
        for ev in events {
            let res = self.dispatch_event(ev);
            if let Err(err) = res {
                self.store.data_mut().debug.record_events = prev_record;
                return Err(err);
            }
            count += 1;
        }
        self.store.data_mut().debug.record_events = prev_record;
        Ok(count)
    }

    pub fn render_panel(&mut self, panel_id: &str) -> Result<UiNode, String> {
        if !self.manifest().permissions.panels {
            return Err("Plugin lacks `panels` permission".into());
        }
        let started = std::time::Instant::now();
        let _ = self.store.set_fuel(DEFAULT_CALL_FUEL);
        let (ptr, len) = self.write_guest_payload(panel_id.as_bytes())?;
        let render_fn = self
            .instance
            .get_typed_func::<(i32, i32), i64>(&self.store, "plugin_render")
            .map_err(|e| format!("Missing plugin_render export: {e}"))?;
        let call_res = render_fn.call(&mut self.store, (ptr, len));
        if let Ok(free_fn) = self
            .instance
            .get_typed_func::<(i32, i32), ()>(&self.store, "tul_free")
        {
            let _ = free_fn.call(&mut self.store, (ptr, len));
        }
        let fuel_used = DEFAULT_CALL_FUEL.saturating_sub(self.store.get_fuel().unwrap_or(0));
        let duration_us = started.elapsed().as_micros() as u64;
        let packed = match call_res {
            Ok(p) => p,
            Err(e) => {
                let msg = self.format_trap_error("plugin_render", e);
                let dbg = &mut self.store.data_mut().debug;
                dbg.last_error = Some(msg.clone());
                dbg.record_export_fuel(fuel_used, true);
                dbg.record_trace(TraceKind::Trap, "plugin_render", &msg, -1, fuel_used, duration_us);
                return Err(msg);
            }
        };
        let bytes = self.read_packed_slice(packed)?;
        let tree: UiNode = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Invalid UiNode JSON from plugin: {e}"))?;
        let count = tree.count_nodes();
        if count > MAX_UI_NODES {
            let msg = format!("Plugin UI tree exceeded max node limit ({count} > {MAX_UI_NODES})");
            self.store.data_mut().debug.last_error = Some(msg.clone());
            return Err(msg);
        }
        let dbg = &mut self.store.data_mut().debug;
        dbg.last_error = None;
        dbg.last_ui_tree = Some(tree.clone());
        dbg.record_export_fuel(fuel_used, false);
        dbg.record_trace(
            TraceKind::ExportCall,
            "plugin_render",
            format!("panel={panel_id} nodes={count}"),
            0,
            fuel_used,
            duration_us,
        );
        Ok(tree)
    }

    pub fn dispatch_event(&mut self, event: &UiEvent) -> Result<bool, String> {
        if self.store.data().debug.record_events {
            let evs = &mut self.store.data_mut().debug.recorded_events;
            if evs.len() >= 200 {
                evs.remove(0);
            }
            evs.push(event.clone());
        }
        let started = std::time::Instant::now();
        let _ = self.store.set_fuel(DEFAULT_CALL_FUEL);
        let json = serde_json::to_vec(event).map_err(|e| e.to_string())?;
        let (ptr, len) = self.write_guest_payload(&json)?;
        let ev_fn = self
            .instance
            .get_typed_func::<(i32, i32), i32>(&self.store, "plugin_on_event")
            .map_err(|e| format!("Missing plugin_on_event export: {e}"))?;
        let call_res = ev_fn.call(&mut self.store, (ptr, len));
        if let Ok(free_fn) = self
            .instance
            .get_typed_func::<(i32, i32), ()>(&self.store, "tul_free")
        {
            let _ = free_fn.call(&mut self.store, (ptr, len));
        }
        let fuel_used = DEFAULT_CALL_FUEL.saturating_sub(self.store.get_fuel().unwrap_or(0));
        let duration_us = started.elapsed().as_micros() as u64;
        match call_res {
            Ok(rc) => {
                let dbg = &mut self.store.data_mut().debug;
                dbg.last_error = None;
                dbg.record_export_fuel(fuel_used, false);
                dbg.record_trace(
                    TraceKind::ExportCall,
                    "plugin_on_event",
                    String::from_utf8_lossy(&json),
                    rc,
                    fuel_used,
                    duration_us,
                );
                Ok(rc > 0)
            }
            Err(e) => {
                let msg = self.format_trap_error("plugin_on_event", e);
                let dbg = &mut self.store.data_mut().debug;
                dbg.last_error = Some(msg.clone());
                dbg.record_export_fuel(fuel_used, true);
                dbg.record_trace(TraceKind::Trap, "plugin_on_event", &msg, -1, fuel_used, duration_us);
                Err(msg)
            }
        }
    }

    pub fn dispatch_command(&mut self, command: &str) -> Result<bool, String> {
        let started = std::time::Instant::now();
        let _ = self.store.set_fuel(DEFAULT_CALL_FUEL);
        let (ptr, len) = self.write_guest_payload(command.as_bytes())?;
        let cmd_fn = self
            .instance
            .get_typed_func::<(i32, i32), i32>(&self.store, "plugin_on_command")
            .map_err(|e| format!("Missing plugin_on_command export: {e}"))?;
        let call_res = cmd_fn.call(&mut self.store, (ptr, len));
        if let Ok(free_fn) = self
            .instance
            .get_typed_func::<(i32, i32), ()>(&self.store, "tul_free")
        {
            let _ = free_fn.call(&mut self.store, (ptr, len));
        }
        let fuel_used = DEFAULT_CALL_FUEL.saturating_sub(self.store.get_fuel().unwrap_or(0));
        let duration_us = started.elapsed().as_micros() as u64;
        match call_res {
            Ok(rc) => {
                let dbg = &mut self.store.data_mut().debug;
                dbg.record_export_fuel(fuel_used, false);
                dbg.record_trace(
                    TraceKind::ExportCall,
                    "plugin_on_command",
                    format!("cmd={command}"),
                    rc,
                    fuel_used,
                    duration_us,
                );
                Ok(rc > 0)
            }
            Err(e) => {
                let msg = self.format_trap_error("plugin_on_command", e);
                let dbg = &mut self.store.data_mut().debug;
                dbg.last_error = Some(msg.clone());
                dbg.record_export_fuel(fuel_used, true);
                dbg.record_trace(TraceKind::Trap, "plugin_on_command", &msg, -1, fuel_used, duration_us);
                Err(msg)
            }
        }
    }

    fn format_trap_error(&self, export: &str, e: impl std::fmt::Display) -> String {
        let stderr: String = self
            .store
            .data()
            .logs
            .iter()
            .rev()
            .filter(|(lvl, _)| lvl == "stderr")
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|(_, msg)| msg.as_str())
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_string();
        if stderr.is_empty() {
            format!("{export} trapped: {e}")
        } else {
            let tail = if stderr.len() > 400 {
                &stderr[stderr.len() - 400..]
            } else {
                stderr.as_str()
            };
            format!("{export} trapped: {e} | stderr: {tail}")
        }
    }

    pub fn poll_tick(&mut self) -> Result<bool, String> {
        let Ok(tick_fn) = self.instance.get_typed_func::<(), i32>(&self.store, "plugin_on_tick") else {
            return Ok(false);
        };
        let started = std::time::Instant::now();
        let _ = self.store.set_fuel(DEFAULT_CALL_FUEL);
        let call_res = tick_fn.call(&mut self.store, ());
        let fuel_used = DEFAULT_CALL_FUEL.saturating_sub(self.store.get_fuel().unwrap_or(0));
        let duration_us = started.elapsed().as_micros() as u64;
        match call_res {
            Ok(rc) => {
                if rc > 0 {
                    let dbg = &mut self.store.data_mut().debug;
                    dbg.record_export_fuel(fuel_used, false);
                    dbg.record_trace(
                        TraceKind::ExportCall,
                        "plugin_on_tick",
                        "dirty=true",
                        rc,
                        fuel_used,
                        duration_us,
                    );
                }
                Ok(rc > 0)
            }
            Err(e) => {
                let msg = self.format_trap_error("plugin_on_tick", e);
                let dbg = &mut self.store.data_mut().debug;
                dbg.last_error = Some(msg.clone());
                dbg.record_export_fuel(fuel_used, true);
                dbg.record_trace(TraceKind::Trap, "plugin_on_tick", &msg, -1, fuel_used, duration_us);
                Err(msg)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginReloadEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub panels: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginReloadReport {
    pub reloaded: Vec<PluginReloadEntry>,
    pub errors: BTreeMap<String, String>,
}

pub struct PluginManager {
    engine: Engine,
    pub plugins: BTreeMap<String, Arc<Mutex<WasmPluginInstance>>>,
    pub discovered_plugins: BTreeMap<String, (PathBuf, PluginManifest)>,
    pub plugin_dirs: BTreeMap<String, PathBuf>,
    pub plugins_roots: Vec<PathBuf>,
    pub load_errors: BTreeMap<PathBuf, String>,
    pub kv_root: Option<PathBuf>,
}

impl Default for PluginManager {
    fn default() -> Self {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        Self {
            engine: Engine::new(&cfg),
            plugins: BTreeMap::new(),
            discovered_plugins: BTreeMap::new(),
            plugin_dirs: BTreeMap::new(),
            plugins_roots: Vec::new(),
            load_errors: BTreeMap::new(),
            kv_root: None,
        }
    }
}

impl PluginManager {
    pub fn plugin_handle(&self, id: &str) -> Option<Arc<Mutex<WasmPluginInstance>>> {
        self.plugins.get(id).cloned()
    }
    fn kv_path_for(&self, plugin_id: &str) -> Option<PathBuf> {
        self.kv_root
            .as_ref()
            .map(|r| r.join(plugin_id).join("kv.json"))
    }

    pub fn set_kv_root(&mut self, kv_root: PathBuf) {
        self.kv_root = Some(kv_root);
        if !self.plugins.is_empty() {
            let _ = self.reload_all(true);
        }
    }
    fn entry_for(inst: &WasmPluginInstance) -> PluginReloadEntry {
        let manifest = inst.manifest();
        PluginReloadEntry {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            panels: manifest.panels.iter().map(|p| p.id.clone()).collect(),
        }
    }

    fn scan_plugin_dirs(root: &Path) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(root) else {
            return Vec::new();
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("plugin.toml").is_file())
            .collect();
        dirs.sort();
        dirs
    }

    pub fn load_directory(&mut self, plugins_root: &Path) {
        let empty = std::collections::BTreeSet::new();
        self.load_directory_with_disabled(plugins_root, &empty);
    }

    pub fn load_directory_with_disabled(
        &mut self,
        plugins_root: &Path,
        disabled: &std::collections::BTreeSet<String>,
    ) {
        let root_buf = plugins_root.to_path_buf();
        if !self.plugins_roots.contains(&root_buf) {
            self.plugins_roots.push(root_buf);
        }

        for dir in Self::scan_plugin_dirs(plugins_root) {
            let manifest_path = dir.join("plugin.toml");
            if let Ok(raw) = fs::read_to_string(&manifest_path)
                && let Ok(manifest) = PluginManifest::from_toml(&raw)
            {
                let id = manifest.id.clone();
                self.plugin_dirs.insert(id.clone(), dir.clone());
                self.discovered_plugins
                    .insert(id.clone(), (dir.clone(), manifest));
                if disabled.contains(&id) {
                    continue;
                }
            }
            if let Err(_err) = self.load_plugin_dir(&dir) {
                // `load_plugin_dir` already records any failure in `self.load_errors`.
            }
        }
    }

    pub fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        self.plugins.contains_key(plugin_id)
    }

    pub fn disable_plugin(&mut self, plugin_id: &str) -> bool {
        self.plugins.remove(plugin_id).is_some()
    }

    pub fn enable_plugin(&mut self, plugin_id: &str) -> Result<String, String> {
        let dir = self
            .resolve_plugin_dir(plugin_id)
            .ok_or_else(|| format!("Unknown plugin '{plugin_id}'"))?;
        self.load_plugin_dir(&dir)
    }

    pub fn load_plugin_dir(&mut self, dir: &Path) -> Result<String, String> {
        let dir_buf = dir.to_path_buf();
        let manifest_path = dir_buf.join("plugin.toml");
        if !manifest_path.is_file() {
            let err = format!("missing plugin.toml in {}", dir_buf.display());
            self.load_errors.insert(dir_buf, err.clone());
            return Err(err);
        }
        let manifest_id = fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|raw| PluginManifest::from_toml(&raw).ok())
            .map(|m| {
                let id = m.id.clone();
                self.discovered_plugins
                    .insert(id.clone(), (dir_buf.clone(), m));
                id
            });
        let kv_path = manifest_id.as_deref().and_then(|id| self.kv_path_for(id));
        match WasmPluginInstance::load_from_dir_with_engine(
            &dir_buf,
            &self.engine,
            None,
            None,
            kv_path,
        ) {
            Ok(inst) => {
                let manifest = inst.manifest().clone();
                let id = manifest.id.clone();
                self.load_errors.remove(&dir_buf);
                self.plugin_dirs.insert(id.clone(), dir_buf.clone());
                self.discovered_plugins.insert(id.clone(), (dir_buf, manifest));
                self.plugins.insert(id.clone(), Arc::new(Mutex::new(inst)));
                Ok(id)
            }
            Err(err) => {
                self.load_errors.insert(dir_buf, err.clone());
                Err(err)
            }
        }
    }

    fn resolve_plugin_dir(&self, plugin_id: &str) -> Option<PathBuf> {
        if let Some(dir) = self.plugin_dirs.get(plugin_id) {
            return Some(dir.clone());
        }
        for root in &self.plugins_roots {
            for dir in Self::scan_plugin_dirs(root) {
                if let Ok(raw) = fs::read_to_string(dir.join("plugin.toml"))
                    && let Ok(manifest) = PluginManifest::from_toml(&raw)
                    && manifest.id == plugin_id
                {
                    return Some(dir);
                }
            }
        }
        None
    }

    pub fn reload_plugin(
        &mut self,
        plugin_id: &str,
        reset_state: bool,
    ) -> Result<PluginReloadEntry, String> {
        let dir = self
            .resolve_plugin_dir(plugin_id)
            .ok_or_else(|| format!("Unknown plugin '{plugin_id}'"))?;

        let (preserved_settings, preserved_kv, preserved_debug) = if reset_state {
            (None, None, None)
        } else if let Some(existing_arc) = self.plugins.get(plugin_id) {
            let existing = existing_arc.lock().unwrap_or_else(|e| e.into_inner());
            (
                Some(existing.settings().clone()),
                Some(existing.kv_snapshot()),
                Some(existing.store.data().debug.clone()),
            )
        } else {
            (None, None, None)
        };

        let kv_path = self.kv_path_for(plugin_id);
        match WasmPluginInstance::load_from_dir_with_engine(
            &dir,
            &self.engine,
            preserved_settings,
            preserved_kv,
            kv_path,
        ) {
            Ok(mut inst) => {
                if let Some(mut dbg) = preserved_debug {
                    dbg.record_trace(TraceKind::Lifecycle, "plugin_reloaded", "hot-reload", 0, 0, 0);
                    inst.store.data_mut().debug = dbg;
                }
                let entry = Self::entry_for(&inst);
                self.load_errors.remove(&dir);
                self.plugin_dirs.insert(entry.id.clone(), dir);
                self.plugins
                    .insert(entry.id.clone(), Arc::new(Mutex::new(inst)));
                Ok(entry)
            }
            Err(err) => {
                self.load_errors.insert(dir, err.clone());
                Err(err)
            }
        }
    }

    pub fn reload_all(&mut self, reset_state: bool) -> PluginReloadReport {
        let empty = std::collections::BTreeSet::new();
        self.reload_all_with_disabled(reset_state, &empty)
    }

    pub fn reload_all_with_disabled(
        &mut self,
        reset_state: bool,
        disabled: &std::collections::BTreeSet<String>,
    ) -> PluginReloadReport {
        let mut dirs: Vec<PathBuf> = self.plugin_dirs.values().cloned().collect();
        for root in &self.plugins_roots {
            dirs.extend(Self::scan_plugin_dirs(root));
        }
        dirs.sort();
        dirs.dedup();

        let mut report = PluginReloadReport::default();
        for dir in dirs {
            let manifest_opt = fs::read_to_string(dir.join("plugin.toml"))
                .ok()
                .and_then(|raw| PluginManifest::from_toml(&raw).ok());
            let manifest_id = manifest_opt.as_ref().map(|m| m.id.clone());
            if let Some(m) = manifest_opt {
                self.plugin_dirs.insert(m.id.clone(), dir.clone());
                self.discovered_plugins.insert(m.id.clone(), (dir.clone(), m));
            }
            if let Some(ref pid) = manifest_id
                && disabled.contains(pid)
            {
                self.plugins.remove(pid);
                continue;
            }
            let (preserved_settings, preserved_kv) = if reset_state {
                (None, None)
            } else if let Some(ref pid) = manifest_id
                && let Some(existing_arc) = self.plugins.get(pid)
            {
                let existing = existing_arc.lock().unwrap_or_else(|e| e.into_inner());
                (Some(existing.settings().clone()), Some(existing.kv_snapshot()))
            } else {
                (None, None)
            };

            let kv_path = manifest_id.as_deref().and_then(|id| self.kv_path_for(id));
            match WasmPluginInstance::load_from_dir_with_engine(
                &dir,
                &self.engine,
                preserved_settings,
                preserved_kv,
                kv_path,
            ) {
                Ok(inst) => {
                    let entry = Self::entry_for(&inst);
                    let manifest = inst.manifest().clone();
                    self.load_errors.remove(&dir);
                    self.plugin_dirs.insert(entry.id.clone(), dir.clone());
                    self.discovered_plugins
                        .insert(entry.id.clone(), (dir, manifest));
                    self.plugins
                        .insert(entry.id.clone(), Arc::new(Mutex::new(inst)));
                    report.reloaded.push(entry);
                }
                Err(err) => {
                    self.load_errors.insert(dir.clone(), err.clone());
                    report.errors.insert(dir.display().to_string(), err);
                }
            }
        }
        report
    }

    pub fn all_themes(&self) -> Vec<(String, ThemeContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            if p.manifest().permissions.themes {
                for t in &p.manifest().themes {
                    out.push((id.clone(), t.clone()));
                }
            }
        }
        out
    }

    pub fn all_menus(&self) -> Vec<(String, MenuContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            if p.manifest().permissions.menus {
                for m in &p.manifest().menus {
                    out.push((id.clone(), m.clone()));
                }
            }
        }
        out
    }

    pub fn all_panels(&self) -> Vec<(String, PanelContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            if p.manifest().permissions.panels {
                for pan in &p.manifest().panels {
                    out.push((id.clone(), pan.clone()));
                }
            }
        }
        out
    }

    pub fn all_lsp_servers(&self) -> Vec<(String, LspContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            if p.manifest().permissions.lsp {
                for s in &p.manifest().lsp_servers {
                    out.push((id.clone(), s.clone()));
                }
            }
        }
        out
    }

    pub fn all_dap_adapters(&self) -> Vec<(String, DapContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            if p.manifest().permissions.dap {
                for d in &p.manifest().dap_adapters {
                    out.push((id.clone(), d.clone()));
                }
            }
        }
        out
    }

    pub fn all_editor_decorations(
        &self,
    ) -> std::collections::HashMap<String, Vec<tul_plugin_abi::EditorDecoration>> {
        let mut out: std::collections::HashMap<String, Vec<tul_plugin_abi::EditorDecoration>> =
            std::collections::HashMap::new();
        for arc in self.plugins.values() {
            let inst = arc.lock().unwrap_or_else(|e| e.into_inner());
            for ((file_path, _layer_id), decs) in &inst.store.data().editor_layers {
                out.entry(file_path.clone())
                    .or_default()
                    .extend(decs.iter().cloned());
            }
        }
        out
    }

    pub fn all_languages(&self) -> Vec<(String, LanguageContribution)> {
        let mut out = Vec::new();
        for (id, arc) in &self.plugins {
            let p = arc.lock().unwrap_or_else(|e| e.into_inner());
            for l in &p.manifest().languages {
                out.push((id.clone(), l.clone()));
            }
        }
        out
    }

    pub fn poll_all_ticks(&mut self) -> Vec<String> {
        let mut dirty = Vec::new();
        for (id, arc) in &self.plugins {
            let mut inst = arc.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(inst.poll_tick(), Ok(true)) {
                dirty.push(id.clone());
            }
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_manifest(tool_runners: Vec<String>) -> PluginManifest {
        PluginManifest {
            id: "test-plugin".into(),
            name: "Test Plugin".into(),
            version: "0.1.0".into(),
            description: String::new(),
            wasm_path: "plugin.wasm".into(),
            permissions: tul_plugin_abi::PluginPermissions {
                panels: true,
                settings: true,
                storage: true,
                tool_runners,
                ..Default::default()
            },
            themes: vec![],
            settings: vec![],
            menus: vec![],
            panels: vec![],
            lsp_servers: vec![],
            dap_adapters: vec![],
            languages: vec![],
        }
    }

    #[test]
    fn wasm_plugin_renders_ui_tree_and_handles_events() {
        let ui_json = serde_json::to_string(&UiNode::Column {
            gap: Some(6.0),
            pad: Some(8.0),
            children: vec![UiNode::Text {
                text: "Hello from WASM".into(),
                muted: false,
                bold: true,
                mono: false,
            }],
        })
        .unwrap();
        let escaped: String = ui_json
            .as_bytes()
            .iter()
            .map(|b| format!("\\{:02x}", b))
            .collect();
        let len = ui_json.len();
        let packed = (((512u64) << 32) | (len as u64)) as i64;

        let wat_src = format!(
            r#"(module
                (memory (export "memory") 1)
                (data (i32.const 512) "{escaped}")
                (func (export "tul_alloc") (param i32) (result i32)
                    i32.const 1024
                )
                (func (export "tul_free") (param i32 i32))
                (func (export "plugin_init") (result i32)
                    i32.const 0
                )
                (func (export "plugin_render") (param i32 i32) (result i64)
                    i64.const {packed}
                )
                (func (export "plugin_on_event") (param i32 i32) (result i32)
                    i32.const 1
                )
            )"#
        );
        let wasm = wat::parse_str(&wat_src).unwrap();
        let mut inst = WasmPluginInstance::load_from_bytes(test_manifest(vec![]), &wasm).unwrap();
        let tree = inst.render_panel("main").unwrap();
        assert_eq!(tree.count_nodes(), 2);
        let dirty = inst
            .dispatch_event(&UiEvent::Click {
                id: "btn".into(),
            })
            .unwrap();
        assert!(dirty);
    }

    #[test]
    fn capability_gate_denies_unlisted_tool_runner() {
        let req = serde_json::to_string(&ToolSpawnRequest {
            program: "rm".into(),
            args: vec!["-rf".into()],
            cwd: None,
        })
        .unwrap();
        let escaped: String = req
            .as_bytes()
            .iter()
            .map(|b| format!("\\{:02x}", b))
            .collect();
        let len = req.len();

        let wat_src = format!(
            r#"(module
                (import "tul_host" "host_tool_spawn" (func $spawn (param i32 i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 256) "{escaped}")
                (func (export "tul_alloc") (param i32) (result i32) i32.const 1024)
                (func (export "plugin_on_command") (param i32 i32) (result i32)
                    (call $spawn (i32.const 256) (i32.const {len}))
                )
            )"#
        );
        let wasm = wat::parse_str(&wat_src).unwrap();
        let mut inst =
            WasmPluginInstance::load_from_bytes(test_manifest(vec!["agy".into()]), &wasm).unwrap();
        // `host_tool_spawn` returns -1 (permission denied), so `dispatch_command` returns Ok(false).
        let handled = inst.dispatch_command("try_rm").unwrap();
        assert!(!handled);
    }

    #[test]
    fn fuel_metering_traps_infinite_loop_without_crashing_host() {
        let wat_src = r#"(module
            (memory (export "memory") 1)
            (func (export "tul_alloc") (param i32) (result i32) i32.const 1024)
            (func (export "plugin_on_command") (param i32 i32) (result i32)
                (loop $inf
                    br $inf
                )
                i32.const 1
            )
        )"#;
        let wasm = wat::parse_str(wat_src).unwrap();
        let mut inst = WasmPluginInstance::load_from_bytes(test_manifest(vec![]), &wasm).unwrap();
        let err = inst.dispatch_command("spin").unwrap_err();
        assert!(err.contains("trapped"), "expected trap error, got {err}");
    }

    #[test]
    fn loads_real_go_acp_chat_wasm_plugin_and_renders_chat_ui() {
        let plugin_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/acp-chat-go");
        let mut inst = WasmPluginInstance::load_from_dir(&plugin_dir).unwrap();
        assert_eq!(inst.manifest().id, "acp-chat-go");
        inst.set_active_context(ActiveContext {
            workspace_root: "/tmp/proj".into(),
            active_file: Some("/tmp/proj/src/main.rs".into()),
            ..Default::default()
        });
        let tree = inst.render_panel("acp-chat").unwrap();
        let json = serde_json::to_string(&tree).unwrap();
        assert!(json.contains("main.rs"), "expected active file context chip in UI: {json}");
        assert!(inst.dispatch_event(&UiEvent::Click { id: "mode-plan".into() }).unwrap());
        assert!(inst.dispatch_event(&UiEvent::Click { id: "toggle-settings".into() }).unwrap());
        let cfg_tree = inst.render_panel("acp-chat").unwrap();
        assert!(serde_json::to_string(&cfg_tree).unwrap().contains("Reasoning Effort"));
        assert!(inst.dispatch_event(&UiEvent::Click { id: "effort-medium".into() }).unwrap());
        let cfg_tree_after = inst.render_panel("acp-chat").unwrap();
        assert!(serde_json::to_string(&cfg_tree_after)
            .unwrap()
            .contains(r#""label":"Medium","primary":true"#));
        assert!(inst.dispatch_event(&UiEvent::Click { id: "close-overlay".into() }).unwrap());
        let closed_tree = inst.render_panel("acp-chat").unwrap();
        assert!(!serde_json::to_string(&closed_tree).unwrap().contains("Reasoning Effort"));
        assert!(inst.dispatch_event(&UiEvent::Click { id: "toggle-commands".into() }).unwrap());
        let cmd_tree = inst.render_panel("acp-chat").unwrap();
        assert!(serde_json::to_string(&cmd_tree).unwrap().contains("Slash Commands"));
        assert!(inst.dispatch_event(&UiEvent::InputSubmit { id: "chat-input".into(), value: "/help".into() }).unwrap());
        let help_tree = inst.render_panel("acp-chat").unwrap();
        assert!(serde_json::to_string(&help_tree).unwrap().contains("Local Commands"));
        assert!(inst.dispatch_event(&UiEvent::Click { id: "new-thread".into() }).unwrap());
        assert!(inst.dispatch_event(&UiEvent::Click { id: "toggle-history".into() }).unwrap());
        let hist_tree = inst.render_panel("acp-chat").unwrap();
        let hist_json = serde_json::to_string(&hist_tree).unwrap();
        assert!(hist_json.contains("Conversation Threads"));
    }

    #[test]
    fn parses_mcp_config_json_into_acp_specs() {
        let raw = r#"{
            "mcpServers": {
                "tul-mcp": {
                    "command": "/usr/local/bin/tul-mcp",
                    "args": ["--stdio"],
                    "env": { "FOO": "bar" }
                },
                "disabled-srv": {
                    "disabled": true,
                    "command": "noop"
                }
            }
        }"#;
        let specs = parse_mcp_config_json(raw);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].name, "tul-mcp");
        assert_eq!(specs[0].command, "/usr/local/bin/tul-mcp");
        assert_eq!(specs[0].args, vec!["--stdio"]);
        assert_eq!(specs[0].env[0].name, "FOO");
        assert_eq!(specs[0].env[0].value, "bar");
    }

    #[test]
    fn reload_plugin_preserves_state_supports_reset_and_keeps_working_instance_on_error() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("tul-plugin-reload-test-{unique}"));
        let pdir = root.join("demo-reload");
        fs::create_dir_all(&pdir).unwrap();

        let toml = r#"
id = "demo-reload"
name = "Demo Reload"
version = "0.1.0"
wasm_path = "plugin.wasm"

[permissions]
panels = true
storage = true

[[panels]]
id = "main"
title = "Demo"
"#;
        fs::write(pdir.join("plugin.toml"), toml).unwrap();

        let ui_json = serde_json::to_string(&UiNode::Text {
            text: "Reloaded".into(),
            muted: false,
            bold: false,
            mono: false,
        })
        .unwrap();
        let escaped: String = ui_json
            .as_bytes()
            .iter()
            .map(|b| format!("\\{:02x}", b))
            .collect();
        let len = ui_json.len();
        let packed = (((512u64) << 32) | (len as u64)) as i64;
        let wat_src = format!(
            r#"(module
                (memory (export "memory") 1)
                (data (i32.const 512) "{escaped}")
                (func (export "tul_alloc") (param i32) (result i32)
                    i32.const 1024
                )
                (func (export "tul_free") (param i32 i32))
                (func (export "plugin_init") (result i32)
                    i32.const 0
                )
                (func (export "plugin_render_panel") (param i32 i32) (result i64)
                    i64.const {packed}
                )
            )"#
        );
        let wasm_bytes = wat::parse_str(&wat_src).unwrap();
        fs::write(pdir.join("plugin.wasm"), &wasm_bytes).unwrap();

        let mut mgr = PluginManager::default();
        mgr.load_directory(&root);
        assert!(mgr.plugins.contains_key("demo-reload"));

        mgr.plugins
            .get("demo-reload")
            .unwrap()
            .lock()
            .unwrap()
            .store
            .data_mut()
            .kv
            .insert("thread".into(), b"hello".to_vec());

        let entry = mgr.reload_plugin("demo-reload", false).unwrap();
        assert_eq!(entry.id, "demo-reload");
        assert_eq!(
            mgr.plugins.get("demo-reload").unwrap().lock().unwrap().kv_snapshot().get("thread"),
            Some(&b"hello".to_vec())
        );

        mgr.reload_plugin("demo-reload", true).unwrap();
        assert!(mgr.plugins.get("demo-reload").unwrap().lock().unwrap().kv_snapshot().is_empty());

        fs::write(pdir.join("plugin.wasm"), b"not-valid-wasm").unwrap();
        assert!(mgr.reload_plugin("demo-reload", false).is_err());
        assert!(mgr.plugins.contains_key("demo-reload"));
        assert!(mgr.load_errors.contains_key(&pdir));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn kv_persists_to_disk_and_reloads_across_instances() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("tul-plugin-kv-test-{unique}"));
        let pdir = root.join("plugins").join("kv-demo");
        let proj_a_kv = root.join("proj-a/.tulstudio/plugins");
        let proj_b_kv = root.join("proj-b/.tulstudio/plugins");
        fs::create_dir_all(&pdir).unwrap();

        let toml = r#"
id = "kv-demo"
name = "KV Demo"
version = "0.1.0"
wasm_path = "plugin.wasm"

[permissions]
panels = true
storage = true

[[panels]]
id = "main"
title = "KV"
"#;
        fs::write(pdir.join("plugin.toml"), toml).unwrap();

        // Guest writes key "threads" = "[{\"id\":\"t1\"}]" on plugin_init if missing,
        // or reads it via host_kv_get. Simplest: test host_kv_set via wat on plugin_init,
        // and verify disk persistence + project isolation via PluginManager::set_kv_root.
        let key = b"threads";
        let val = br#"[{"id":"t1","title":"Project A"}]"#;
        let key_esc: String = key.iter().map(|b| format!("\\{:02x}", b)).collect();
        let val_esc: String = val.iter().map(|b| format!("\\{:02x}", b)).collect();
        let wat_src = format!(
            r#"(module
                (import "tul_host" "host_kv_set" (func $kv_set (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 128) "{key_esc}")
                (data (i32.const 256) "{val_esc}")
                (func (export "tul_alloc") (param i32) (result i32)
                    i32.const 1024
                )
                (func (export "tul_free") (param i32 i32))
                (func (export "plugin_init") (result i32)
                    i32.const 0
                )
                (func (export "plugin_render") (param i32 i32) (result i64)
                    (drop (call $kv_set (i32.const 128) (i32.const {klen}) (i32.const 256) (i32.const {vlen})))
                    i64.const 0
                )
            )"#,
            klen = key.len(),
            vlen = val.len()
        );
        let wasm_bytes = wat::parse_str(&wat_src).unwrap();
        fs::write(pdir.join("plugin.wasm"), &wasm_bytes).unwrap();

        let mut mgr = PluginManager::default();
        mgr.set_kv_root(proj_a_kv.clone());
        mgr.load_directory(&root.join("plugins"));
        assert!(
            mgr.plugins.contains_key("kv-demo"),
            "load_errors: {:?}",
            mgr.load_errors
        );
        let render_res = mgr.plugins.get("kv-demo").unwrap().lock().unwrap().render_panel("main");
        assert_eq!(
            mgr.plugins.get("kv-demo").unwrap().lock().unwrap().kv_snapshot().get("threads"),
            Some(&val.to_vec()),
            "render_res={render_res:?}, kv_path={:?}",
            mgr.plugins.get("kv-demo").unwrap().lock().unwrap().store.data().kv_storage_path
        );
        let kv_file_a = proj_a_kv.join("kv-demo/kv.json");
        assert!(kv_file_a.is_file());
        assert_eq!(
            load_kv_from_disk(&kv_file_a).get("threads"),
            Some(&val.to_vec())
        );

        // Switching to proj-b isolates KV state (empty in proj-b).
        mgr.set_kv_root(proj_b_kv.clone());
        assert!(mgr.plugins.get("kv-demo").unwrap().lock().unwrap().kv_snapshot().is_empty());

        // Switching back to proj-a restores proj-a's persisted KV from disk.
        mgr.set_kv_root(proj_a_kv.clone());
        assert_eq!(
            mgr.plugins.get("kv-demo").unwrap().lock().unwrap().kv_snapshot().get("threads"),
            Some(&val.to_vec())
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn loads_real_rust_go_lang_wasm_plugin_and_exposes_lsp_and_dap() {
        let plugin_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/go-lang-rs")
            .canonicalize()
            .expect("plugins/go-lang-rs should exist");

        let mut mgr = PluginManager::default();
        mgr.load_directory(plugin_dir.parent().unwrap());
        assert!(
            mgr.plugins.contains_key("go-lang-rs"),
            "load_errors: {:?}",
            mgr.load_errors
        );

        let langs = mgr.all_languages();
        assert!(langs.iter().any(|(pid, l)| *pid == "go-lang-rs" && l.id == "go"));

        let lsps = mgr.all_lsp_servers();
        assert!(lsps.iter().any(|(pid, s)| *pid == "go-lang-rs" && s.id == "gopls"));

        let daps = mgr.all_dap_adapters();
        assert!(daps.iter().any(|(pid, d)| *pid == "go-lang-rs" && d.id == "dlv"));

        assert!(!mgr.all_panels().iter().any(|(pid, _)| *pid == "go-lang-rs"));
    }

    #[test]
    fn loads_real_rust_theme_pack_wasm_plugin_with_ten_themes() {
        let plugin_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/theme-pack-rs")
            .canonicalize()
            .expect("plugins/theme-pack-rs should exist");

        let mut mgr = PluginManager::default();
        mgr.load_directory(plugin_dir.parent().unwrap());
        assert!(
            mgr.plugins.contains_key("theme-pack-rs"),
            "load_errors: {:?}",
            mgr.load_errors
        );

        let themes: Vec<_> = mgr
            .all_themes()
            .into_iter()
            .filter(|(pid, _)| *pid == "theme-pack-rs")
            .collect();
        assert_eq!(themes.len(), 10);
        assert!(themes.iter().any(|(_, t)| t.id == "catppuccin-mocha"));
        assert!(themes.iter().any(|(_, t)| t.id == "tokyo-night-storm"));
        for expected_id in ["spectrum-pro", "solarized-dark", "solarized-light", "obsidian-violet"] {
            let (_, found) = themes
                .iter()
                .find(|(_, t)| t.id == expected_id)
                .unwrap_or_else(|| panic!("missing theme {expected_id}"));
            assert!(
                found.editor.is_some(),
                "{expected_id} should define [themes.editor]"
            );
            assert!(
                found.syntax.is_some(),
                "{expected_id} should define [themes.syntax]"
            );
            if expected_id == "solarized-light" {
                assert_eq!(found.base, "light");
            }
        }
        assert!(!mgr.all_panels().iter().any(|(pid, _)| *pid == "theme-pack-rs"));
    }

    #[test]
    fn debug_state_records_traces_redacts_secrets_and_proxies_kv() {
        let mut manifest = PluginManifest::from_toml(
            r#"
id = "dbg-test"
name = "Debug Test"
version = "0.1.0"
[permissions]
storage = true
settings = true
[[settings]]
key = "api_key"
label = "API Key"
kind = { type = "secret" }
default = "super-secret-value"
"#,
        )
        .unwrap();
        manifest.settings[0].default = Value::String("super-secret-value".into());
        let state = std::sync::Arc::new(std::sync::Mutex::new(HostState::new_for_proxy(
            manifest, None,
        )));

        let set_resp = crate::debug::dispatch_proxy_request(
            &state,
            &serde_json::json!({ "op": "host_kv_set", "key": "counter", "value": "42" }),
        );
        assert_eq!(set_resp["ok"], true);

        let get_resp = crate::debug::dispatch_proxy_request(
            &state,
            &serde_json::json!({ "op": "host_kv_get", "key": "counter" }),
        );
        assert_eq!(get_resp["value"], "42");

        let guard = state.lock().unwrap();
        let snap = guard.debug.snapshot_from(&guard);
        assert_eq!(snap.kv.get("counter").map(String::as_str), Some("42"));
        assert_eq!(
            snap.settings.get("api_key").and_then(Value::as_str),
            Some("***REDACTED***")
        );
        assert!(!snap.recent_traces.is_empty());
    }

    #[test]
    fn load_directory_with_disabled_skips_and_toggles_plugin() {
        let plugins_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins");
        if !plugins_root.join("theme-pack-rs/plugin.toml").is_file() {
            return;
        }
        let mut disabled = std::collections::BTreeSet::new();
        disabled.insert("theme-pack-rs".to_string());
        let mut mgr = PluginManager::default();
        mgr.load_directory_with_disabled(&plugins_root, &disabled);
        assert!(mgr.discovered_plugins.contains_key("theme-pack-rs"));
        assert!(!mgr.is_plugin_enabled("theme-pack-rs"));

        let enabled_id = mgr.enable_plugin("theme-pack-rs").expect("enable theme-pack-rs");
        assert_eq!(enabled_id, "theme-pack-rs");
        assert!(mgr.is_plugin_enabled("theme-pack-rs"));

        assert!(mgr.disable_plugin("theme-pack-rs"));
        assert!(!mgr.is_plugin_enabled("theme-pack-rs"));
        assert!(mgr.discovered_plugins.contains_key("theme-pack-rs"));
    }

    #[test]
    fn host_preview_theme_requires_themes_permission() {
        let mut st = HostState::new(PluginManifest::from_toml(
            r#"
id = "no-theme"
name = "No Theme"
version = "0.1.0"
[permissions]
panels = true
"#,
        ).unwrap());
        assert!(!st.manifest.permissions.themes);
        assert!(st.pending_theme_preview.is_none());
        st.manifest.permissions.themes = true;
        st.pending_theme_preview = Some(Some(ThemeContribution {
            id: "preview-1".into(),
            name: "Preview 1".into(),
            ..Default::default()
        }));
        assert!(st.pending_theme_preview.take().flatten().is_some());
    }

    #[test]
    fn loads_real_rust_lang_wasm_plugin_and_exposes_lsp_and_dap() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/rust-lang-rs");
        if !dir.join("plugin.wasm").is_file() {
            return;
        }
        let mut mgr = PluginManager::default();
        let id = mgr.load_plugin_dir(&dir).expect("load rust-lang-rs");
        assert_eq!(id, "rust-lang-rs");
        assert!(mgr.all_lsp_servers().iter().any(|(pid, l)| pid == "rust-lang-rs" && l.language_id == "rust"));
        assert!(mgr.all_dap_adapters().iter().any(|(pid, d)| pid == "rust-lang-rs" && d.language_id == "rust"));
        assert!(!mgr.all_panels().iter().any(|(pid, _)| pid == "rust-lang-rs"));
    }

    #[test]
    fn host_snapshot_handoff_and_secret_redaction_work() {
        let mut engine_cfg = Config::default();
        engine_cfg.consume_fuel(true);
        let engine = Engine::new(&engine_cfg);

        let no_perm_manifest = PluginManifest::from_toml(
            r#"
id = "no-perm"
name = "No Perm"
version = "0.1.0"
[permissions]
workspace_read = true
"#,
        )
        .unwrap();
        let wat = r#"
            (module
                (import "tul_host" "host_capture_snapshot" (func $snap (param i32) (result i32)))
                (import "tul_host" "host_agent_handoff" (func $handoff (param i32 i32) (result i32)))
                (import "tul_host" "host_get_active_context" (func $ctx (param i32 i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 0) "{\"prompt\":\"hi\",\"open_agent_panel\":true}")
                (data (i32.const 64) "{\"prompt\":\"   \",\"open_agent_panel\":true}")
                (func (export "call_snap") (param i32) (result i32)
                    local.get 0
                    call $snap)
                (func (export "call_handoff") (param i32 i32) (result i32)
                    local.get 0
                    local.get 1
                    call $handoff)
                (func (export "call_ctx") (result i32)
                    i32.const 256
                    i32.const 1024
                    call $ctx)
            )
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let mut linker = Linker::new(&engine);
        register_tul_host_imports(&mut linker).unwrap();

        // Permission denied without devtools_read / clipboard
        let mut store = Store::new(&engine, HostState::new(no_perm_manifest));
        store.set_fuel(1_000_000).unwrap();
        let inst = linker.instantiate(&mut store, &module).unwrap().start(&mut store).unwrap();
        let call_snap = inst.get_typed_func::<i32, i32>(&mut store, "call_snap").unwrap();
        let call_handoff = inst.get_typed_func::<(i32, i32), i32>(&mut store, "call_handoff").unwrap();
        let call_ctx = inst.get_typed_func::<(), i32>(&mut store, "call_ctx").unwrap();
        assert_eq!(call_snap.call(&mut store, 1).unwrap(), tul_plugin_abi::host_error::PERMISSION_DENIED);
        let payload_ok = r#"{"prompt":"hi","open_agent_panel":true}"#;
        let payload_empty = r#"{"prompt":"   ","open_agent_panel":true}"#;
        assert_eq!(call_handoff.call(&mut store, (0, payload_ok.len() as i32)).unwrap(), tul_plugin_abi::host_error::PERMISSION_DENIED);

        // Secret path redaction in host_get_active_context
        store.data_mut().active_context = ActiveContext {
            workspace_root: "/tmp/ws".into(),
            active_file: Some("/tmp/ws/.env".into()),
            selection_snippet: Some("API_KEY=secret123".into()),
            ..Default::default()
        };
        let n = call_ctx.call(&mut store, ()).unwrap();
        assert!(n > 0);
        let mem = inst.get_memory(&mut store, "memory").unwrap();
        let mut buf = vec![0u8; n as usize];
        mem.read(&store, 256, &mut buf).unwrap();
        let ctx_json: ActiveContext = serde_json::from_slice(&buf).unwrap();
        assert!(ctx_json.selection_snippet.is_none(), "expected secret snippet redacted");

        // Granted devtools_read + clipboard
        let full_manifest = PluginManifest::from_toml(
            r#"
id = "with-perm"
name = "With Perm"
version = "0.1.0"
[permissions]
devtools_read = true
clipboard = true
workspace_read = true
"#,
        )
        .unwrap();
        let mut store2 = Store::new(&engine, HostState::new(full_manifest));
        store2.set_fuel(1_000_000).unwrap();
        let inst2 = linker.instantiate(&mut store2, &module).unwrap().start(&mut store2).unwrap();
        let call_snap2 = inst2.get_typed_func::<i32, i32>(&mut store2, "call_snap").unwrap();
        let call_handoff2 = inst2.get_typed_func::<(i32, i32), i32>(&mut store2, "call_handoff").unwrap();

        assert_eq!(call_snap2.call(&mut store2, 0).unwrap(), 0);
        assert_eq!(store2.data().pending_snapshot_request, Some(false));
        assert_eq!(call_snap2.call(&mut store2, 1).unwrap(), 0);
        assert_eq!(store2.data().pending_snapshot_request, Some(true));
        // Logical OR preserves true even if a subsequent layout-only request arrives
        assert_eq!(call_snap2.call(&mut store2, 0).unwrap(), 0);
        assert_eq!(store2.data().pending_snapshot_request, Some(true));

        assert_eq!(call_handoff2.call(&mut store2, (64, payload_empty.len() as i32)).unwrap(), tul_plugin_abi::host_error::INVALID_ARGUMENT);
        assert_eq!(call_handoff2.call(&mut store2, (0, payload_ok.len() as i32)).unwrap(), 0);
        assert_eq!(
            store2.data().pending_agent_handoff,
            Some(tul_plugin_abi::AgentHandoffRequest {
                prompt: "hi".into(),
                open_agent_panel: true,
            })
        );
    }

    #[test]
    fn loads_real_feedback_steer_wasm_plugin_and_handles_capture_events() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/feedback-steer-rs");
        if !dir.join("plugin.wasm").is_file() {
            return;
        }
        let mut inst = WasmPluginInstance::load_from_dir(&dir).expect("load feedback-steer-rs");
        assert_eq!(inst.manifest().id, "feedback-steer-rs");
        inst.set_active_context(ActiveContext {
            workspace_root: "/tmp/ws".into(),
            active_file: Some("/tmp/ws/src/app.rs".into()),
            cursor_line: Some(12),
            cursor_col: Some(4),
            active_panel: Some("Code View (file_editor)".into()),
            active_theme: Some("Orbit (orbit)".into()),
            latest_layout_snapshot: Some(".tul-plan/snapshots/layout-7.json".into()),
            latest_screenshot: Some(".tul-plan/snapshots/screenshot-7.png".into()),
            ..Default::default()
        });
        assert!(inst.dispatch_command("feedback.capture").unwrap());
        let tree = inst.render_panel("feedback-steer").expect("render feedback-steer");
        let json = serde_json::to_string(&tree).unwrap();
        assert!(json.contains("src/app.rs:12:4"), "expected file:line:col in UI: {json}");
        assert!(json.contains("Orbit (orbit)"), "expected active theme in UI: {json}");
        assert!(json.contains("layout-7.json"), "expected layout snapshot path in UI: {json}");
        assert!(json.contains("Send to Active Agent"), "expected handoff button in UI: {json}");

        assert!(inst.dispatch_event(&UiEvent::Click { id: "capture-layout".into() }).unwrap());
        assert_eq!(inst.take_snapshot_request(), Some(false));
        assert!(inst.dispatch_event(&UiEvent::Click { id: "capture-screenshot".into() }).unwrap());
        assert_eq!(inst.take_snapshot_request(), Some(true));
    }
}
