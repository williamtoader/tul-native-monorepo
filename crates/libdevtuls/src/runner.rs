use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Read};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;

use crate::client::{expect, Page};
use crate::locator::evaluate_query;
use crate::protocol::{
    read_ndjson, write_ndjson, AgentEvent, AgentRequest, AgentResponse, ElementInfo, RpcError,
    TargetDescriptor, WireMessage, ENV_STUDIO_ADDR, ENV_STUDIO_SESSION, ENV_STUDIO_VIEWPORT,
    PROTOCOL_VERSION,
};
use crate::script::{AssertionKind, TestScript, TestStep};
use crate::trace::{RunTrace, StepStatus, StepTrace};

const MAX_LOG_ENTRIES: usize = 1000;

type PendingMap = Arc<Mutex<HashMap<u64, Sender<Result<AgentResponse, RpcError>>>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSource {
    Stdout,
    Stderr,
    Studio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub source: LogSource,
    pub text: String,
    pub timestamp_ms: u64,
}

#[derive(Clone, Debug)]
pub struct LaunchConfig {
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub viewport: Option<(f32, f32)>,
    pub startup_timeout: Duration,
    pub default_timeout: Duration,
}

impl LaunchConfig {
    pub fn binary(path: impl Into<PathBuf>) -> Self {
        let p = path.into();
        Self {
            program: p.to_string_lossy().into_owned(),
            args: Vec::new(),
            working_dir: None,
            env: Vec::new(),
            viewport: None,
            startup_timeout: Duration::from_secs(20),
            default_timeout: Duration::from_secs(5),
        }
    }

    pub fn cargo_bin(package: impl Into<String>, bin: impl Into<String>) -> Self {
        Self {
            program: "cargo".to_string(),
            args: vec![
                "run".to_string(),
                "-p".to_string(),
                package.into(),
                "--bin".to_string(),
                bin.into(),
            ],
            working_dir: None,
            env: Vec::new(),
            viewport: None,
            startup_timeout: Duration::from_secs(60),
            default_timeout: Duration::from_secs(5),
        }
    }

    pub fn command(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            working_dir: None,
            env: Vec::new(),
            viewport: None,
            startup_timeout: Duration::from_secs(20),
            default_timeout: Duration::from_secs(5),
        }
    }

    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    pub fn with_working_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.working_dir = Some(dir.into());
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.env.push((key.into(), val.into()));
        self
    }

    pub fn with_viewport(mut self, width: f32, height: f32) -> Self {
        self.viewport = Some((width, height));
        self
    }

    pub fn with_startup_timeout(mut self, timeout: Duration) -> Self {
        self.startup_timeout = timeout;
        self
    }

    pub fn with_default_timeout(mut self, timeout: Duration) -> Self {
        self.default_timeout = timeout;
        self
    }
}

