use std::io::{BufReader, BufWriter};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tul_studio::js_engine::{
    demo_form_ts, demo_tasks_and_resize_ts, generate_ts_test, load_suite_folder, run_js_test,
    run_suite_script, JsRunOptions, SuiteScriptKind,
};
use tul_studio::protocol::{read_ndjson, write_ndjson};
use tul_studio::{
    demo_form_script, ActionAck, AgentRequest, AgentResponse, ElementInfo, LaunchConfig, RectDto,
    RpcError, SandboxSession, StepStatus, UiSnapshot, WindowInfo, WireMessage, PROTOCOL_VERSION,
};

const TINY_PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

fn make_snapshot(status_text: &str, click_count: usize) -> UiSnapshot {
    UiSnapshot {
        window: WindowInfo {
            window_id: 1,
            index: 0,
            width: 800.0,
            height: 600.0,
            origin_x: 0.0,
            origin_y: 0.0,
            is_active: true,
        },
        elements: vec![
            ElementInfo {
                path: vec!["root".into(), "status".into()],
                id: "status".into(),
                role: Some("Text".into()),
                label: None,
                description: None,
                placeholder: None,
                value: None,
                text: Some(format!("{status_text} ({click_count})")),
                bounds: RectDto::new(10.0, 10.0, 200.0, 30.0),
                visible: true,
                focused: None,
                disabled: Some(false),
                checked: None,
                indeterminate: None,
                selected: None,
                expanded: None,
            },
            ElementInfo {
                path: vec!["root".into(), "submit-btn".into()],
                id: "submit-btn".into(),
                role: Some("Button".into()),
                label: Some("Save".into()),
                description: None,
                placeholder: None,
                value: None,
                text: Some("Save".into()),
                bounds: RectDto::new(10.0, 60.0, 100.0, 32.0),
                visible: true,
                focused: None,
                disabled: Some(false),
                checked: None,
                indeterminate: None,
                selected: None,
                expanded: None,
            },
        ],
        texts: Vec::new(),
        timestamp_ms: 1,
    }
}

fn spawn_mock_session<F>(
    token: &str,
    handler: F,
) -> (Arc<SandboxSession>, std::thread::JoinHandle<()>)
where
    F: Fn(AgentRequest) -> Result<AgentResponse, RpcError> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock listener");
    let addr = listener.local_addr().unwrap();
    let tok = token.to_string();

    let handle = std::thread::spawn(move || {
        let stream = TcpStream::connect(addr).expect("mock agent connect");
        let write_clone = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut writer = BufWriter::new(write_clone);

        write_ndjson(
            &mut writer,
            &WireMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                session_token: tok,
                app_name: "mock-gpui-app".into(),
                pid: 4242,
            },
        )
        .unwrap();

        while let Ok(Some(msg)) = read_ndjson(&mut reader) {
            if let WireMessage::Request { id, request } = msg {
                if matches!(request, AgentRequest::Shutdown) {
                    let _ = write_ndjson(
                        &mut writer,
                        &WireMessage::Response {
                            id,
                            result: Ok(AgentResponse::Ok),
                        },
                    );
                    break;
                }
                let result = handler(request);
                if write_ndjson(&mut writer, &WireMessage::Response { id, result }).is_err() {
                    break;
                }
            }
        }
    });

    let (accepted, _) = listener.accept().expect("accept mock connection");
    let mut hello_reader = BufReader::new(&accepted);
    match read_ndjson(&mut hello_reader).unwrap() {
        Some(WireMessage::Hello {
            protocol_version,
            session_token,
            app_name,
            pid,
        }) => {
            assert_eq!(protocol_version, PROTOCOL_VERSION);
            assert_eq!(session_token, token);
            let session = SandboxSession::from_connected_stream(
                accepted,
                session_token,
                app_name,
                pid,
                Duration::from_millis(600),
            )
            .expect("create session");
            (Arc::new(session), handle)
        }
        other => panic!("Unexpected hello: {other:?}"),
    }
}

