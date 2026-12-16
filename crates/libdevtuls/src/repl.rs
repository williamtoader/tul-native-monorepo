//! Persistent browser-DevTools-style JavaScript REPL session backed by `denoshim`.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use denoshim::{ConsoleLevel, ConsoleOutput, EngineOptions, Error as DenoError, JsEngine};
use serde::{Deserialize, Serialize};

use crate::js_engine::{init_extension, JsEngineState};
use crate::runner::SandboxSession;
use crate::trace::RunTrace;

const MAX_REPL_HISTORY: usize = 500;

/// Persistent command history with DevTools/shell-style Up/Down cursor & draft restoration.
#[derive(Clone, Debug, Default)]
pub struct ReplHistory {
    entries: Vec<String>,
    cursor: Option<usize>,
    draft: String,
    storage_path: Option<PathBuf>,
}

impl ReplHistory {
    pub fn new(storage_path: Option<PathBuf>) -> Self {
        Self {
            entries: Vec::new(),
            cursor: None,
            draft: String::new(),
            storage_path,
        }
    }

    pub fn default_path() -> PathBuf {
        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".cache/tul-studio/repl_history.txt")
        } else {
            std::env::temp_dir().join("tul-studio-repl-history.txt")
        }
    }

    pub fn load_default() -> Self {
        Self::load_from_path(Self::default_path())
    }

    pub fn load_from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut history = Self::new(Some(path.clone()));
        if let Ok(raw) = fs::read_to_string(&path) {
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let decoded = serde_json::from_str::<String>(trimmed)
                    .unwrap_or_else(|_| trimmed.to_string());
                if !decoded.trim().is_empty()
                    && history.entries.last().map(String::as_str) != Some(decoded.as_str())
                {
                    history.entries.push(decoded);
                }
            }
            if history.entries.len() > MAX_REPL_HISTORY {
                let excess = history.entries.len() - MAX_REPL_HISTORY;
                history.entries.drain(..excess);
            }
        }
        history
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    pub fn push(&mut self, entry: &str) {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            self.reset_cursor();
            return;
        }
        if self.entries.last().map(String::as_str) != Some(trimmed) {
            self.entries.push(trimmed.to_string());
            if self.entries.len() > MAX_REPL_HISTORY {
                let excess = self.entries.len() - MAX_REPL_HISTORY;
                self.entries.drain(..excess);
            }
            let _ = self.save();
        }
        self.reset_cursor();
    }

    pub fn reset_cursor(&mut self) {
        self.cursor = None;
        self.draft.clear();
    }

    pub fn prev_entry(&mut self, current_input: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        match self.cursor {
            None => {
                self.draft = current_input.to_string();
                let idx = self.entries.len() - 1;
                self.cursor = Some(idx);
                Some(&self.entries[idx])
            }
            Some(0) => Some(&self.entries[0]),
            Some(idx) => {
                let next_idx = idx - 1;
                self.cursor = Some(next_idx);
                Some(&self.entries[next_idx])
            }
        }
    }

    pub fn next_entry(&mut self) -> Option<&str> {
        let idx = self.cursor?;
        if idx + 1 < self.entries.len() {
            let next_idx = idx + 1;
            self.cursor = Some(next_idx);
            Some(&self.entries[next_idx])
        } else {
            self.cursor = None;
            Some(&self.draft)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(ref path) = self.storage_path else {
            return Ok(());
        };
        save_history_to_path(path, &self.entries)
    }
}

fn save_history_to_path(path: &Path, entries: &[String]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create history dir: {e}"))?;
    }
    let mut out = String::new();
    for entry in entries {
        if let Ok(encoded) = serde_json::to_string(entry) {
            out.push_str(&encoded);
            out.push('\n');
        }
    }
    fs::write(path, out.as_bytes()).map_err(|e| format!("Failed to save history: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplEvalResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    pub formatted: String,
    #[serde(default)]
    pub logs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Deserialize)]
struct SerializedJsValue {
    #[allow(dead_code)]
    kind: String,
    value: Option<serde_json::Value>,
    formatted: String,
}

enum ReplCmd {
    Eval {
        code: String,
        timeout: Duration,
        reply: Sender<ReplEvalResult>,
    },
    SetSelection {
        elements: Vec<crate::protocol::ElementInfo>,
        reply: Sender<Result<(), String>>,
    },
    Complete {
        prefix: String,
        reply: Sender<Result<Vec<String>, String>>,
    },
    Reset {
        reply: Sender<Result<(), String>>,
    },
    Shutdown,
}