pub fn resolve_workspace_binary(package: &str, bin_name: &str) -> LaunchConfig {
    let file_name = if cfg!(windows) {
        format!("{bin_name}.exe")
    } else {
        bin_name.to_string()
    };

    if let Ok(exe) = std::env::current_exe() {
        let candidates = [
            exe.parent().map(|d| d.join(&file_name)),
            exe.parent().and_then(|d| d.parent()).map(|d| d.join(&file_name)),
        ];
        for cand in candidates.into_iter().flatten() {
            if cand.is_file() {
                return LaunchConfig::binary(cand);
            }
        }
    }
    LaunchConfig::cargo_bin(package, bin_name)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn push_log(logs: &Arc<Mutex<Vec<LogEntry>>>, source: LogSource, text: String) {
    if let Ok(mut guard) = logs.lock() {
        guard.push(LogEntry {
            source,
            text,
            timestamp_ms: now_ms(),
        });
        if guard.len() > MAX_LOG_ENTRIES {
            let excess = guard.len() - MAX_LOG_ENTRIES;
            guard.drain(..excess);
        }
    }
}

fn spawn_pipe_reader(pipe: impl Read + Send + 'static, source: LogSource, logs: Arc<Mutex<Vec<LogEntry>>>) {
    std::thread::Builder::new()
        .name("tul-studio-pipe-reader".to_string())
        .spawn(move || {
            let reader = BufReader::new(pipe);
            for line in reader.lines() {
                match line {
                    Ok(l) => push_log(&logs, source, l),
                    Err(_) => break,
                }
            }
        })
        .ok();
}

/// Pre-bound DevTools IPC listener for out-of-process targets launched externally
/// (for example under a debugger like `lldb-dap`).
pub struct SandboxListener {
    listener: TcpListener,
    listen_addr: String,
    session_token: String,
    default_timeout: Duration,
}

impl SandboxListener {
    pub fn bind(default_timeout: Duration) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind IPC listener: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("Failed to read IPC address: {e}"))?;
        let listen_addr = local_addr.to_string();
        let session_token = uuid::Uuid::new_v4().to_string();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set non-blocking IPC listener: {e}"))?;
        Ok(Self {
            listener,
            listen_addr,
            session_token,
            default_timeout,
        })
    }

    pub fn listen_addr(&self) -> &str {
        &self.listen_addr
    }

    pub fn session_token(&self) -> &str {
        &self.session_token
    }

    pub fn env_vars(&self, viewport: Option<(f32, f32)>) -> Vec<(String, String)> {
        let mut vars = vec![
            (ENV_STUDIO_ADDR.to_string(), self.listen_addr.clone()),
            (ENV_STUDIO_SESSION.to_string(), self.session_token.clone()),
        ];
        if let Some((w, h)) = viewport {
            vars.push((ENV_STUDIO_VIEWPORT.to_string(), format!("{w:.0}x{h:.0}")));
        }
        vars
    }

    pub fn accept(self, timeout: Duration, cancel: Arc<AtomicBool>) -> Result<SandboxSession, String> {
        let logs = Arc::new(Mutex::new(Vec::new()));
        let deadline = Instant::now() + timeout;
        let (stream, app_name, app_pid) = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled waiting for sandbox IPC connection".to_string());
            }
            match self.listener.accept() {
                Ok((stream, _peer)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(&stream);
                    match read_ndjson(&mut reader) {
                        Ok(Some(WireMessage::Hello {
                            protocol_version,
                            session_token: got_token,
                            app_name,
                            pid,
                        })) if protocol_version == PROTOCOL_VERSION
                            && got_token == self.session_token =>
                        {
                            let _ = stream.set_read_timeout(None);
                            break (stream, app_name, pid);
                        }
                        Ok(Some(other)) => {
                            push_log(
                                &logs,
                                LogSource::Studio,
                                format!("Rejected unexpected/invalid handshake: {other:?}"),
                            );
                        }
                        Ok(None) | Err(_) => {
                            push_log(
                                &logs,
                                LogSource::Studio,
                                "Rejected connection without valid Hello handshake".to_string(),
                            );
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "Timed out after {:?} waiting for sandbox app to connect on {}",
                            timeout, self.listen_addr
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    return Err(format!("IPC accept error: {e}"));
                }
            }
        };

        push_log(
            &logs,
            LogSource::Studio,
            format!("Connected to {app_name} (pid={app_pid}) on {}", self.listen_addr),
        );

        SandboxSession::from_connected_stream_inner(
            stream,
            None,
            true,
            self.session_token,
            self.listen_addr,
            app_name,
            app_pid,
            logs,
            self.default_timeout,
        )
    }
}

pub struct SandboxSession {
    session_token: String,
    listen_addr: String,
    app_name: String,
    app_pid: u32,
    child: Mutex<Option<Child>>,
    quit_on_shutdown: bool,
    stream_shutdown: Option<TcpStream>,
    out_tx: Sender<WireMessage>,
    pending: PendingMap,
    next_id: AtomicU64,
    events_rx: Mutex<Receiver<AgentEvent>>,
    logs: Arc<Mutex<Vec<LogEntry>>>,
    default_timeout: Duration,
    connected: Arc<AtomicBool>,
}