#[test]
fn ts_script_with_types_loops_console_and_expect() {
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_srv = clicks.clone();
    let (session, handle) = spawn_mock_session("tok-ts-pass", move |req| match req {
        AgentRequest::Snapshot { .. } => {
            Ok(AgentResponse::Snapshot(make_snapshot("Ready", clicks_srv.load(Ordering::SeqCst))))
        }
        AgentRequest::Click { .. } => {
            clicks_srv.fetch_add(1, Ordering::SeqCst);
            Ok(AgentResponse::Action(ActionAck {
                target: None,
                point: (50.0, 75.0),
            }))
        }
        AgentRequest::Highlight { .. } => Ok(AgentResponse::Ok),
        AgentRequest::Screenshot { .. } => Ok(AgentResponse::Screenshot {
            width: 1,
            height: 1,
            png_base64: TINY_PNG_BASE64.to_string(),
        }),
        other => Err(RpcError {
            code: "unsupported".into(),
            message: format!("unexpected request: {other:?}"),
        }),
    });

    let ts = r#"
interface Config {
  clicks: number;
  label: string;
}

const cfg: Config = { clicks: 3, label: "Save" };

await test("typed loop + console + expect", async () => {
  console.log("starting loop for", cfg.label);
  for (let i: number = 0; i < cfg.clicks; i++) {
    await page.getByTestId("submit-btn").click();
  }
  await expect(page.getById("submit-btn")).toBeVisible();
  await expect(page.getById("status")).toContainText("Ready (3)");
});
"#;

    let trace = run_js_test(
        &session,
        ts,
        JsRunOptions {
            script_name: "typed-loop".into(),
            timeout: Duration::from_secs(10),
            default_step_timeout: Duration::from_secs(2),
            is_typescript: true,
        },
        None,
    );

    assert!(trace.passed, "expected trace to pass: {trace:?}");
    assert_eq!(clicks.load(Ordering::SeqCst), 3);
    assert_eq!(trace.steps.len(), 5);
    assert!(trace.steps.iter().all(|s| s.status == StepStatus::Passed));

    let logs = session.logs();
    assert!(
        logs.iter()
            .any(|l| l.text.contains("[js:log]") && l.text.contains("starting loop for Save")),
        "expected console.log output in studio logs: {logs:?}"
    );

    session.shutdown();
    let _ = handle.join();
}

#[test]
fn ts_assertion_failure_captures_screenshot() {
    let (session, handle) = spawn_mock_session("tok-ts-fail", |req| match req {
        AgentRequest::Snapshot { .. } => Ok(AgentResponse::Snapshot(make_snapshot("Actual", 0))),
        AgentRequest::Highlight { .. } => Ok(AgentResponse::Ok),
        AgentRequest::Screenshot { .. } => Ok(AgentResponse::Screenshot {
            width: 1,
            height: 1,
            png_base64: TINY_PNG_BASE64.to_string(),
        }),
        other => Err(RpcError {
            code: "unsupported".into(),
            message: format!("unexpected request: {other:?}"),
        }),
    });

    let ts = r#"
await expect(page.getById("status")).toHaveText("Wrong Text");
"#;

    let trace = run_js_test(
        &session,
        ts,
        JsRunOptions {
            script_name: "assert-fail".into(),
            timeout: Duration::from_secs(5),
            default_step_timeout: Duration::from_millis(200),
            is_typescript: true,
        },
        None,
    );

    assert!(!trace.passed);
    assert_eq!(trace.steps.len(), 1);
    assert_eq!(trace.steps[0].status, StepStatus::Failed);
    assert!(trace.steps[0].error.is_some());
    assert!(trace.steps[0].screenshot_png_base64.is_some());

    session.shutdown();
    let _ = handle.join();
}