/// A persistent V8 isolate bound to a [`SandboxSession`] for interactive DevTools evaluation.
pub struct JsReplSession {
    tx: Sender<ReplCmd>,
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl JsReplSession {
    pub fn new(session: Arc<SandboxSession>) -> Result<Self, String> {
        denoshim::init_platform();
        let (tx, rx) = mpsc::channel::<ReplCmd>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        let handle = std::thread::Builder::new()
            .name("libdevtuls-js-repl".to_string())
            .spawn(move || repl_worker_loop(session, rx, ready_tx))
            .map_err(|e| format!("Failed to spawn JS REPL thread: {e}"))?;

        ready_rx
            .recv()
            .map_err(|e| format!("JS REPL worker exited during startup: {e}"))??;

        Ok(Self {
            tx,
            handle: Mutex::new(Some(handle)),
        })
    }

    pub fn eval(&self, code: &str, timeout: Duration) -> ReplEvalResult {
        let (reply_tx, reply_rx) = mpsc::channel();
        if self
            .tx
            .send(ReplCmd::Eval {
                code: code.to_string(),
                timeout,
                reply: reply_tx,
            })
            .is_err()
        {
            return ReplEvalResult {
                ok: false,
                value: None,
                formatted: String::new(),
                logs: Vec::new(),
                error: Some("JS REPL worker thread is no longer running".to_string()),
                duration_ms: 0,
            };
        }

        reply_rx.recv().unwrap_or_else(|_| ReplEvalResult {
            ok: false,
            value: None,
            formatted: String::new(),
            logs: Vec::new(),
            error: Some("JS REPL evaluation channel closed".to_string()),
            duration_ms: 0,
        })
    }

    pub fn reset(&self) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ReplCmd::Reset { reply: reply_tx })
            .map_err(|_| "JS REPL worker is closed".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "JS REPL reset reply channel closed".to_string())?
    }

    pub fn set_selection(&self, elements: Vec<crate::protocol::ElementInfo>) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ReplCmd::SetSelection {
                elements,
                reply: reply_tx,
            })
            .map_err(|_| "JS REPL worker is closed".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "JS REPL selection reply channel closed".to_string())?
    }

    pub fn complete(&self, prefix: &str) -> Result<Vec<String>, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ReplCmd::Complete {
                prefix: prefix.to_string(),
                reply: reply_tx,
            })
            .map_err(|_| "JS REPL worker is closed".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "JS REPL completion reply channel closed".to_string())?
    }
}

/// Static fallback autocomplete for offline unit tests and non-connected contexts.
pub fn complete_static_candidates(prefix: &str, snapshot_ids: &[String]) -> Vec<String> {
    if let Some(quote_pos) = prefix.rfind(['\'', '"', '`']) {
        let head = &prefix[..=quote_pos];
        let tail = &prefix[quote_pos + 1..];
        let needle = tail.trim_start_matches('#');
        return snapshot_ids
            .iter()
            .filter(|id| !id.is_empty() && id.starts_with(needle))
            .take(25)
            .map(|id| format!("{head}#{id}"))
            .collect();
    }

    let tok_start = prefix
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.')))
        .map_or(0, |idx| idx + 1);
    let before = &prefix[..tok_start];
    let token = &prefix[tok_start..];
    const BUILTINS: &[&str] = &[
        "$",
        "$$",
        "$0",
        "$1",
        "$2",
        "$3",
        "$4",
        "$_",
        "audit()",
        "clearStyle(",
        "cmd(",
        "commands()",
        "expect(",
        "focus()",
        "geometry(",
        "help()",
        "inspect(",
        "monitorEvents(",
        "page.",
        "page.audit()",
        "page.auditScope(",
        "page.clearStyle(",
        "page.command(",
        "page.commands()",
        "page.focus()",
        "page.geometry(",
        "page.highlight(",
        "page.highlightBoxModel(",
        "page.locator(",
        "page.renderTree()",
        "page.screenshot(",
        "page.setEventMonitor(",
        "page.setPaintFlashing(",
        "page.setStyle(",
        "page.snapshot()",
        "page.state(",
        "page.states()",
        "page.styles()",
        "page.tree()",
        "page.verifyNesting(",
        "paintFlashing(",
        "renderTree()",
        "setStyle(",
        "state(",
        "states()",
        "styles()",
        "tree()",
        "verifyNesting(",
    ];
    BUILTINS
        .iter()
        .filter(|cand| cand.starts_with(token))
        .map(|cand| format!("{before}{cand}"))
        .collect()
}

