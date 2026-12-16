//! Persistent loopback session broker shared by `tul-ctl` and DevTools clients.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::protocol::{AgentRequest, AgentResponse, TargetDescriptor, UiSnapshot};
use crate::repl::{JsReplSession, ReplEvalResult};
use crate::runner::{LaunchConfig, SandboxSession};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionDescriptor {
    pub name: String,
    pub broker_addr: String,
    pub token: String,
    pub broker_pid: u32,
    pub app_pid: u32,
    pub app_name: String,
    pub program: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrokerRequest {
    pub token: String,
    pub cmd: BrokerCmd,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BrokerCmd {
    Status,
    Rpc {
        request: AgentRequest,
    },
    Eval {
        code: String,
        #[serde(default)]
        timeout_ms: Option<u64>,
    },
    Complete {
        prefix: String,
    },
    ReplReset,
    Stop,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrokerResponse {
    pub ok: bool,
    #[serde(default)]
    pub data: serde_json::Value,
    #[serde(default)]
    pub error: Option<String>,
}

fn cache_root_dir() -> PathBuf {
    if let Ok(custom) = env::var("TUL_CACHE_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home).join(".cache/tul-studio");
    }
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("tul-studio");
    }
    env::temp_dir().join("tul-studio")
}

pub fn sessions_dir() -> PathBuf {
    cache_root_dir().join("sessions")
}

pub fn session_file_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid session name {name:?}: use [a-zA-Z0-9_-]+"
        ));
    }
    Ok(sessions_dir().join(format!("{name}.json")))
}

pub fn write_session_file(desc: &SessionDescriptor) -> Result<PathBuf, String> {
    let dir = sessions_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create sessions dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    let path = session_file_path(&desc.name)?;
    let bytes = serde_json::to_vec_pretty(desc)
        .map_err(|e| format!("Failed to serialize session: {e}"))?;
    let tmp_path = dir.join(format!(".{}.tmp.{}", desc.name, std::process::id()));
    let _ = fs::remove_file(&tmp_path);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    {
        let mut f = opts
            .open(&tmp_path)
            .map_err(|e| format!("Failed to create {}: {e}", tmp_path.display()))?;
        f.write_all(&bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("Failed to write {}: {e}", tmp_path.display()))?;
    }
    fs::rename(&tmp_path, &path)
        .map_err(|e| format!("Failed to rename {} to {}: {e}", tmp_path.display(), path.display()))?;
    Ok(path)
}

pub fn read_session_file(name: &str) -> Result<SessionDescriptor, String> {
    let path = session_file_path(name)?;
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Session {name:?} not found ({}): {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("Corrupt session file {}: {e}", path.display()))
}

pub fn send_broker(desc: &SessionDescriptor, cmd: BrokerCmd) -> Result<BrokerResponse, String> {
    let mut stream = TcpStream::connect(&desc.broker_addr)
        .map_err(|e| format!("Failed to connect to broker {}: {e}", desc.broker_addr))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(35)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = BrokerRequest {
        token: desc.token.clone(),
        cmd,
    };
    let mut line = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .and_then(|_| stream.flush())
        .map_err(|e| format!("Broker write error: {e}"))?;

    let mut reader = BufReader::new(&stream);
    let mut resp_line = String::new();
    reader
        .read_line(&mut resp_line)
        .map_err(|e| format!("Broker read error: {e}"))?;
    serde_json::from_str(resp_line.trim())
        .map_err(|e| format!("Invalid broker response: {e}"))
}

pub fn broker_rpc(name: &str, request: AgentRequest) -> Result<AgentResponse, String> {
    let desc = read_session_file(name)?;
    let resp = send_broker(&desc, BrokerCmd::Rpc { request })?;
    if !resp.ok {
        return Err(resp
            .error
            .unwrap_or_else(|| "Unknown broker RPC error".to_string()));
    }
    serde_json::from_value(resp.data).map_err(|e| format!("Invalid AgentResponse JSON: {e}"))
}

pub fn broker_eval(
    name: &str,
    code: &str,
    timeout_ms: Option<u64>,
) -> Result<ReplEvalResult, String> {
    let desc = read_session_file(name)?;
    let resp = send_broker(
        &desc,
        BrokerCmd::Eval {
            code: code.to_string(),
            timeout_ms,
        },
    )?;
    if !resp.ok {
        return Err(resp
            .error
            .unwrap_or_else(|| "Unknown broker eval error".to_string()));
    }
    serde_json::from_value(resp.data).map_err(|e| format!("Invalid ReplEvalResult JSON: {e}"))
}