#[test]
fn ts_syntax_and_runtime_errors_recorded() {
    let (session, handle) = spawn_mock_session("tok-ts-err", |req| match req {
        AgentRequest::Screenshot { .. } => Ok(AgentResponse::Screenshot {
            width: 1,
            height: 1,
            png_base64: TINY_PNG_BASE64.to_string(),
        }),
        _ => Ok(AgentResponse::Ok),
    });

    let syntax_trace = run_js_test(
        &session,
        "const x: = 123;",
        JsRunOptions {
            script_name: "syntax-err".into(),
            timeout: Duration::from_secs(5),
            default_step_timeout: Duration::from_millis(200),
            is_typescript: true,
        },
        None,
    );
    assert!(!syntax_trace.passed);
    assert!(!syntax_trace.steps.is_empty());
    assert_eq!(syntax_trace.steps[0].status, StepStatus::Failed);
    assert!(syntax_trace.steps[0].error.is_some());

    let throw_trace = run_js_test(
        &session,
        "throw new Error('custom boom');",
        JsRunOptions {
            script_name: "runtime-err".into(),
            timeout: Duration::from_secs(5),
            default_step_timeout: Duration::from_millis(200),
            is_typescript: true,
        },
        None,
    );
    assert!(!throw_trace.passed);
    assert!(!throw_trace.steps.is_empty());
    let err = throw_trace.steps[0].error.as_deref().unwrap_or("");
    assert!(err.contains("custom boom"), "unexpected error: {err}");

    session.shutdown();
    let _ = handle.join();
}

#[test]
fn ts_infinite_loop_enforces_timeout() {
    let (session, handle) = spawn_mock_session("tok-ts-timeout", |req| match req {
        AgentRequest::Screenshot { .. } => Ok(AgentResponse::Screenshot {
            width: 1,
            height: 1,
            png_base64: TINY_PNG_BASE64.to_string(),
        }),
        _ => Ok(AgentResponse::Ok),
    });

    let started = Instant::now();
    let trace = run_js_test(
        &session,
        "while (true) {}",
        JsRunOptions {
            script_name: "infinite-loop".into(),
            timeout: Duration::from_millis(300),
            default_step_timeout: Duration::from_millis(200),
            is_typescript: true,
        },
        None,
    );
    let elapsed = started.elapsed();

    assert!(!trace.passed);
    assert!(
        elapsed < Duration::from_secs(3),
        "expected infinite loop to terminate quickly, took {elapsed:?}"
    );
    assert!(!trace.steps.is_empty());
    assert_eq!(trace.steps[0].status, StepStatus::Failed);
    let err = trace.steps[0].error.as_deref().unwrap_or("");
    assert!(
        err.contains("terminated") || err.contains("deadline") || err.contains("Timed Out"),
        "expected termination error, got: {err}"
    );

    session.shutdown();
    let _ = handle.join();
}

#[test]
fn generate_ts_test_produces_valid_typescript() {
    let ts = generate_ts_test(&demo_form_script());
    assert!(ts.contains("await test(\"Demo App — Profile Form Flow\""));
    assert!(ts.contains("page.getById(\"name-input\").fill(\"Ada Lovelace\")"));
    assert!(ts.contains("await expect(page.getById(\"submit-btn\")).toBeDisabled();"));
    assert!(ts.contains("await page.screenshot(\"profile-submitted\");"));
}

#[test]
fn e2e_demo_app_typescript_presets() {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = Arc::new(
        SandboxSession::launch(
            LaunchConfig::binary(bin)
                .with_viewport(1100.0, 760.0)
                .with_startup_timeout(Duration::from_secs(20))
                .with_default_timeout(Duration::from_secs(5)),
        )
        .expect("launch demo app"),
    );

    let form_trace = run_js_test(
        &session,
        &demo_form_ts(),
        JsRunOptions {
            script_name: "demo_form_ts".into(),
            ..Default::default()
        },
        None,
    );
    assert!(
        form_trace.passed,
        "demo_form_ts failed: {:?}",
        form_trace.steps
    );

    let tasks_trace = run_js_test(
        &session,
        &demo_tasks_and_resize_ts(),
        JsRunOptions {
            script_name: "demo_tasks_and_resize_ts".into(),
            ..Default::default()
        },
        None,
    );
    assert!(
        tasks_trace.passed,
        "demo_tasks_and_resize_ts failed: {:?}",
        tasks_trace.steps
    );

    session.shutdown();
}

