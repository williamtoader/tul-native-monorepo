use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::client::LspClient;
use super::{lsp_language_id, path_to_uri, LspKind, LspNotification, LspServerStatus};

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn binary_runs_ok(bin: &Path, check_arg: &str) -> bool {
    Command::new(bin)
        .arg(check_arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn discover_rust_analyzer() -> Option<(PathBuf, Vec<String>, String)> {
    let mut candidates = Vec::new();
    if let Some(p) = find_in_path("rust-analyzer") {
        candidates.push(p);
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(home).join(".cargo/bin/rust-analyzer"));
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin/rust-analyzer"));
    if let Ok(out) = Command::new("rustup").args(["which", "rust-analyzer"]).output() {
        if out.status.success() {
            let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            candidates.push(p);
        }
    }
    for cand in candidates {
        if cand.is_file() && binary_runs_ok(&cand, "--version") {
            return Some((cand, Vec::new(), "rust-analyzer".to_string()));
        }
    }
    None
}

fn workspace_node_modules_trusted() -> bool {
    std::env::var("TUL_TRUST_WORKSPACE_NODE_MODULES")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub fn discover_ts_lsp(root: &Path) -> Option<(PathBuf, Vec<String>, String)> {
    if workspace_node_modules_trusted() {
        let local_tsls = root.join("node_modules/.bin/typescript-language-server");
        if local_tsls.is_file() && binary_runs_ok(&local_tsls, "--version") {
            return Some((
                local_tsls,
                vec!["--stdio".to_string()],
                "typescript-language-server".to_string(),
            ));
        }
    }
    if let Some(p) = find_in_path("typescript-language-server") {
        if binary_runs_ok(&p, "--version") {
            return Some((
                p,
                vec!["--stdio".to_string()],
                "typescript-language-server".to_string(),
            ));
        }
    }
    if let Some(p) = find_in_path("vtsls") {
        if binary_runs_ok(&p, "--version") {
            return Some((p, vec!["--stdio".to_string()], "vtsls".to_string()));
        }
    }
    if let Some(p) = find_in_path("deno") {
        if binary_runs_ok(&p, "--version") {
            return Some((p, vec!["lsp".to_string()], "deno lsp".to_string()));
        }
    }
    None
}

pub fn discover_plugin_lsp(
    spec: &tul_plugin_abi::LspContribution,
) -> Option<(PathBuf, Vec<String>, String)> {
    if let Some(p) = find_in_path(&spec.command) {
        return Some((p, spec.args.clone(), spec.id.clone()));
    }
    let home = std::env::var("HOME").ok();
    let mut candidates = Vec::new();
    for raw in &spec.fallback_paths {
        if let Some(rest) = raw.strip_prefix("~/") {
            if let Some(ref h) = home {
                candidates.push(PathBuf::from(h).join(rest));
            }
        } else {
            candidates.push(PathBuf::from(raw));
        }
    }
    if let Some(ref h) = home {
        candidates.push(PathBuf::from(h).join("go/bin").join(&spec.command));
    }
    for cand in candidates {
        if cand.is_file() {
            return Some((cand, spec.args.clone(), spec.id.clone()));
        }
    }
    None
}

#[derive(Clone)]
struct OpenDocument {
    kind: LspKind,
    lang_id: String,
    version: i32,
    text: String,
}

struct ServerSlot {
    status: LspServerStatus,
    client: Option<Arc<LspClient>>,
}

impl Default for ServerSlot {
    fn default() -> Self {
        Self {
            status: LspServerStatus::Stopped,
            client: None,
        }
    }
}

pub struct LspManager {
    root: Mutex<PathBuf>,
    root_epoch: AtomicU64,
    /// Dynamic map from normalized server slot key ("rust", "typescript", "go", or plugin language_id)
    /// to its independent `ServerSlot`.
    slots: Mutex<HashMap<String, Arc<Mutex<ServerSlot>>>>,
    /// Dynamic plugin-contributed LSP specs keyed by normalized `language_id`.
    plugin_lsp_specs: Mutex<HashMap<String, tul_plugin_abi::LspContribution>>,
    docs: Mutex<HashMap<PathBuf, OpenDocument>>,
    diagnostics: Mutex<HashMap<PathBuf, Vec<lsp_types::Diagnostic>>>,
    notif_tx: async_channel::Sender<LspNotification>,
    notif_rx: async_channel::Receiver<LspNotification>,
}

impl LspManager {
    pub fn new(root: PathBuf) -> Arc<Self> {
        let (notif_tx, notif_rx) = async_channel::unbounded();
        Arc::new(Self {
            root: Mutex::new(root),
            root_epoch: AtomicU64::new(0),
            slots: Mutex::new(HashMap::new()),
            plugin_lsp_specs: Mutex::new(HashMap::new()),
            docs: Mutex::new(HashMap::new()),
            diagnostics: Mutex::new(HashMap::new()),
            notif_tx,
            notif_rx,
        })
    }

    pub fn register_plugin_lsp_servers(&self, specs: Vec<tul_plugin_abi::LspContribution>) {
        let mut new_keys = std::collections::HashSet::new();
        {
            let mut map = self.plugin_lsp_specs.lock().unwrap();
            map.clear();
            for spec in specs {
                let key = spec.language_id.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    new_keys.insert(key.clone());
                    map.insert(key, spec);
                }
            }
        }
        // Reset or stop plugin-managed LSP slots whose plugin was disabled/removed or re-enabled.
        let kinds_to_check = [LspKind::Rust, LspKind::Go];
        for kind in kinds_to_check {
            let slot_arc = self.slot_mutex(&kind);
            let mut slot = slot_arc.lock().unwrap();
            if new_keys.contains(kind.slot_key()) {
                if matches!(slot.status, LspServerStatus::Unavailable(_)) {
                    slot.status = LspServerStatus::Stopped;
                }
            } else {
                if let Some(client) = slot.client.take() {
                    drop(client);
                }
                slot.status = LspServerStatus::Stopped;
            }
        }
    }

    /// Resolves `(languageId, LspKind)` for a path, checking built-in languages first
    /// and then any dynamically registered plugin LSP contributions by extension.
    pub fn resolve_language_for_path(&self, path: &Path) -> Option<(String, LspKind)> {
        if let Some((lang_id, kind)) = lsp_language_id(path) {
            return Some((lang_id.to_string(), kind));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())?;
        let specs = self.plugin_lsp_specs.lock().unwrap();
        for spec in specs.values() {
            if spec
                .extensions
                .iter()
                .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext))
            {
                let lang = spec.language_id.trim().to_ascii_lowercase();
                let kind = LspKind::from_language_id(&lang);
                return Some((lang, kind));
            }
        }
        None
    }

    fn slot_mutex(&self, kind: &LspKind) -> Arc<Mutex<ServerSlot>> {
        let mut slots = self.slots.lock().unwrap();
        slots
            .entry(kind.slot_key().to_string())
            .or_insert_with(|| Arc::new(Mutex::new(ServerSlot::default())))
            .clone()
    }

    pub fn set_root(self: &Arc<Self>, new_root: PathBuf) {
        {
            let mut r = self.root.lock().unwrap();
            if *r == new_root {
                return;
            }
            *r = new_root;
        }
        self.root_epoch.fetch_add(1, Ordering::SeqCst);
        self.shutdown_all_async();
    }

    pub fn status(&self, kind: LspKind) -> LspServerStatus {
        self.slot_mutex(&kind).lock().unwrap().status.clone()
    }

    pub fn diagnostics_for(&self, path: &Path) -> Vec<lsp_types::Diagnostic> {
        self.diagnostics
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .unwrap_or_default()
    }

    pub async fn recv_notification(&self) -> Result<LspNotification, async_channel::RecvError> {
        let ev = self.notif_rx.recv().await?;
        if let LspNotification::Diagnostics {
            ref path,
            ref diagnostics,
        } = ev
        {
            self.diagnostics
                .lock()
                .unwrap()
                .insert(path.clone(), diagnostics.clone());
        }
        Ok(ev)
    }

    pub fn drain_notifications(&self) -> Vec<LspNotification> {
        let mut out = Vec::new();
        while let Ok(ev) = self.notif_rx.try_recv() {
            if let LspNotification::Diagnostics {
                ref path,
                ref diagnostics,
            } = ev
            {
                self.diagnostics
                    .lock()
                    .unwrap()
                    .insert(path.clone(), diagnostics.clone());
            }
            out.push(ev);
        }
        out
    }

    pub fn retry(self: &Arc<Self>, kind: LspKind) {
        let old_client = {
            let slot_arc = self.slot_mutex(&kind);
            let mut slot = slot_arc.lock().unwrap();
            let client = slot.client.take();
            slot.status = LspServerStatus::Stopped;
            client
        };
        if let Some(client) = old_client {
            std::thread::spawn(move || client.shutdown());
        }
        self.ensure_started(kind);
    }

    pub fn install_rust_analyzer(self: &Arc<Self>) {
        let old_client = {
            let slot_arc = self.slot_mutex(&LspKind::Rust);
            let mut slot = slot_arc.lock().unwrap();
            if matches!(slot.status, LspServerStatus::Starting) {
                return;
            }
            let client = slot.client.take();
            slot.status = LspServerStatus::Starting;
            client
        };
        if let Some(client) = old_client {
            std::thread::spawn(move || client.shutdown());
        }
        let _ = self.notif_tx.send_blocking(LspNotification::StatusChanged {
            kind: LspKind::Rust,
            status: LspServerStatus::Starting,
        });

        let mgr = Arc::clone(self);
        std::thread::Builder::new()
            .name("lsp-install-rust-analyzer".to_string())
            .spawn(move || {
                let res = Command::new("rustup")
                    .args(["component", "add", "rust-analyzer"])
                    .output();
                match res {
                    Ok(out) if out.status.success() => {
                        mgr.slot_mutex(&LspKind::Rust).lock().unwrap().status =
                            LspServerStatus::Stopped;
                        mgr.ensure_started(LspKind::Rust);
                    }
                    Ok(out) => {
                        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        let msg = if stderr.is_empty() {
                            format!("rustup exited with {}", out.status)
                        } else {
                            format!("rustup install failed: {stderr}")
                        };
                        let status = LspServerStatus::Error(msg);
                        mgr.slot_mutex(&LspKind::Rust).lock().unwrap().status = status.clone();
                        let _ = mgr.notif_tx.send_blocking(LspNotification::StatusChanged {
                            kind: LspKind::Rust,
                            status,
                        });
                    }
                    Err(e) => {
                        let status =
                            LspServerStatus::Error(format!("Failed to run rustup: {e}"));
                        mgr.slot_mutex(&LspKind::Rust).lock().unwrap().status = status.clone();
                        let _ = mgr.notif_tx.send_blocking(LspNotification::StatusChanged {
                            kind: LspKind::Rust,
                            status,
                        });
                    }
                }
            })
            .ok();
    }

    pub fn ensure_started(self: &Arc<Self>, kind: LspKind) {
        let should_spawn = {
            let slot_arc = self.slot_mutex(&kind);
            let mut slot = slot_arc.lock().unwrap();
            if slot.client.is_some()
                || matches!(
                    slot.status,
                    LspServerStatus::Starting
                        | LspServerStatus::Unavailable(_)
                        | LspServerStatus::Error(_)
                )
            {
                false
            } else {
                slot.status = LspServerStatus::Starting;
                true
            }
        };
        if !should_spawn {
            return;
        }

        let _ = self.notif_tx.send_blocking(LspNotification::StatusChanged {
            kind: kind.clone(),
            status: LspServerStatus::Starting,
        });

        let start_epoch = self.root_epoch.load(Ordering::SeqCst);
        let mgr = Arc::clone(self);
        std::thread::Builder::new()
            .name(format!("lsp-start-{}", kind.label()))
            .spawn(move || {
                let root = mgr.root.lock().unwrap().clone();
                let plugin_spec = mgr
                    .plugin_lsp_specs
                    .lock()
                    .unwrap()
                    .get(kind.slot_key())
                    .cloned();
                let discovered = match &kind {
                    LspKind::Rust => plugin_spec.as_ref().and_then(|spec| {
                        discover_plugin_lsp(spec).or_else(|| {
                            (spec.command == "rust-analyzer")
                                .then(discover_rust_analyzer)
                                .flatten()
                        })
                    }),
                    LspKind::TypeScript => plugin_spec
                        .as_ref()
                        .and_then(discover_plugin_lsp)
                        .or_else(|| discover_ts_lsp(&root)),
                    LspKind::Go | LspKind::Plugin(_) => {
                        plugin_spec.as_ref().and_then(discover_plugin_lsp)
                    }
                };

                let Some((bin, args, display_name)) = discovered else {
                    let msg = match &kind {
                        LspKind::Rust => {
                            if plugin_spec.is_none() {
                                "Rust LSP plugin (rust-lang-rs) not loaded".to_string()
                            } else {
                                "rust-analyzer component not installed. Run: rustup component add rust-analyzer"
                                    .to_string()
                            }
                        }
                        LspKind::TypeScript => {
                            "Built-in JS/TS fallback (install typescript-language-server for full TS LSP)"
                                .to_string()
                        }
                        LspKind::Go => {
                            if plugin_spec.is_none() {
                                "Go LSP plugin (go-lang-rs) not loaded".to_string()
                            } else {
                                "gopls not installed (run: go install golang.org/x/tools/gopls@latest)"
                                    .to_string()
                            }
                        }
                        LspKind::Plugin(lang) => match &plugin_spec {
                            Some(spec) => format!(
                                "LSP server `{}` for `{lang}` not installed or not on PATH",
                                spec.command
                            ),
                            None => format!("No LSP plugin registered for `{lang}`"),
                        },
                    };
                    let status = LspServerStatus::Unavailable(msg);
                    mgr.slot_mutex(&kind).lock().unwrap().status = status.clone();
                    let _ = mgr
                        .notif_tx
                        .send_blocking(LspNotification::StatusChanged { kind, status });
                    return;
                };

                match LspClient::spawn(
                    kind.clone(),
                    display_name.clone(),
                    &bin,
                    &args,
                    &root,
                    mgr.notif_tx.clone(),
                ) {
                    Ok(client) => match client.initialize(&root) {
                        Ok(()) => {
                            if mgr.root_epoch.load(Ordering::SeqCst) != start_epoch {
                                client.shutdown();
                                return;
                            }
                            let status = LspServerStatus::Ready(display_name);
                            {
                                let slot_arc = mgr.slot_mutex(&kind);
                                let mut slot = slot_arc.lock().unwrap();
                                slot.client = Some(Arc::clone(&client));
                                slot.status = status.clone();
                            }
                            let _ = mgr.notif_tx.send_blocking(LspNotification::StatusChanged {
                                kind: kind.clone(),
                                status,
                            });

                            // Replay currently open documents for this server kind.
                            let open_docs: Vec<(PathBuf, OpenDocument)> = {
                                let guard = mgr.docs.lock().unwrap();
                                guard
                                    .iter()
                                    .filter(|(_, d)| d.kind == kind)
                                    .map(|(p, d)| (p.clone(), d.clone()))
                                    .collect()
                            };
                            for (path, doc) in open_docs {
                                if let Ok(uri) = path_to_uri(&path) {
                                    let _ = client.notify(
                                        "textDocument/didOpen",
                                        json!({
                                            "textDocument": {
                                                "uri": uri,
                                                "languageId": doc.lang_id,
                                                "version": doc.version,
                                                "text": doc.text,
                                            }
                                        }),
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            client.shutdown();
                            let status = LspServerStatus::Error(err);
                            mgr.slot_mutex(&kind).lock().unwrap().status = status.clone();
                            let _ = mgr
                                .notif_tx
                                .send_blocking(LspNotification::StatusChanged { kind, status });
                        }
                    },
                    Err(err) => {
                        let status = LspServerStatus::Error(err);
                        mgr.slot_mutex(&kind).lock().unwrap().status = status.clone();
                        let _ = mgr
                            .notif_tx
                            .send_blocking(LspNotification::StatusChanged { kind, status });
                    }
                }
            })
            .ok();
    }

    fn client_for(&self, kind: &LspKind) -> Option<Arc<LspClient>> {
        self.slot_mutex(kind).lock().unwrap().client.clone()
    }

    pub fn did_open(self: &Arc<Self>, path: &Path, text: String) {
        let Some((lang_id, kind)) = self.resolve_language_for_path(path) else {
            return;
        };
        let path_buf = path.to_path_buf();
        let version = 1;
        self.docs.lock().unwrap().insert(
            path_buf.clone(),
            OpenDocument {
                kind: kind.clone(),
                lang_id: lang_id.clone(),
                version,
                text: text.clone(),
            },
        );
        self.ensure_started(kind.clone());
        if let Some(client) = self.client_for(&kind) {
            if let Ok(uri) = path_to_uri(&path_buf) {
                let _ = client.notify(
                    "textDocument/didOpen",
                    json!({
                        "textDocument": {
                            "uri": uri,
                            "languageId": lang_id,
                            "version": version,
                            "text": text,
                        }
                    }),
                );
            }
        }
    }

    pub fn did_change(self: &Arc<Self>, path: &Path, text: String) {
        let Some((lang_id, kind)) = self.resolve_language_for_path(path) else {
            return;
        };
        let path_buf = path.to_path_buf();
        let (version, was_open) = {
            let mut docs = self.docs.lock().unwrap();
            if let Some(doc) = docs.get_mut(&path_buf) {
                doc.version += 1;
                doc.text = text.clone();
                (doc.version, true)
            } else {
                docs.insert(
                    path_buf.clone(),
                    OpenDocument {
                        kind: kind.clone(),
                        lang_id: lang_id.clone(),
                        version: 1,
                        text: text.clone(),
                    },
                );
                (1, false)
            }
        };
        if let Some(client) = self.client_for(&kind) {
            if let Ok(uri) = path_to_uri(&path_buf) {
                if was_open {
                    let _ = client.notify(
                        "textDocument/didChange",
                        json!({
                            "textDocument": { "uri": uri, "version": version },
                            "contentChanges": [{ "text": text }]
                        }),
                    );
                } else {
                    let _ = client.notify(
                        "textDocument/didOpen",
                        json!({
                            "textDocument": {
                                "uri": uri,
                                "languageId": lang_id,
                                "version": version,
                                "text": text,
                            }
                        }),
                    );
                }
            }
        }
    }

    pub fn did_save(&self, path: &Path, text: String) {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return;
        };
        if let Some(client) = self.client_for(&kind) {
            if let Ok(uri) = path_to_uri(path) {
                let _ = client.notify(
                    "textDocument/didSave",
                    json!({
                        "textDocument": { "uri": uri },
                        "text": text,
                    }),
                );
            }
        }
    }

    pub fn did_close(&self, path: &Path) {
        let removed = self.docs.lock().unwrap().remove(path);
        if let Some(doc) = removed {
            if let Some(client) = self.client_for(&doc.kind) {
                if let Ok(uri) = path_to_uri(path) {
                    let _ = client.notify(
                        "textDocument/didClose",
                        json!({ "textDocument": { "uri": uri } }),
                    );
                }
            }
        }
    }

    fn sync_before_request(self: &Arc<Self>, path: &Path, text: &str) {
        let needs_sync = {
            let docs = self.docs.lock().unwrap();
            match docs.get(path) {
                Some(doc) => doc.text != text,
                None => true,
            }
        };
        if needs_sync {
            self.did_change(path, text.to_string());
        }
    }

    pub fn complete(
        self: &Arc<Self>,
        path: &Path,
        lang: &str,
        source_text: &str,
        offset: usize,
        position: lsp_types::Position,
        use_lsp: bool,
        include_buffer_words: bool,
        invoked: bool,
    ) -> anyhow::Result<lsp_types::CompletionResponse> {
        let mut lsp_items: Vec<lsp_types::CompletionItem> = Vec::new();
        if use_lsp {
            if let Some((_, kind)) = self.resolve_language_for_path(path) {
                self.sync_before_request(path, source_text);
                if let Some(client) = self.client_for(&kind) {
                    if let Ok(uri) = path_to_uri(path) {
                        let params = json!({
                            "textDocument": { "uri": uri },
                            "position": { "line": position.line, "character": position.character },
                        });
                        if let Ok(val) =
                            client.request("textDocument/completion", params, Duration::from_secs(2))
                        {
                            if !val.is_null() {
                                if let Ok(resp) =
                                    serde_json::from_value::<lsp_types::CompletionResponse>(val)
                                {
                                    match resp {
                                        lsp_types::CompletionResponse::Array(items) => {
                                            lsp_items = items;
                                        }
                                        lsp_types::CompletionResponse::List(list) => {
                                            lsp_items = list.items;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let merged = super::completions::build_merged_completions(
            lsp_items,
            lang,
            source_text,
            offset,
            include_buffer_words,
            invoked,
        );
        Ok(lsp_types::CompletionResponse::Array(merged))
    }

    pub fn hover(
        &self,
        path: &Path,
        position: lsp_types::Position,
        word: &str,
    ) -> anyhow::Result<Option<lsp_types::Hover>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(None);
        };
        if let Some(client) = self.client_for(&kind) {
            let uri = path_to_uri(path)?;
            let params = json!({
                "textDocument": { "uri": uri },
                "position": { "line": position.line, "character": position.character },
            });
            let val = client
                .request("textDocument/hover", params, Duration::from_secs(3))
                .map_err(|e| anyhow::anyhow!(e))?;
            if val.is_null() {
                return Ok(None);
            }
            let hover: lsp_types::Hover = serde_json::from_value(val)?;
            return Ok(Some(hover));
        }

        if kind == LspKind::TypeScript {
            return Ok(fallback_ts_hover(word));
        }
        Ok(None)
    }

    pub fn definition(
        &self,
        path: &Path,
        position: lsp_types::Position,
    ) -> anyhow::Result<Vec<lsp_types::LocationLink>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(Vec::new());
        };
        let Some(client) = self.client_for(&kind) else {
            return Ok(Vec::new());
        };
        let uri = path_to_uri(path)?;
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": position.line, "character": position.character },
        });
        let val = client
            .request("textDocument/definition", params, Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!(e))?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        let resp: lsp_types::GotoDefinitionResponse = serde_json::from_value(val)?;
        let links = match resp {
            lsp_types::GotoDefinitionResponse::Scalar(loc) => vec![location_to_link(loc)],
            lsp_types::GotoDefinitionResponse::Array(locs) => {
                locs.into_iter().map(location_to_link).collect()
            }
            lsp_types::GotoDefinitionResponse::Link(links) => links,
        };
        Ok(links)
    }

    pub fn code_actions(
        &self,
        path: &Path,
        range: lsp_types::Range,
        diagnostics: Vec<lsp_types::Diagnostic>,
    ) -> anyhow::Result<Vec<lsp_types::CodeActionOrCommand>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(Vec::new());
        };
        let Some(client) = self.client_for(&kind) else {
            return Ok(Vec::new());
        };
        let uri = path_to_uri(path)?;
        let params = json!({
            "textDocument": { "uri": uri },
            "range": range,
            "context": { "diagnostics": diagnostics },
        });
        let val = client
            .request("textDocument/codeAction", params, Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!(e))?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_value(val).unwrap_or_default())
    }

    pub fn rename(
        &self,
        path: &Path,
        position: lsp_types::Position,
        new_name: &str,
    ) -> anyhow::Result<Option<lsp_types::WorkspaceEdit>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(None);
        };
        let Some(client) = self.client_for(&kind) else {
            return Ok(None);
        };
        let uri = path_to_uri(path)?;
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": position.line, "character": position.character },
            "newName": new_name,
        });
        let val = client
            .request("textDocument/rename", params, Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!(e))?;
        if val.is_null() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_value(val)?))
    }

    pub fn references(
        &self,
        path: &Path,
        position: lsp_types::Position,
    ) -> anyhow::Result<Vec<lsp_types::Location>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(Vec::new());
        };
        let Some(client) = self.client_for(&kind) else {
            return Ok(Vec::new());
        };
        let uri = path_to_uri(path)?;
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": position.line, "character": position.character },
            "context": { "includeDeclaration": true },
        });
        let val = client
            .request("textDocument/references", params, Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!(e))?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_value(val).unwrap_or_default())
    }

    pub fn formatting(
        &self,
        path: &Path,
        tab_size: u32,
        insert_spaces: bool,
    ) -> anyhow::Result<Vec<lsp_types::TextEdit>> {
        let Some((_, kind)) = self.resolve_language_for_path(path) else {
            return Ok(Vec::new());
        };
        let Some(client) = self.client_for(&kind) else {
            return Ok(Vec::new());
        };
        let uri = path_to_uri(path)?;
        let params = json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces,
            },
        });
        let val = client
            .request("textDocument/formatting", params, Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!(e))?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_value(val).unwrap_or_default())
    }

    pub fn shutdown_all_async(&self) {
        let slot_arcs: Vec<_> = self.slots.lock().unwrap().values().cloned().collect();
        let mut clients = Vec::new();
        for slot_arc in slot_arcs {
            let mut slot = slot_arc.lock().unwrap();
            if let Some(client) = slot.client.take() {
                clients.push(client);
            }
            slot.status = LspServerStatus::Stopped;
        }
        if !clients.is_empty() {
            std::thread::spawn(move || {
                for client in clients {
                    client.shutdown();
                }
            });
        }
    }

    pub fn shutdown_all(&self) {
        let slot_arcs: Vec<_> = self.slots.lock().unwrap().values().cloned().collect();
        let mut clients = Vec::new();
        for slot_arc in slot_arcs {
            let mut slot = slot_arc.lock().unwrap();
            if let Some(client) = slot.client.take() {
                clients.push(client);
            }
            slot.status = LspServerStatus::Stopped;
        }
        for client in clients {
            client.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_plugin_lsp_registers_and_resolves_by_extension() {
        let mgr = LspManager::new(PathBuf::from("/tmp"));
        mgr.register_plugin_lsp_servers(vec![tul_plugin_abi::LspContribution {
            id: "pyright".into(),
            language_id: "python".into(),
            extensions: vec!["py".into(), ".pyi".into()],
            command: "pyright-langserver".into(),
            args: vec!["--stdio".into()],
            fallback_paths: vec![],
        }]);
        let resolved = mgr.resolve_language_for_path(Path::new("/tmp/app.py"));
        assert_eq!(
            resolved,
            Some(("python".to_string(), LspKind::Plugin("python".to_string())))
        );
        assert_eq!(
            mgr.status(LspKind::Plugin("python".to_string())),
            LspServerStatus::Stopped
        );
    }

    #[test]
    fn rust_lsp_requires_rust_lang_plugin_spec() {
        let mgr = LspManager::new(PathBuf::from("/tmp"));
        mgr.register_plugin_lsp_servers(Vec::new());
        mgr.ensure_started(LspKind::Rust);
        // Wait briefly for the lightweight probe thread to record Unavailable status.
        for _ in 0..40 {
            if matches!(mgr.status(LspKind::Rust), LspServerStatus::Unavailable(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        match mgr.status(LspKind::Rust) {
            LspServerStatus::Unavailable(msg) => {
                assert!(
                    msg.contains("rust-lang-rs"),
                    "expected rust-lang-rs message, got: {msg}"
                );
            }
            other => panic!("expected Unavailable when rust-lang-rs not loaded, got: {other:?}"),
        }

        // Re-registering rust-lang-rs resets Unavailable back to Stopped so it can start cleanly.
        mgr.register_plugin_lsp_servers(vec![tul_plugin_abi::LspContribution {
            id: "rust-analyzer".into(),
            language_id: "rust".into(),
            extensions: vec!["rs".into()],
            command: "rust-analyzer".into(),
            args: vec![],
            fallback_paths: vec![],
        }]);
        assert_eq!(mgr.status(LspKind::Rust), LspServerStatus::Stopped);
    }
}

impl Drop for LspManager {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

fn location_to_link(loc: lsp_types::Location) -> lsp_types::LocationLink {
    lsp_types::LocationLink {
        origin_selection_range: None,
        target_uri: loc.uri,
        target_range: loc.range,
        target_selection_range: loc.range,
    }
}

fn fallback_ts_hover(word: &str) -> Option<lsp_types::Hover> {
    let doc = match word {
        "page" => "**`page: TulPage`** — Active sandbox window controller (`getById`, `getByRole`, `getByText`, `resize`, `screenshot`, `snapshot`).",
        "expect" => "**`expect(locator)`** — Auto-waiting Playwright assertion (`toBeVisible`, `toContainText`, `toHaveValue`, `toBeChecked`, `toBeEnabled`).",
        "test" => "**`test(name: string, fn: () => Promise<void>)`** — Defines a TulStudio E2E test case.",
        "getById" => "**`page.getById(id: string): Locator`** — Selects element matching GPUI `.id(id)`.",
        "fill" => "**`locator.fill(value: string): Promise<void>`** — Clicks, clears (`Cmd+A` + `Backspace`), and types `value`.",
        "click" => "**`locator.click(): Promise<void>`** — Auto-waits until visible & strict-unique, then clicks center.",
        "resize" => "**`page.resize(width: number, height: number): Promise<void>`** — Resizes the native sandbox window.",
        "screenshot" => "**`page.screenshot(name?: string): Promise<string>`** — Captures an offscreen Metal PNG screenshot.",
        _ => return None,
    };
    Some(lsp_types::Hover {
        contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: doc.to_string(),
        }),
        range: None,
    })
}