impl Drop for JsReplSession {
    fn drop(&mut self) {
        let _ = self.tx.send(ReplCmd::Shutdown);
        if let Ok(mut guard) = self.handle.lock()
            && let Some(h) = guard.take()
        {
            let _ = h.join();
        }
    }
}

fn create_repl_engine(
    session: &Arc<SandboxSession>,
    eval_logs: &Arc<Mutex<Vec<String>>>,
) -> Result<JsEngine, String> {
    let log_session = session.clone();
    let log_buf = eval_logs.clone();
    let console = ConsoleOutput::Callback(Rc::new(move |level, message| {
        let tag = match level {
            ConsoleLevel::Debug => "debug",
            ConsoleLevel::Info => "log",
            ConsoleLevel::Warn => "warn",
            ConsoleLevel::Error => "error",
        };
        for line in message.lines() {
            let formatted = format!("[js:{tag}] {line}");
            log_session.push_studio_log(formatted.clone());
            if let Ok(mut g) = log_buf.lock() {
                g.push(formatted);
            }
        }
    }));

    let engine = JsEngine::new(EngineOptions {
        extensions: vec![init_extension()],
        console,
        ..Default::default()
    })
    .map_err(|e| format!("Failed to initialize JS REPL isolate: {e}"))?;

    let trace = Arc::new(Mutex::new(RunTrace {
        script_name: "repl".to_string(),
        started_at_ms: 0,
        total_duration_ms: 0,
        passed: true,
        steps: Vec::new(),
    }));

    engine.op_state().borrow_mut().put(JsEngineState {
        session: session.clone(),
        default_step_timeout: Duration::from_secs(5),
        trace,
        on_progress: None,
    });

    Ok(engine)
}

/// Rewrites simple top-level `const x = expr` / `let x = expr` / `var x = expr`
/// into `globalThis.x = (expr)` so bindings persist across async REPL turns.
fn rewrite_persistent_binding(trimmed: &str) -> String {
    let no_semi = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    for kw in ["const ", "let ", "var "] {
        if let Some(rest) = no_semi.strip_prefix(kw)
            && !rest.contains(';')
            && !rest.contains('\n')
            && let Some((lhs, rhs)) = rest.split_once('=')
        {
            let ident = lhs.trim();
            if !ident.is_empty()
                && ident
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
                && !ident.chars().next().unwrap().is_ascii_digit()
                && !rhs.trim_start().starts_with('=')
            {
                return format!("(globalThis.{ident} = ({}))", rhs.trim());
            }
        }
    }
    no_semi.to_string()
}

fn is_syntax_error_message(msg: &str) -> bool {
    msg.contains("SyntaxError")
        || msg.contains("Unexpected token")
        || msg.contains("Unexpected end of input")
}

fn is_syntax_error(err: &DenoError) -> bool {
    is_syntax_error_message(&err.to_string())
}

fn split_trailing_expression(trimmed: &str) -> Option<(String, String)> {
    let body = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    let idx = body.rfind([';', '\n'])?;
    let prefix = body[..idx].trim();
    let tail = body[idx + 1..].trim();
    if prefix.is_empty() || tail.is_empty() {
        return None;
    }
    let tail_rewritten = rewrite_persistent_binding(tail);
    Some((prefix.to_string(), tail_rewritten))
}