pub fn broker_repl_reset(name: &str) -> Result<(), String> {
    let desc = read_session_file(name)?;
    let resp = send_broker(&desc, BrokerCmd::ReplReset)?;
    if !resp.ok {
        return Err(resp
            .error
            .unwrap_or_else(|| "Failed to reset REPL".to_string()));
    }
    Ok(())
}

pub fn broker_complete(name: &str, prefix: &str) -> Result<Vec<String>, String> {
    let desc = read_session_file(name)?;
    let resp = send_broker(
        &desc,
        BrokerCmd::Complete {
            prefix: prefix.to_string(),
        },
    )?;
    if !resp.ok {
        return Err(resp
            .error
            .unwrap_or_else(|| "Autocomplete failed".to_string()));
    }
    serde_json::from_value(resp.data).map_err(|e| format!("Invalid completion JSON: {e}"))
}

pub fn fetch_snapshot(name: &str, window_index: usize) -> Result<UiSnapshot, String> {
    match broker_rpc(
        name,
        AgentRequest::Snapshot {
            window_index: Some(window_index),
        },
    )? {
        AgentResponse::Snapshot(snap) => Ok(snap),
        other => Err(format!("Unexpected snapshot response: {other:?}")),
    }
}

pub fn list_active_sessions() -> Vec<SessionDescriptor> {
    let dir = sessions_dir();
    let mut active = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p)
                && let Ok(desc) = serde_json::from_str::<SessionDescriptor>(&raw)
            {
                if send_broker(&desc, BrokerCmd::Status).is_ok() {
                    active.push(desc);
                } else {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
    active
}

pub fn stop_session(name: &str) -> Result<serde_json::Value, String> {
    let path = session_file_path(name)?;
    let desc = read_session_file(name)?;
    let res = send_broker(&desc, BrokerCmd::Stop);
    let _ = fs::remove_file(path);
    res.map(|r| r.data)
}

fn ensure_repl<'a>(
    repl: &'a mut Option<JsReplSession>,
    session: &Arc<SandboxSession>,
) -> Result<&'a JsReplSession, String> {
    if repl.is_none() {
        *repl = Some(JsReplSession::new(session.clone())?);
    }
    Ok(repl.as_ref().expect("just initialized"))
}

/// Hosts a newly launched [`SandboxSession`] + persistent [`JsReplSession`].
pub fn run_broker_daemon(
    name: String,
    program: String,
    app_args: Vec<String>,
    viewport: Option<(f32, f32)>,
    cwd: Option<PathBuf>,
) -> Result<(), String> {
    let mut cfg = LaunchConfig::command(&program, app_args)
        .with_startup_timeout(Duration::from_secs(20))
        .with_default_timeout(Duration::from_secs(6));
    if let Some((w, h)) = viewport {
        cfg = cfg.with_viewport(w, h);
    }
    if let Some(dir) = cwd {
        cfg = cfg.with_working_dir(dir);
    }

    let session = Arc::new(SandboxSession::launch(cfg)?);
    serve_broker_session(name, program, session)
}

/// Hosts a persistent DevTools broker attached to an already-running `TUL_DEVTOOLS=1` target.
pub fn run_attach_broker_daemon(name: String, target: TargetDescriptor) -> Result<(), String> {
    let label = format!("attach:{}", target.listen_addr);
    let session = Arc::new(SandboxSession::attach_target(&target, Duration::from_secs(6))?);
    serve_broker_session(name, label, session)
}