impl SandboxSession {
    pub fn launch(config: LaunchConfig) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind IPC listener: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("Failed to read IPC address: {e}"))?;
        let listen_addr = local_addr.to_string();
        let session_token = uuid::Uuid::new_v4().to_string();

        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set non-blocking IPC listener: {e}"))?;

        let mut cmd = Command::new(&config.program);
        cmd.args(&config.args)
            .env(ENV_STUDIO_ADDR, &listen_addr)
            .env(ENV_STUDIO_SESSION, &session_token)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(ref dir) = config.working_dir {
            cmd.current_dir(dir);
        }
        if let Some((w, h)) = config.viewport {
            cmd.env(ENV_STUDIO_VIEWPORT, format!("{w:.0}x{h:.0}"));
        }
        for (k, v) in &config.env {
            cmd.env(k, v);
        }

        let mut child = cmd.spawn().map_err(|e| {
            format!(
                "Failed to spawn sandbox process {:?} ({:?}): {e}",
                config.program, config.args
            )
        })?;

        let logs = Arc::new(Mutex::new(Vec::new()));
        if let Some(stdout) = child.stdout.take() {
            spawn_pipe_reader(stdout, LogSource::Stdout, logs.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_pipe_reader(stderr, LogSource::Stderr, logs.clone());
        }

        push_log(
            &logs,
            LogSource::Studio,
            format!(
                "Spawned pid={} listening on {} (token={}...)",
                child.id(),
                listen_addr,
                &session_token[..8.min(session_token.len())]
            ),
        );

        let deadline = Instant::now() + config.startup_timeout;
        let (stream, app_name, app_pid) = loop {
            match listener.accept() {
                Ok((stream, _peer)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(&stream);
                    match read_ndjson(&mut reader) {
                        Ok(Some(WireMessage::Hello {
                            protocol_version,
                            session_token: got_token,
                            app_name,
                            pid,
                        })) if protocol_version == PROTOCOL_VERSION
                            && got_token == session_token =>
                        {
                            let _ = stream.set_read_timeout(None);
                            break (stream, app_name, pid);
                        }
                        Ok(Some(other)) => {
                            push_log(
                                &logs,
                                LogSource::Studio,
                                format!("Rejected unexpected/invalid handshake: {other:?}"),
                            );
                        }
                        Ok(None) | Err(_) => {
                            push_log(
                                &logs,
                                LogSource::Studio,
                                "Rejected connection without valid Hello handshake".to_string(),
                            );
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if let Ok(Some(status)) = child.try_wait() {
                        std::thread::sleep(Duration::from_millis(40));
                        let stderr_tail = Self::format_log_tail(&logs, 12);
                        return Err(format!(
                            "Sandbox process exited early with {status} before connecting.\n{stderr_tail}"
                        ));
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let stderr_tail = Self::format_log_tail(&logs, 12);
                        return Err(format!(
                            "Timed out after {:?} waiting for sandbox app to connect on {listen_addr}.\n{stderr_tail}",
                            config.startup_timeout
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("IPC accept error: {e}"));
                }
            }
        };

        push_log(
            &logs,
            LogSource::Studio,
            format!("Connected to {app_name} (pid={app_pid}) on {listen_addr}"),
        );

        Self::from_connected_stream_inner(
            stream,
            Some(child),
            true,
            session_token,
            listen_addr,
            app_name,
            app_pid,
            logs,
            config.default_timeout,
        )
    }

    pub fn attach_target(desc: &TargetDescriptor, default_timeout: Duration) -> Result<Self, String> {
        let sock_addr: std::net::SocketAddr = desc
            .listen_addr
            .parse()
            .map_err(|e| format!("Invalid target address {:?}: {e}", desc.listen_addr))?;
        let stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(3))
            .map_err(|e| format!("Failed to connect to {} ({}): {e}", desc.app_name, desc.listen_addr))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut reader = BufReader::new(
            stream
                .try_clone()
                .map_err(|e| format!("Failed to clone IPC stream: {e}"))?,
        );
        let hello = read_ndjson(&mut reader)
            .map_err(|e| format!("Failed to read target handshake: {e}"))?;
        let (app_name, app_pid) = match hello {
            Some(WireMessage::Hello {
                protocol_version,
                session_token,
                app_name,
                pid,
            }) => {
                if protocol_version != PROTOCOL_VERSION {
                    return Err(format!(
                        "Protocol mismatch: expected {PROTOCOL_VERSION}, got {protocol_version}"
                    ));
                }
                if session_token != desc.token {
                    return Err("Target rejected session token mismatch".to_string());
                }
                (app_name, pid)
            }
            other => {
                return Err(format!("Unexpected handshake message from target: {other:?}"));
            }
        };
        drop(reader);

        let logs = Arc::new(Mutex::new(vec![LogEntry {
            source: LogSource::Studio,
            text: format!(
                "Attached to {app_name} (pid={app_pid}) on {}",
                desc.listen_addr
            ),
            timestamp_ms: now_ms(),
        }]));
        Self::from_connected_stream_inner(
            stream,
            None,
            false,
            desc.token.clone(),
            desc.listen_addr.clone(),
            app_name,
            app_pid,
            logs,
            default_timeout,
        )
    }

    pub fn from_connected_stream(
        stream: TcpStream,
        session_token: String,
        app_name: String,
        pid: u32,
        default_timeout: Duration,
    ) -> Result<Self, String> {
        let listen_addr = stream
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| "127.0.0.1:0".to_string());
        Self::from_connected_stream_inner(
            stream,
            None,
            true,
            session_token,
            listen_addr,
            app_name,
            pid,
            Arc::new(Mutex::new(Vec::new())),
            default_timeout,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_connected_stream_inner(
        stream: TcpStream,
        child: Option<Child>,
        quit_on_shutdown: bool,
        session_token: String,
        listen_addr: String,
        app_name: String,
        app_pid: u32,
        logs: Arc<Mutex<Vec<LogEntry>>>,
        default_timeout: Duration,
    ) -> Result<Self, String> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(None);
        let stream_shutdown = stream.try_clone().ok();
        let write_stream = stream
            .try_clone()
            .map_err(|e| format!("Failed to clone IPC stream: {e}"))?;

        let (out_tx, out_rx) = mpsc::channel::<WireMessage>();
        let (events_tx, events_rx) = mpsc::channel::<AgentEvent>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(true));

        let connected_writer = connected.clone();
        std::thread::Builder::new()
            .name("tul-studio-host-writer".to_string())
            .spawn(move || {
                let mut writer = BufWriter::new(write_stream);
                while let Ok(msg) = out_rx.recv() {
                    if write_ndjson(&mut writer, &msg).is_err() {
                        break;
                    }
                }
                connected_writer.store(false, Ordering::SeqCst);
            })
            .map_err(|e| format!("Failed to spawn IPC writer thread: {e}"))?;

        let pending_reader = pending.clone();
        let connected_reader = connected.clone();
        let logs_reader = logs.clone();
        std::thread::Builder::new()
            .name("tul-studio-host-reader".to_string())
            .spawn(move || {
                let mut reader = BufReader::new(stream);
                loop {
                    match read_ndjson(&mut reader) {
                        Ok(Some(WireMessage::Response { id, result })) => {
                            if let Ok(mut map) = pending_reader.lock()
                                && let Some(tx) = map.remove(&id)
                            {
                                let _ = tx.send(result);
                            }
                        }
                        Ok(Some(WireMessage::Event { event })) => {
                            let _ = events_tx.send(event);
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(e) => {
                            push_log(
                                &logs_reader,
                                LogSource::Studio,
                                format!("IPC read error: {e}"),
                            );
                            break;
                        }
                    }
                }
                connected_reader.store(false, Ordering::SeqCst);
                if let Ok(mut map) = pending_reader.lock() {
                    for (_, tx) in map.drain() {
                        let _ = tx.send(Err(RpcError::new(
                            "disconnected",
                            "Target app disconnected",
                        )));
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn IPC reader thread: {e}"))?;

        Ok(Self {
            session_token,
            listen_addr,
            app_name,
            app_pid,
            child: Mutex::new(child),
            quit_on_shutdown,
            stream_shutdown,
            out_tx,
            pending,
            next_id: AtomicU64::new(1),
            events_rx: Mutex::new(events_rx),
            logs,
            default_timeout,
            connected,
        })
    }

    fn format_log_tail(logs: &Arc<Mutex<Vec<LogEntry>>>, count: usize) -> String {
        let Ok(guard) = logs.lock() else {
            return String::new();
        };
        let start = guard.len().saturating_sub(count);
        guard[start..]
            .iter()
            .map(|e| format!("[{:?}] {}", e.source, e.text))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn session_token(&self) -> &str {
        &self.session_token
    }

    pub fn listen_addr(&self) -> &str {
        &self.listen_addr
    }

    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    pub fn app_pid(&self) -> u32 {
        self.app_pid
    }

    pub fn default_timeout(&self) -> Duration {
        self.default_timeout
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    pub fn is_child_alive(&self) -> bool {
        if let Ok(mut guard) = self.child.lock()
            && let Some(ref mut child) = *guard
        {
            return matches!(child.try_wait(), Ok(None));
        }
        false
    }

    pub fn push_studio_log(&self, text: impl Into<String>) {
        push_log(&self.logs, LogSource::Studio, text.into());
    }

    pub fn logs(&self) -> Vec<LogEntry> {
        self.logs
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear_logs(&self) {
        if let Ok(mut g) = self.logs.lock() {
            g.clear();
        }
    }

    pub fn drain_events(&self) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        if let Ok(rx) = self.events_rx.lock() {
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
        }
        out
    }

    pub fn send_request(
        &self,
        request: AgentRequest,
        timeout: Duration,
    ) -> Result<AgentResponse, String> {
        if !self.is_connected() {
            return Err("Sandbox session is disconnected".to_string());
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut map = self
                .pending
                .lock()
                .map_err(|_| "IPC pending lock poisoned".to_string())?;
            map.insert(id, tx);
        }

        if self
            .out_tx
            .send(WireMessage::Request { id, request })
            .is_err()
        {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err("Failed to write request to sandbox IPC channel".to_string());
        }

        match rx.recv_timeout(timeout) {
            Ok(Ok(resp)) => Ok(resp),
            Ok(Err(rpc_err)) => Err(rpc_err.to_string()),
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err(format!("RPC request #{id} timed out after {timeout:?}"))
            }
        }
    }

    pub fn page(&self) -> Page<'_> {
        Page::new(self, 0, self.default_timeout)
    }

    pub fn page_at(&self, window_index: usize) -> Page<'_> {
        Page::new(self, window_index, self.default_timeout)
    }

    pub fn shutdown(&self) {
        if self.quit_on_shutdown && self.is_connected() {
            let _ = self.send_request(AgentRequest::Shutdown, Duration::from_millis(250));
        }
        self.connected.store(false, Ordering::SeqCst);
        if let Some(ref s) = self.stream_shutdown {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let wait_deadline = Instant::now() + Duration::from_millis(250);
            while Instant::now() < wait_deadline {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn run_script(
        &self,
        script: &TestScript,
        on_progress: Option<&dyn Fn(&RunTrace)>,
    ) -> RunTrace {
        let started_at_ms = now_ms();
        let run_start = Instant::now();
        let mut trace = RunTrace {
            script_name: script.name.clone(),
            started_at_ms,
            total_duration_ms: 0,
            passed: true,
            steps: script
                .steps
                .iter()
                .enumerate()
                .map(|(index, step)| StepTrace {
                    index,
                    summary: step.summary(),
                    step: step.clone(),
                    status: StepStatus::Pending,
                    duration_ms: 0,
                    error: None,
                    matched_element: None,
                    screenshot_png_base64: None,
                })
                .collect(),
        };

        if let Some(cb) = on_progress {
            cb(&trace);
        }

        let page = self.page();
        if let Some((w, h)) = script.viewport {
            let _ = page.resize(w, h);
        }

        for idx in 0..script.steps.len() {
            trace.steps[idx].status = StepStatus::Running;
            if let Some(cb) = on_progress {
                cb(&trace);
            }

            let step_start = Instant::now();
            let step = script.steps[idx].clone();
            let outcome = self.execute_script_step(&page, &step);
            let elapsed_ms = step_start.elapsed().as_millis() as u64;
            trace.steps[idx].duration_ms = elapsed_ms;

            match outcome {
                Ok((matched, shot)) => {
                    trace.steps[idx].status = StepStatus::Passed;
                    trace.steps[idx].matched_element = matched;
                    trace.steps[idx].screenshot_png_base64 = shot;
                }
                Err(err) => {
                    trace.steps[idx].status = StepStatus::Failed;
                    trace.steps[idx].error = Some(err);
                    if let Ok((_, _, b64)) = page.screenshot_base64() {
                        trace.steps[idx].screenshot_png_base64 = Some(b64);
                    }
                    trace.passed = false;
                    trace.total_duration_ms = run_start.elapsed().as_millis() as u64;
                    if let Some(cb) = on_progress {
                        cb(&trace);
                    }
                    return trace;
                }
            }

            if let Some(cb) = on_progress {
                cb(&trace);
            }
        }

        trace.total_duration_ms = run_start.elapsed().as_millis() as u64;
        if let Some(cb) = on_progress {
            cb(&trace);
        }
        trace
    }

    pub(crate) fn execute_script_step(
        &self,
        page: &Page<'_>,
        step: &TestStep,
    ) -> Result<(Option<ElementInfo>, Option<String>), String> {
        match step {
            TestStep::Resize { width, height } => {
                page.resize(*width, *height)?;
                Ok((None, None))
            }
            TestStep::Click { locator } => {
                self.highlight_query(page, locator, "click");
                let ack = page.locator(locator.clone()).click()?;
                Ok((ack.target, None))
            }
            TestStep::DoubleClick { locator } => {
                self.highlight_query(page, locator, "double_click");
                let ack = page.locator(locator.clone()).double_click()?;
                Ok((ack.target, None))
            }
            TestStep::RightClick { locator } => {
                self.highlight_query(page, locator, "right_click");
                let ack = page.locator(locator.clone()).right_click()?;
                Ok((ack.target, None))
            }
            TestStep::Hover { locator } => {
                self.highlight_query(page, locator, "hover");
                let ack = page.locator(locator.clone()).hover()?;
                Ok((ack.target, None))
            }
            TestStep::Fill { locator, value } => {
                self.highlight_query(page, locator, "fill");
                let ack = page.locator(locator.clone()).fill(value)?;
                Ok((ack.target, None))
            }
            TestStep::TypeText { locator, text } => match locator {
                Some(loc) => {
                    self.highlight_query(page, loc, "type");
                    let ack = page.locator(loc.clone()).type_text(text)?;
                    Ok((ack.target, None))
                }
                None => {
                    let ack = page.type_text(text)?;
                    Ok((ack.target, None))
                }
            },
            TestStep::Press { key } => {
                let ack = page.press(key)?;
                Ok((ack.target, None))
            }
            TestStep::DragTo { from, to } => {
                self.highlight_query(page, from, "drag");
                let target_loc = page.locator(to.clone());
                let ack = page.locator(from.clone()).drag_to(&target_loc)?;
                Ok((ack.target, None))
            }
            TestStep::Scroll {
                locator,
                delta_x,
                delta_y,
            } => {
                self.highlight_query(page, locator, "scroll");
                let ack = page.locator(locator.clone()).scroll(*delta_x, *delta_y)?;
                Ok((ack.target, None))
            }
            TestStep::WaitMs { ms } => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok((None, None))
            }
            TestStep::Screenshot { .. } => {
                let (_, _, b64) = page.screenshot_base64()?;
                Ok((None, Some(b64)))
            }
            TestStep::Assert { locator, assertion } => {
                self.highlight_query(page, locator, "expect");
                let loc = page.locator(locator.clone());
                let matched = match assertion {
                    AssertionKind::ToBeVisible => Some(expect(loc).to_be_visible()?),
                    AssertionKind::ToBeHidden => {
                        expect(loc).to_be_hidden()?;
                        None
                    }
                    AssertionKind::ToExist => Some(expect(loc).to_exist()?),
                    AssertionKind::ToHaveCount { count } => {
                        expect(loc).to_have_count(*count)?;
                        None
                    }
                    AssertionKind::ToHaveText { text, exact: true } => {
                        Some(expect(loc).to_have_text(text)?)
                    }
                    AssertionKind::ToHaveText { text, exact: false } => {
                        Some(expect(loc).to_contain_text(text)?)
                    }
                    AssertionKind::ToHaveValue { value } => Some(expect(loc).to_have_value(value)?),
                    AssertionKind::ToBeChecked { expected: true } => {
                        Some(expect(loc).to_be_checked()?)
                    }
                    AssertionKind::ToBeChecked { expected: false } => {
                        Some(expect(loc).to_be_unchecked()?)
                    }
                    AssertionKind::ToBeDisabled { expected: true } => {
                        Some(expect(loc).to_be_disabled()?)
                    }
                    AssertionKind::ToBeDisabled { expected: false } => {
                        Some(expect(loc).to_be_enabled()?)
                    }
                    AssertionKind::ToBeFocused => Some(expect(loc).to_be_focused()?),
                    AssertionKind::ToHaveBoundsMin {
                        min_width,
                        min_height,
                    } => Some(expect(loc).to_have_bounds_min(*min_width, *min_height)?),
                };
                Ok((matched, None))
            }
        }
    }

    fn highlight_query(&self, page: &Page<'_>, query: &crate::locator::LocatorQuery, label: &str) {
        if let Ok(snap) = page.snapshot()
            && let Some(first) = evaluate_query(&snap, query).into_iter().next()
        {
            let _ = page.highlight(Some(first.bounds), Some(label), 350);
        }
    }
}

impl Drop for SandboxSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn decode_png_base64(b64: &str) -> Result<Vec<u8>, String> {
    BASE64.decode(b64).map_err(|e| format!("Invalid PNG base64: {e}"))
}

pub fn exists_on_disk(path: &str) -> bool {
    Path::new(path).exists()
}

pub fn targets_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("TUL_CACHE_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("targets");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".cache/tul-studio/targets");
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("tul-studio/targets");
    }
    std::env::temp_dir().join("tul-studio/targets")
}

pub fn target_file_path(pid: u32) -> PathBuf {
    targets_dir().join(format!("{pid}.json"))
}

pub fn write_target_file(desc: &TargetDescriptor) -> Result<PathBuf, String> {
    use std::io::Write as _;
    let dir = targets_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create targets dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = target_file_path(desc.pid);
    let bytes = serde_json::to_vec_pretty(desc)
        .map_err(|e| format!("Failed to serialize target descriptor: {e}"))?;
    let tmp_path = dir.join(format!(".{}.tmp.{}", desc.pid, std::process::id()));
    let _ = std::fs::remove_file(&tmp_path);
    let mut opts = std::fs::OpenOptions::new();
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
    std::fs::rename(&tmp_path, &path)
        .map_err(|e| format!("Failed to rename {} to {}: {e}", tmp_path.display(), path.display()))?;
    Ok(path)
}

pub fn remove_target_file(pid: u32) {
    let _ = std::fs::remove_file(target_file_path(pid));
}

pub fn list_discoverable_targets() -> Vec<TargetDescriptor> {
    let dir = targets_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(desc) = serde_json::from_str::<TargetDescriptor>(&raw) else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        if !is_target_pid_alive(desc.pid) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        out.push(desc);
    }
    out.sort_by_key(|t| t.pid);
    out
}

fn is_target_pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}
