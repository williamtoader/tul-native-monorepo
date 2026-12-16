use std::io::{BufReader, Cursor};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tul_studio::protocol::{
    write_ndjson, WireMessage, ENV_STUDIO_ADDR, ENV_STUDIO_SESSION, ENV_STUDIO_VIEWPORT,
    PROTOCOL_VERSION,
};
use tul_studio::studio::debugger::cargo_targets::{
    discover_cargo_targets, parse_cargo_artifact_executable,
};
use tul_studio::studio::debugger::dap::{discover_lldb_dap, read_dap_message, write_dap_message};
use tul_studio::studio::lsp::client::{read_lsp_message, write_lsp_message};
use tul_studio::studio::lsp::manager::{discover_rust_analyzer, LspManager};
use tul_studio::studio::lsp::{
    language_for_path, lsp_language_id, path_to_uri, uri_to_path, LspKind, LspServerStatus,
};
use tul_studio::SandboxListener;

#[test]
fn lsp_framing_round_trip() {
    let mut buf = Vec::new();
    let msg = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "textDocument/hover",
        "params": { "line": 3, "character": 7 }
    });
    write_lsp_message(&mut buf, &msg).expect("write lsp message");

    let mut reader = BufReader::new(Cursor::new(buf));
    let decoded = read_lsp_message(&mut reader)
        .expect("read lsp message")
        .expect("non-eof message");
    assert_eq!(decoded, msg);
    assert!(read_lsp_message(&mut reader).expect("eof").is_none());
}

#[test]
fn dap_framing_round_trip() {
    let mut buf = Vec::new();
    let msg = json!({
        "seq": 42,
        "type": "request",
        "command": "stackTrace",
        "arguments": { "threadId": 1 }
    });
    write_dap_message(&mut buf, &msg).expect("write dap message");

    let mut reader = BufReader::new(Cursor::new(buf));
    let decoded = read_dap_message(&mut reader)
        .expect("read dap message")
        .expect("non-eof message");
    assert_eq!(decoded, msg);
    assert!(read_dap_message(&mut reader).expect("eof").is_none());
}

#[test]
fn language_and_uri_mapping() {
    assert_eq!(language_for_path(Path::new("main.rs")), "rust");
    assert_eq!(language_for_path(Path::new("app.ts")), "typescript");
    assert_eq!(language_for_path(Path::new("view.tsx")), "tsx");
    assert_eq!(language_for_path(Path::new("index.mjs")), "javascript");
    assert_eq!(language_for_path(Path::new("Cargo.toml")), "toml");
    assert_eq!(language_for_path(Path::new("README.md")), "markdown");

    assert_eq!(
        lsp_language_id(Path::new("lib.rs")),
        Some(("rust", LspKind::Rust))
    );
    assert_eq!(
        lsp_language_id(Path::new("spec.ts")),
        Some(("typescript", LspKind::TypeScript))
    );
    assert_eq!(
        lsp_language_id(Path::new("app.js")),
        Some(("javascript", LspKind::TypeScript))
    );
    assert_eq!(lsp_language_id(Path::new("Cargo.toml")), None);

    let p = PathBuf::from("/tmp/tul_studio_test.rs");
    let uri = path_to_uri(&p).expect("uri");
    assert_eq!(uri_to_path(&uri), Some(p));
}

#[test]
fn parse_cargo_artifact_executable_finds_matching_binary() {
    let sample = r#"
{"reason":"compiler-artifact","target":{"name":"tul-core","kind":["lib"]},"executable":null}
{"reason":"compiler-artifact","target":{"name":"tul-studio","kind":["bin"]},"executable":"/tmp/target/debug/tul-studio"}
{"reason":"build-finished","success":true}
"#;
    let exe = parse_cargo_artifact_executable(sample, "tul-studio");
    assert_eq!(exe, Some(PathBuf::from("/tmp/target/debug/tul-studio")));
}

#[test]
fn discovers_workspace_cargo_targets_and_tools() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let targets = discover_cargo_targets(workspace_root).expect("discover cargo targets");
    assert!(
        targets.iter().any(|t| t.name == "tul-studio"),
        "expected tul-studio binary target in {:?}",
        targets
    );

    // Non-failing discovery checks for locally installed tools.
    let _ra = discover_rust_analyzer();
    let _dap = discover_lldb_dap();
}

#[test]
fn sandbox_listener_accepts_hello_handshake_and_respects_cancel() {
    let listener = SandboxListener::bind(Duration::from_secs(2)).expect("bind listener");
    let env = listener.env_vars(Some((1024.0, 768.0)));
    assert!(env
        .iter()
        .any(|(k, v)| k == ENV_STUDIO_ADDR && v == listener.listen_addr()));
    assert!(env
        .iter()
        .any(|(k, v)| k == ENV_STUDIO_SESSION && v == listener.session_token()));
    assert!(env
        .iter()
        .any(|(k, v)| k == ENV_STUDIO_VIEWPORT && v == "1024x768"));

    let addr = listener.listen_addr().to_string();
    let token = listener.session_token().to_string();
    let client_thread = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(&addr).expect("connect mock target");
        write_ndjson(
            &mut stream,
            &WireMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                session_token: token,
                app_name: "mock-debugged-app".to_string(),
                pid: 4242,
            },
        )
        .expect("send hello");
        stream
    });

    let cancel = Arc::new(AtomicBool::new(false));
    let session = listener
        .accept(Duration::from_secs(5), cancel)
        .expect("accept mock hello");
    assert_eq!(session.app_name(), "mock-debugged-app");
    assert_eq!(session.app_pid(), 4242);
    assert!(session.is_connected());
    drop(client_thread.join());

    let cancel_listener = SandboxListener::bind(Duration::from_secs(1)).expect("bind second");
    let cancel_now = Arc::new(AtomicBool::new(true));
    let err = cancel_listener
        .accept(Duration::from_secs(5), cancel_now)
        .err()
        .expect("cancelled accept must error");
    assert!(err.contains("Cancelled"));
}

#[test]
fn lsp_manager_does_not_retry_loop_on_unavailable_or_error() {
    if let Some((bin, _, _)) = discover_rust_analyzer() {
        let ok = std::process::Command::new(&bin)
            .arg("--version")
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "discovered rust-analyzer {} must actually run", bin.display());
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();

    let mgr = LspManager::new(workspace_root);
    mgr.ensure_started(LspKind::Rust);

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let st = mgr.status(LspKind::Rust);
        if !matches!(st, LspServerStatus::Stopped | LspServerStatus::Starting) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for LspManager status to settle"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let settled = mgr.status(LspKind::Rust);
    mgr.ensure_started(LspKind::Rust);
    assert_eq!(
        mgr.status(LspKind::Rust),
        settled,
        "subsequent ensure_started calls must not re-enter Starting loop"
    );
    mgr.shutdown_all();
}