fn serve_broker_session(
    name: String,
    program: String,
    session: Arc<SandboxSession>,
) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind broker socket: {e}"))?;
    let _ = listener.set_nonblocking(true);
    let broker_addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect broker addr: {e}"))?
        .to_string();
    let token = Uuid::new_v4().to_string();

    let desc = SessionDescriptor {
        name,
        broker_addr,
        token: token.clone(),
        broker_pid: std::process::id(),
        app_pid: session.app_pid(),
        app_name: session.app_name().to_string(),
        program,
    };
    let session_path = write_session_file(&desc)?;
    let mut repl: Option<JsReplSession> = None;

    loop {
        if !session.is_connected() {
            break;
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let parsed: Result<BrokerRequest, _> = serde_json::from_str(line.trim());
                let (resp, should_stop) = match parsed {
                    Ok(req) if req.token != token => (
                        BrokerResponse {
                            ok: false,
                            data: serde_json::Value::Null,
                            error: Some("Unauthorized broker token".to_string()),
                        },
                        false,
                    ),
                    Ok(req) => match req.cmd {
                        BrokerCmd::Status => (
                            BrokerResponse {
                                ok: true,
                                data: serde_json::to_value(&desc).unwrap_or_default(),
                                error: None,
                            },
                            false,
                        ),
                        BrokerCmd::Stop => (
                            BrokerResponse {
                                ok: true,
                                data: serde_json::json!({ "stopped": true }),
                                error: None,
                            },
                            true,
                        ),
                        BrokerCmd::Rpc { request } => {
                            match session.send_request(request, Duration::from_secs(10)) {
                                Ok(agent_resp) => (
                                    BrokerResponse {
                                        ok: true,
                                        data: serde_json::to_value(&agent_resp)
                                            .unwrap_or_default(),
                                        error: None,
                                    },
                                    false,
                                ),
                                Err(err) => (
                                    BrokerResponse {
                                        ok: false,
                                        data: serde_json::Value::Null,
                                        error: Some(err),
                                    },
                                    false,
                                ),
                            }
                        }
                        BrokerCmd::Eval { code, timeout_ms } => {
                            let timeout = Duration::from_millis(timeout_ms.unwrap_or(15_000));
                            match ensure_repl(&mut repl, &session) {
                                Ok(r) => {
                                    let eval_out = r.eval(&code, timeout);
                                    (
                                        BrokerResponse {
                                            ok: true,
                                            data: serde_json::to_value(&eval_out).unwrap_or_default(),
                                            error: None,
                                        },
                                        false,
                                    )
                                }
                                Err(e) => (
                                    BrokerResponse {
                                        ok: false,
                                        data: serde_json::Value::Null,
                                        error: Some(e),
                                    },
                                    false,
                                ),
                            }
                        }
                        BrokerCmd::Complete { prefix } => match ensure_repl(&mut repl, &session) {
                            Ok(r) => match r.complete(&prefix) {
                                Ok(items) => (
                                    BrokerResponse {
                                        ok: true,
                                        data: serde_json::to_value(&items).unwrap_or_default(),
                                        error: None,
                                    },
                                    false,
                                ),
                                Err(e) => (
                                    BrokerResponse {
                                        ok: false,
                                        data: serde_json::Value::Null,
                                        error: Some(e),
                                    },
                                    false,
                                ),
                            },
                            Err(e) => (
                                BrokerResponse {
                                    ok: false,
                                    data: serde_json::Value::Null,
                                    error: Some(e),
                                },
                                false,
                            ),
                        },
                        BrokerCmd::ReplReset => {
                            let res = if let Some(ref r) = repl {
                                r.reset()
                            } else {
                                Ok(())
                            };
                            match res {
                                Ok(()) => (
                                    BrokerResponse {
                                        ok: true,
                                        data: serde_json::json!({ "reset": true }),
                                        error: None,
                                    },
                                    false,
                                ),
                                Err(e) => (
                                    BrokerResponse {
                                        ok: false,
                                        data: serde_json::Value::Null,
                                        error: Some(e),
                                    },
                                    false,
                                ),
                            }
                        }
                    },
                    Err(e) => (
                        BrokerResponse {
                            ok: false,
                            data: serde_json::Value::Null,
                            error: Some(format!("Invalid request JSON: {e}")),
                        },
                        false,
                    ),
                };

                if let Ok(mut bytes) = serde_json::to_vec(&resp) {
                    bytes.push(b'\n');
                    let _ = stream.write_all(&bytes);
                    let _ = stream.flush();
                }

                if should_stop {
                    break;
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }

    drop(repl);
    session.shutdown();
    let _ = fs::remove_file(session_path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_session_file_respects_tul_cache_dir_and_0600_mode() {
        let tmp = env::temp_dir().join(format!("tul-broker-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        unsafe {
            env::set_var("TUL_CACHE_DIR", &tmp);
        }
        let desc = SessionDescriptor {
            name: "unit-sec".into(),
            broker_addr: "127.0.0.1:1".into(),
            token: "tok".into(),
            broker_pid: 1,
            app_pid: 2,
            app_name: "app".into(),
            program: "app".into(),
        };
        let path = write_session_file(&desc).unwrap();
        assert!(path.starts_with(&tmp));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = read_session_file("unit-sec").unwrap();
        assert_eq!(loaded.name, "unit-sec");
        unsafe {
            env::remove_var("TUL_CACHE_DIR");
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}