#[test]
fn load_suite_folder_discovers_and_sorts_scripts() {
    let demo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("e2e/demo-app");
    let scripts = load_suite_folder(&demo_dir).expect("load demo-app suite folder");
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0].relative_path, "01_profile_form.ts");
    assert_eq!(scripts[0].kind, SuiteScriptKind::TypeScript);
    assert_eq!(scripts[1].relative_path, "02_tasks_and_resize.ts");
    assert_eq!(scripts[1].kind, SuiteScriptKind::TypeScript);

    let missing = load_suite_folder(&demo_dir.join("does-not-exist"));
    assert!(missing.is_err());
}

#[test]
fn e2e_demo_app_ts_folder_suite() {
    let suite_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("e2e/demo-app");
    let scripts = load_suite_folder(&suite_dir).expect("load demo-app e2e folder");
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");

    let session = Arc::new(
        SandboxSession::launch(
            LaunchConfig::binary(bin)
                .with_viewport(1100.0, 760.0)
                .with_startup_timeout(Duration::from_secs(20))
                .with_default_timeout(Duration::from_secs(5)),
        )
        .expect("launch demo app"),
    );

    for script in &scripts {
        let trace = run_suite_script(&session, script, JsRunOptions::default(), None);
        assert!(
            trace.passed,
            "Suite script {} failed: {:?}",
            script.relative_path, trace.steps
        );
    }

    session.shutdown();
}

#[test]
fn e2e_tul_studio_dogfood_ts_suite() {
    let suite_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("e2e/studio");
    let scripts = load_suite_folder(&suite_dir).expect("load studio e2e folder");
    let bin = env!("CARGO_BIN_EXE_tul-studio");

    let session = Arc::new(
        SandboxSession::launch(
            LaunchConfig::binary(bin)
                .with_viewport(1440.0, 900.0)
                .with_startup_timeout(Duration::from_secs(20))
                .with_default_timeout(Duration::from_secs(5)),
        )
        .expect("launch tul-studio"),
    );

    for script in &scripts {
        let trace = run_suite_script(&session, script, JsRunOptions::default(), None);
        assert!(
            trace.passed,
            "Studio dogfood script {} failed: {:?}",
            script.relative_path, trace.steps
        );
    }

    session.shutdown();
}

#[test]
fn e2e_js_repl_persistent_devtools_session() {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = Arc::new(
        SandboxSession::launch(
            LaunchConfig::binary(bin)
                .with_viewport(900.0, 650.0)
                .with_startup_timeout(Duration::from_secs(20)),
        )
        .expect("launch demo app"),
    );

    let repl = tul_studio::JsReplSession::new(session.clone()).expect("init repl");

    let r1 = repl.eval("const answer = 40 + 2;", Duration::from_secs(5));
    assert!(r1.ok, "r1 failed: {:?}", r1.error);
    assert_eq!(r1.value, Some(serde_json::json!(42)));

    let r2 = repl.eval("$_ + 8", Duration::from_secs(5));
    assert!(r2.ok, "r2 failed: {:?}", r2.error);
    assert_eq!(r2.value, Some(serde_json::json!(50)));

    let r3 = repl.eval("console.log('hi', answer); answer", Duration::from_secs(5));
    assert!(r3.ok, "r3 failed: {:?}", r3.error);
    assert_eq!(r3.value, Some(serde_json::json!(42)));
    assert!(r3.logs.iter().any(|l| l.contains("hi 42")));

    let r4 = repl.eval("await inspect('submit-btn', 200)", Duration::from_secs(5));
    assert!(r4.ok, "r4 failed: {:?}", r4.error);
    assert_eq!(
        r4.value.as_ref().and_then(|v| v.get("id")).and_then(|v| v.as_str()),
        Some("submit-btn")
    );

    let r5 = repl.eval("await audit()", Duration::from_secs(5));
    assert!(r5.ok, "r5 failed: {:?}", r5.error);
    assert!(r5.value.as_ref().is_some_and(|v| v.get("window").is_some()));

    let err_r = repl.eval("throw new Error('boom')", Duration::from_secs(5));
    assert!(!err_r.ok);
    assert!(err_r.error.unwrap_or_default().contains("boom"));

    repl.reset().expect("reset repl");
    let after_reset = repl.eval("typeof answer", Duration::from_secs(5));
    assert!(after_reset.ok);
    assert_eq!(after_reset.value, Some(serde_json::json!("undefined")));

    drop(repl);
    session.shutdown();
}
