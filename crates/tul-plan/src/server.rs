use crate::store::{NotebookStore, resolve_git_short_head};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

const INDEX_HTML: &str = include_str!("web/index.html");
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status_code: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl HttpResponse {
    fn ok_html(body: &str) -> Self {
        Self {
            status_code: 200,
            reason: "OK",
            content_type: "text/html; charset=utf-8",
            body: body.as_bytes().to_vec(),
        }
    }

    fn ok_markdown(body: String) -> Self {
        Self {
            status_code: 200,
            reason: "OK",
            content_type: "text/markdown; charset=utf-8",
            body: body.into_bytes(),
        }
    }

    fn ok_json<T: serde::Serialize>(val: &T) -> Self {
        match serde_json::to_vec_pretty(val) {
            Ok(body) => Self {
                status_code: 200,
                reason: "OK",
                content_type: "application/json; charset=utf-8",
                body,
            },
            Err(e) => Self::error(500, "Internal Server Error", &e.to_string()),
        }
    }

    fn error(status_code: u16, reason: &'static str, msg: &str) -> Self {
        let body = serde_json::json!({ "error": msg }).to_string().into_bytes();
        Self {
            status_code,
            reason,
            content_type: "application/json; charset=utf-8",
            body,
        }
    }

    pub fn write_to(&self, stream: &mut TcpStream) -> std::io::Result<()> {
        let header = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            self.status_code,
            self.reason,
            self.content_type,
            self.body.len()
        );
        stream.write_all(header.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

enum ApiErr {
    Client(u16, &'static str, String),
    Storage(String),
}

impl From<String> for ApiErr {
    fn from(msg: String) -> Self {
        Self::Storage(msg)
    }
}

impl ApiErr {
    fn into_response(self) -> HttpResponse {
        match self {
            Self::Client(code, reason, msg) => HttpResponse::error(code, reason, &msg),
            Self::Storage(msg) => HttpResponse::error(500, "Internal Server Error", &msg),
        }
    }
}

#[derive(Deserialize)]
struct CreatePlanReq {
    title: String,
    #[serde(default)]
    goal: String,
    #[serde(default = "default_active")]
    status: String,
    #[serde(default)]
    crate_scope: String,
    #[serde(default)]
    spec_path: Option<String>,
}

#[derive(Deserialize)]
struct UpdatePlanReq {
    title: Option<String>,
    goal: Option<String>,
    status: Option<String>,
    crate_scope: Option<String>,
    #[serde(default)]
    spec_path: Option<String>,
}

#[derive(Deserialize)]
struct CreateTaskReq {
    plan_id: Option<String>,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_todo")]
    status: String,
    #[serde(default = "default_p2")]
    priority: String,
    #[serde(default = "default_both")]
    owner: String,
    #[serde(default)]
    crate_scope: String,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    depends_on: Vec<String>,
    #[serde(default)]
    commit: String,
    #[serde(default)]
    verification: String,
}

#[derive(Deserialize)]
struct UpdateTaskReq {
    plan_id: Option<Option<String>>,
    title: Option<String>,
    description: Option<String>,
    status: Option<String>,
    priority: Option<String>,
    owner: Option<String>,
    crate_scope: Option<String>,
    files: Option<Vec<String>>,
    #[serde(default)]
    depends_on: Option<Vec<String>>,
    #[serde(default)]
    commit: Option<String>,
    verification: Option<String>,
}

#[derive(Deserialize)]
struct BatchDoneReq {
    ids: Vec<String>,
    #[serde(default)]
    verification: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    files: Option<Vec<String>>,
    #[serde(default)]
    commit: Option<String>,
    #[serde(default)]
    complete_plan: bool,
    #[serde(default)]
    start_next: bool,
}

#[derive(Deserialize)]
struct CreateProblemReq {
    plan_id: Option<String>,
    task_id: Option<String>,
    title: String,
    #[serde(default)]
    symptom: String,
    #[serde(default)]
    root_cause: String,
    #[serde(default)]
    workaround: String,
    #[serde(default = "default_medium")]
    severity: String,
    #[serde(default = "default_open")]
    status: String,
}

#[derive(Deserialize)]
struct UpdateProblemReq {
    title: Option<String>,
    symptom: Option<String>,
    root_cause: Option<String>,
    workaround: Option<String>,
    resolution: Option<String>,
    severity: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
struct CreateNoteReq {
    plan_id: Option<String>,
    task_id: Option<String>,
    #[serde(default = "default_human")]
    author: String,
    #[serde(default = "default_decision")]
    kind: String,
    body: String,
}

fn default_active() -> String { "active".into() }
fn default_todo() -> String { "todo".into() }
fn default_p2() -> String { "p2".into() }
fn default_both() -> String { "both".into() }
fn default_medium() -> String { "medium".into() }
fn default_open() -> String { "open".into() }
fn default_human() -> String { "human".into() }
fn default_decision() -> String { "decision".into() }

pub fn parse_http_request<R: Read>(reader: R) -> Result<(String, String, Vec<u8>), HttpResponse> {
    let mut br = BufReader::new(reader);
    let mut request_line = String::new();
    let mut total_header_bytes = 0usize;

    let n = br
        .read_line(&mut request_line)
        .map_err(|e| HttpResponse::error(400, "Bad Request", &format!("Read error: {e}")))?;
    if n == 0 {
        return Err(HttpResponse::error(400, "Bad Request", "Empty request"));
    }
    total_header_bytes += n;
    if total_header_bytes > MAX_HEADER_BYTES {
        return Err(HttpResponse::error(431, "Request Header Fields Too Large", "Header too large"));
    }

    let mut parts = request_line.trim_end_matches(['\r', '\n']).split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "Bad Request", "Missing HTTP method"))?
        .to_uppercase();
    let raw_target = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "Bad Request", "Missing request target"))?;
    let path = raw_target.split('?').next().unwrap_or(raw_target).to_string();

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = br
            .read_line(&mut line)
            .map_err(|e| HttpResponse::error(400, "Bad Request", &format!("Header read error: {e}")))?;
        total_header_bytes += n;
        if total_header_bytes > MAX_HEADER_BYTES {
            return Err(HttpResponse::error(431, "Request Header Fields Too Large", "Headers exceed 16 KiB"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| HttpResponse::error(400, "Bad Request", "Invalid Content-Length"))?;
                if content_length > MAX_BODY_BYTES {
                    return Err(HttpResponse::error(
                        413,
                        "Payload Too Large",
                        "Body exceeds 1 MiB limit",
                    ));
                }
            }
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        br.read_exact(&mut body)
            .map_err(|e| HttpResponse::error(400, "Bad Request", &format!("Body read error: {e}")))?;
    }

    Ok((method, path, body))
}