fn repl_worker_loop(
    session: Arc<SandboxSession>,
    rx: Receiver<ReplCmd>,
    ready_tx: Sender<Result<(), String>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready_tx.send(Err(format!("Failed to build Tokio runtime: {e}")));
            return;
        }
    };

    let eval_logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut engine: Option<JsEngine> =
        match rt.block_on(async { create_repl_engine(&session, &eval_logs) }) {
            Ok(eng) => {
                let _ = ready_tx.send(Ok(()));
                Some(eng)
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

    while let Ok(cmd) = rx.recv() {
        match cmd {
            ReplCmd::Shutdown => break,
            ReplCmd::SetSelection { elements, reply } => {
                let res = match engine.as_mut() {
                    Some(eng) => {
                        let json = serde_json::to_string(&elements)
                            .unwrap_or_else(|_| "[]".to_string());
                        let stmt = format!("globalThis.__tul_set_selection({json}); null");
                        rt.block_on(async { eng.eval::<serde_json::Value>(stmt).await })
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    }
                    None => Err("JS engine not initialized".to_string()),
                };
                let _ = reply.send(res);
            }
            ReplCmd::Complete { prefix, reply } => {
                let ids: Vec<String> = session
                    .page()
                    .with_timeout(Duration::from_millis(600))
                    .snapshot()
                    .map(|snap| {
                        let mut uniq = Vec::new();
                        for el in snap.elements {
                            if el.visible && !el.id.is_empty() && !uniq.contains(&el.id) {
                                uniq.push(el.id);
                            }
                        }
                        uniq
                    })
                    .unwrap_or_default();
                let res = match engine.as_mut() {
                    Some(eng) => {
                        let p_json = serde_json::to_string(&prefix)
                            .unwrap_or_else(|_| "\"\"".to_string());
                        let ids_json = serde_json::to_string(&ids)
                            .unwrap_or_else(|_| "[]".to_string());
                        let expr = format!("globalThis.__tul_complete({p_json}, {ids_json})");
                        match rt.block_on(async { eng.eval::<Vec<String>>(expr).await }) {
                            Ok(cands) => Ok(cands),
                            Err(_) => Ok(complete_static_candidates(&prefix, &ids)),
                        }
                    }
                    None => Ok(complete_static_candidates(&prefix, &ids)),
                };
                let _ = reply.send(res);
            }
            ReplCmd::Reset { reply } => {
                drop(engine.take());
                let res = rt.block_on(async {
                    match create_repl_engine(&session, &eval_logs) {
                        Ok(next) => {
                            engine = Some(next);
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                });
                let _ = reply.send(res);
            }
            ReplCmd::Eval {
                code,
                timeout,
                reply,
            } => {
                let start = Instant::now();
                if let Ok(mut g) = eval_logs.lock() {
                    g.clear();
                }

                let trimmed = code.trim();
                if trimmed.is_empty() {
                    let _ = reply.send(ReplEvalResult {
                        ok: true,
                        value: None,
                        formatted: "undefined".to_string(),
                        logs: Vec::new(),
                        error: None,
                        duration_ms: 0,
                    });
                    continue;
                }

                if engine.is_none() {
                    match rt.block_on(async { create_repl_engine(&session, &eval_logs) }) {
                        Ok(next) => engine = Some(next),
                        Err(err) => {
                            let _ = reply.send(ReplEvalResult {
                                ok: false,
                                value: None,
                                formatted: String::new(),
                                logs: Vec::new(),
                                error: Some(err),
                                duration_ms: start.elapsed().as_millis() as u64,
                            });
                            continue;
                        }
                    }
                }

                let expr_candidate = rewrite_persistent_binding(trimmed);
                let expr_wrapped = format!(
                    "(async () => {{ const __r = (\n{expr_candidate}\n); globalThis.$_ = __r; return globalThis.__tul_serialize(__r); }})()"
                );
                let tail_wrapped = split_trailing_expression(trimmed).map(|(prefix, tail)| {
                    format!(
                        "(async () => {{\n{prefix};\nconst __r = (\n{tail}\n);\nglobalThis.$_ = __r;\nreturn globalThis.__tul_serialize(__r);\n}})()"
                    )
                });
                let stmt_wrapped = format!(
                    "(async () => {{\n{trimmed}\n; return globalThis.__tul_serialize(undefined); }})()"
                );

                let mut need_recreate = false;
                let eng = engine.as_mut().unwrap();
                let eval_res = rt.block_on(async {
                    let _deadline = eng.terminator().deadline(timeout);
                    match eng.eval::<SerializedJsValue>(expr_wrapped).await {
                        Ok(v) => Ok(v),
                        Err(ref err) if is_syntax_error(err) => {
                            if let Some(tw) = tail_wrapped {
                                let _deadline_tw = eng.terminator().deadline(timeout);
                                match eng.eval::<SerializedJsValue>(tw).await {
                                    Ok(v) => return Ok(v),
                                    Err(ref err2) if is_syntax_error(err2) => {}
                                    Err(err2) => return Err(err2),
                                }
                            }
                            let _deadline2 = eng.terminator().deadline(timeout);
                            eng.eval::<SerializedJsValue>(stmt_wrapped).await
                        }
                        Err(err) => Err(err),
                    }
                });

                let logs = eval_logs
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();

                let result = match eval_res {
                    Ok(serialized) => ReplEvalResult {
                        ok: true,
                        value: serialized.value,
                        formatted: serialized.formatted,
                        logs,
                        error: None,
                        duration_ms: start.elapsed().as_millis() as u64,
                    },
                    Err(err) => {
                        if matches!(err, DenoError::Terminated(_)) {
                            need_recreate = true;
                        }
                        ReplEvalResult {
                            ok: false,
                            value: None,
                            formatted: String::new(),
                            logs,
                            error: Some(err.to_string()),
                            duration_ms: start.elapsed().as_millis() as u64,
                        }
                    }
                };

                if need_recreate {
                    drop(engine.take());
                    if let Ok(next) = rt.block_on(async { create_repl_engine(&session, &eval_logs) })
                    {
                        engine = Some(next);
                    }
                }

                let _ = reply.send(result);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_persistent_binding_handles_const_let_var_and_expressions() {
        assert_eq!(
            rewrite_persistent_binding("const x = 40 + 2;"),
            "(globalThis.x = (40 + 2))"
        );
        assert_eq!(
            rewrite_persistent_binding("let btn = $('#id')"),
            "(globalThis.btn = ($('#id')))"
        );
        assert_eq!(rewrite_persistent_binding("x === 42"), "x === 42");
        assert_eq!(
            rewrite_persistent_binding("for (let i = 0; i < 2; i++) {}"),
            "for (let i = 0; i < 2; i++) {}"
        );
    }

    #[test]
    fn syntax_error_detection_matches_v8_messages() {
        assert!(is_syntax_error_message("SyntaxError: Unexpected token"));
        assert!(!is_syntax_error_message("ReferenceError: foo is not defined"));
        assert_eq!(
            split_trailing_expression("console.log('hi'); answer"),
            Some(("console.log('hi')".to_string(), "answer".to_string()))
        );
    }

    #[test]
    fn repl_history_navigation_preserves_draft_dedups_and_persists() {
        let tmp = std::env::temp_dir().join(format!(
            "libdevtuls_repl_hist_test_{}.txt",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);

        let mut h = ReplHistory::load_from_path(&tmp);
        assert_eq!(h.prev_entry("draft"), None);
        assert_eq!(h.next_entry(), None);

        h.push("const a = 1;");
        h.push("const a = 1;"); // consecutive duplicate ignored
        h.push("a + 2");
        assert_eq!(h.entries(), &["const a = 1;", "a + 2"]);

        // Up saves draft, walks newest -> oldest, clamps at oldest
        assert_eq!(h.prev_entry("in_progress"), Some("a + 2"));
        assert_eq!(h.prev_entry("a + 2"), Some("const a = 1;"));
        assert_eq!(h.prev_entry("const a = 1;"), Some("const a = 1;"));

        // Down walks forward and restores draft past newest
        assert_eq!(h.next_entry(), Some("a + 2"));
        assert_eq!(h.next_entry(), Some("in_progress"));
        assert_eq!(h.next_entry(), None);

        // Persisted to disk and reloads cleanly
        let reloaded = ReplHistory::load_from_path(&tmp);
        assert_eq!(reloaded.entries(), &["const a = 1;", "a + 2"]);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn static_autocomplete_matches_globals_page_methods_and_element_ids() {
        let ids = vec!["studio-btn-launch".to_string(), "studio-panel-preview".to_string()];
        let top = complete_static_candidates("fo", &ids);
        assert_eq!(top, vec!["focus()".to_string()]);

        let page_m = complete_static_candidates("page.st", &ids);
        assert!(page_m.contains(&"page.state(".to_string()));
        assert!(page_m.contains(&"page.states()".to_string()));

        let id_m = complete_static_candidates("$('#studio-btn", &ids);
        assert_eq!(id_m, vec!["$('#studio-btn-launch".to_string()]);
    }
}