fn resolve_req_commit(commit: Option<String>) -> Option<String> {
    commit.map(|raw| {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") {
            resolve_git_short_head(None).unwrap_or_default()
        } else {
            trimmed.to_string()
        }
    })
}

pub fn handle_request(
    method: &str,
    path: &str,
    body: &[u8],
    notebook_path: &Path,
    lock: &Mutex<()>,
) -> HttpResponse {
    if method == "GET" && (path == "/" || path == "/index.html") {
        return HttpResponse::ok_html(INDEX_HTML);
    }

    if method == "GET" && path == "/api/notebook" {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        return match NotebookStore::load_or_default(notebook_path) {
            Ok(nb) => HttpResponse::ok_json(&nb),
            Err(e) => HttpResponse::error(500, "Internal Server Error", &e),
        };
    }

    if method == "GET" && path == "/api/export.md" {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        return match NotebookStore::load_or_default(notebook_path) {
            Ok(nb) => HttpResponse::ok_markdown(nb.render_markdown()),
            Err(e) => HttpResponse::error(500, "Internal Server Error", &e),
        };
    }

    if method == "POST" && path == "/api/plans" {
        let req: CreatePlanReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.add_plan(
                req.title,
                req.goal,
                req.status,
                req.crate_scope,
                req.spec_path,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(plan) => HttpResponse::ok_json(&plan),
            Err(err) => err.into_response(),
        };
    }

    if method == "PATCH" && path.starts_with("/api/plans/") {
        let id = &path["/api/plans/".len()..];
        let req: UpdatePlanReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.update_plan(
                id,
                req.title,
                req.goal,
                req.status,
                req.crate_scope,
                req.spec_path.map(Some),
            )
            .map_err(|e| ApiErr::Client(404, "Not Found", e))
        });
        return match res {
            Ok(plan) => HttpResponse::ok_json(&plan),
            Err(err) => err.into_response(),
        };
    }

    if method == "POST" && path == "/api/tasks/batch-done" {
        let req: BatchDoneReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        // Resolve git commit BEFORE acquiring the notebook lock.
        let commit = resolve_req_commit(req.commit);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.complete_tasks_batch(
                &req.ids,
                req.verification,
                req.note,
                req.files,
                commit,
                req.complete_plan,
                req.start_next,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(result) => HttpResponse::ok_json(&result),
            Err(err) => err.into_response(),
        };
    }

    if method == "POST" && path == "/api/tasks" {
        let req: CreateTaskReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let commit = resolve_req_commit(Some(req.commit)).unwrap_or_default();
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.add_task(
                req.plan_id,
                req.title,
                req.description,
                req.status,
                req.priority,
                req.owner,
                req.crate_scope,
                req.files,
                req.depends_on,
                commit,
                req.verification,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(task) => HttpResponse::ok_json(&task),
            Err(err) => err.into_response(),
        };
    }

    if method == "PATCH" && path.starts_with("/api/tasks/") {
        let id = &path["/api/tasks/".len()..];
        let req: UpdateTaskReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let commit = resolve_req_commit(req.commit);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.update_task(
                id,
                req.plan_id,
                req.title,
                req.description,
                req.status,
                req.priority,
                req.owner,
                req.crate_scope,
                req.files,
                req.depends_on,
                commit,
                req.verification,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(task) => HttpResponse::ok_json(&task),
            Err(err) => err.into_response(),
        };
    }

    if method == "DELETE" && path.starts_with("/api/tasks/") {
        let id = &path["/api/tasks/".len()..];
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.delete_task(id)
                .map_err(|e| ApiErr::Client(404, "Not Found", e))
        });
        return match res {
            Ok(cleaned_deps) => {
                HttpResponse::ok_json(&serde_json::json!({ "deleted": id, "cleaned_deps": cleaned_deps }))
            }
            Err(err) => err.into_response(),
        };
    }

    if method == "POST" && path == "/api/problems" {
        let req: CreateProblemReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.add_problem(
                req.plan_id,
                req.task_id,
                req.title,
                req.symptom,
                req.root_cause,
                req.workaround,
                req.severity,
                req.status,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(prob) => HttpResponse::ok_json(&prob),
            Err(err) => err.into_response(),
        };
    }

    if method == "PATCH" && path.starts_with("/api/problems/") {
        let id = &path["/api/problems/".len()..];
        let req: UpdateProblemReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.update_problem(
                id,
                req.title,
                req.symptom,
                req.root_cause,
                req.workaround,
                req.resolution,
                req.severity,
                req.status,
            )
            .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(prob) => HttpResponse::ok_json(&prob),
            Err(err) => err.into_response(),
        };
    }

    if method == "POST" && path == "/api/notes" {
        let req: CreateNoteReq = match serde_json::from_slice(body) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, "Bad Request", &format!("Invalid JSON: {e}")),
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.add_note(req.plan_id, req.task_id, req.author, req.kind, req.body)
                .map_err(|e| ApiErr::Client(400, "Bad Request", e))
        });
        return match res {
            Ok(note) => HttpResponse::ok_json(&note),
            Err(err) => err.into_response(),
        };
    }

    if method == "POST" && path.starts_with("/api/notes/") && path.ends_with("/ack") {
        let inner = &path["/api/notes/".len()..path.len() - "/ack".len()];
        if inner.is_empty() || inner.contains('/') {
            return HttpResponse::error(400, "Bad Request", "Invalid note ID");
        }
        let id = inner.to_string();
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = NotebookStore::update_locked_with(notebook_path, |nb| {
            nb.ack_notes(&[id])
                .map_err(|e| ApiErr::Client(404, "Not Found", e))
        });
        return match res {
            Ok(mut updated) => match updated.pop() {
                Some(note) => HttpResponse::ok_json(&note),
                None => HttpResponse::error(404, "Not Found", "Note not found"),
            },
            Err(err) => err.into_response(),
        };
    }

    HttpResponse::error(404, "Not Found", &format!("No route for {method} {path}"))
}

pub fn serve(host: &str, port: u16, notebook_path: &Path) -> Result<(), String> {
    let addr = format!("{host}:{port}");
    let listener =
        TcpListener::bind(&addr).map_err(|e| format!("Failed to bind {addr}: {e}"))?;
    println!(
        "tul-plan web UI listening at http://{addr} (notebook: {})",
        notebook_path.display()
    );
    println!("Press Ctrl+C to stop.");

    let lock = Arc::new(Mutex::new(()));
    let nb_path = Arc::new(notebook_path.to_path_buf());

    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Accept error: {e}");
                continue;
            }
        };
        let lock = Arc::clone(&lock);
        let nb_path = Arc::clone(&nb_path);
        thread::spawn(move || {
            let resp = match parse_http_request(&stream) {
                Ok((method, path, body)) => handle_request(&method, &path, &body, &nb_path, &lock),
                Err(err_resp) => err_resp,
            };
            let _ = resp.write_to(&mut stream);
        });
    }

    Ok(())
}
