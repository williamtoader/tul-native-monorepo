use std::io::{BufReader, BufWriter};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use tul_studio::protocol::{read_ndjson, write_ndjson};
use tul_studio::{
    expect, ActionAck, AgentEvent, AgentRequest, AgentResponse, AssertionKind, ElementInfo,
    LaunchConfig, LocatorQuery, RectDto, RpcError, SandboxSession, StepStatus, TestScript,
    TestStep, UiSnapshot, WindowInfo, WireMessage, ENV_STUDIO_ADDR, ENV_STUDIO_SESSION,
    PROTOCOL_VERSION,
};

const TINY_PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

fn make_snapshot(status_text: &str, multi_dup: bool) -> UiSnapshot {
    let mut elements = vec![
        ElementInfo {
            path: vec!["root".into(), "status".into()],
            id: "status".into(),
            role: Some("Text".into()),
            label: None,
            description: None,
            placeholder: None,
            value: None,
            text: Some(status_text.into()),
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
    ];
    if multi_dup {
        elements.push(ElementInfo {
            path: vec!["root".into(), "dup".into()],
            id: "dup".into(),
            role: Some("Button".into()),
            label: Some("Dup".into()),
            description: None,
            placeholder: None,
            value: None,
            text: Some("Dup 1".into()),
            bounds: RectDto::new(10.0, 100.0, 80.0, 28.0),
            visible: true,
            focused: None,
            disabled: Some(false),
            checked: None,
            indeterminate: None,
            selected: None,
            expanded: None,
        });
        elements.push(ElementInfo {
            path: vec!["root".into(), "dup-2-host".into(), "dup".into()],
            id: "dup".into(),
            role: Some("Button".into()),
            label: Some("Dup".into()),
            description: None,
            placeholder: None,
            value: None,
            text: Some("Dup 2".into()),
            bounds: RectDto::new(100.0, 100.0, 80.0, 28.0),
            visible: true,
            focused: None,
            disabled: Some(false),
            checked: None,
            indeterminate: None,
            selected: None,
            expanded: None,
        });
    }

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
        elements,
        texts: Vec::new(),
        timestamp_ms: 1,
    }
}

fn spawn_mock_session<F>(
    token: &str,
    handler: F,
) -> (SandboxSession, std::thread::JoinHandle<()>)
where
    F: Fn(AgentRequest, &mut BufWriter<TcpStream>) -> Result<AgentResponse, RpcError> + Send + 'static,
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
                let result = handler(request, &mut writer);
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
            (session, handle)
        }
        other => panic!("Unexpected handshake: {other:?}"),
    }
}

#[test]
fn expect_auto_waits_until_snapshot_updates_and_fails_with_clear_timeout() {
    let poll_count = Arc::new(Mutex::new(0usize));
    let poll_count_srv = poll_count.clone();

    let (session, th) = spawn_mock_session("tok-autowait", move |req, _| match req {
        AgentRequest::Snapshot { .. } => {
            let mut n = poll_count_srv.lock().unwrap();
            *n += 1;
            let text = if *n >= 3 { "Saved OK" } else { "Pending" };
            Ok(AgentResponse::Snapshot(make_snapshot(text, true)))
        }
        AgentRequest::Screenshot { .. } => {
            let _ = BASE64.decode(TINY_PNG_BASE64).unwrap();
            Ok(AgentResponse::Screenshot {
                width: 1,
                height: 1,
                png_base64: TINY_PNG_BASE64.into(),
            })
        }
        _ => Ok(AgentResponse::Ok),
    });

    let page = session.page().with_timeout(Duration::from_millis(800));
    expect(page.get_by_id("status"))
        .to_have_text("Saved OK")
        .expect("should succeed once 3rd snapshot flips");
    assert!(*poll_count.lock().unwrap() >= 3);

    // Expect failure diagnostic includes timeout and locator expression
    let fast_page = session.page().with_timeout(Duration::from_millis(90));
    let err = expect(fast_page.get_by_id("status"))
        .to_have_text("NeverHappens")
        .unwrap_err();
    assert!(err.contains("Assertion failed after"));
    assert!(err.contains("NeverHappens"));

    // Strict violation fails immediately without sleeping full 5s timeout
    let start = Instant::now();
    let strict_page = session.page().with_timeout(Duration::from_secs(5));
    let strict_err = expect(strict_page.get_by_id("dup"))
        .to_be_visible()
        .unwrap_err();
    assert!(strict_err.contains("Strict locator violation"));
    assert!(start.elapsed() < Duration::from_secs(1));

    session.shutdown();
    th.join().unwrap();
}

#[test]
fn run_script_traces_pass_fail_failure_screenshot_and_events() {
    let clicked = Arc::new(Mutex::new(false));
    let clicked_srv = clicked.clone();

    let (session, th) = spawn_mock_session("tok-trace", move |req, writer| match req {
        AgentRequest::Snapshot { .. } => {
            let is_clicked = *clicked_srv.lock().unwrap();
            let text = if is_clicked { "Done" } else { "Initial" };
            Ok(AgentResponse::Snapshot(make_snapshot(text, false)))
        }
        AgentRequest::Click { query, .. } => {
            *clicked_srv.lock().unwrap() = true;
            // Emit streamed agent events to verify drain_events()
            let el = make_snapshot("Done", false).elements[1].clone();
            let _ = write_ndjson(
                writer,
                &WireMessage::Event {
                    event: AgentEvent::ElementPicked {
                        window_index: 0,
                        element: el,
                        suggested_locator: query.unwrap_or_else(|| LocatorQuery::by_id("submit-btn")),
                    },
                },
            );
            let _ = write_ndjson(
                writer,
                &WireMessage::Event {
                    event: AgentEvent::RecordedStep {
                        step: TestStep::TypeText {
                            locator: None,
                            text: "hi".into(),
                        },
                    },
                },
            );
            Ok(AgentResponse::Action(ActionAck {
                target: None,
                point: (50.0, 75.0),
            }))
        }
        AgentRequest::Highlight { .. } => Ok(AgentResponse::Ok),
        AgentRequest::Screenshot { .. } => Ok(AgentResponse::Screenshot {
            width: 1,
            height: 1,
            png_base64: TINY_PNG_BASE64.into(),
        }),
        _ => Ok(AgentResponse::Ok),
    });

    let passing_script = TestScript {
        name: "Mock Pass Script".into(),
        description: String::new(),
        viewport: None,
        steps: vec![
            TestStep::Click {
                locator: LocatorQuery::by_id("submit-btn"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("status"),
                assertion: AssertionKind::ToHaveText {
                    text: "Done".into(),
                    exact: true,
                },
            },
        ],
    };

    let progress_updates = Arc::new(Mutex::new(0usize));
    let pu = progress_updates.clone();
    let trace_ok = session.run_script(
        &passing_script,
        Some(&move |_| {
            *pu.lock().unwrap() += 1;
        }),
    );
    assert!(trace_ok.passed);
    assert_eq!(trace_ok.steps.len(), 2);
    assert!(trace_ok.steps.iter().all(|s| s.status == StepStatus::Passed));
    assert!(*progress_updates.lock().unwrap() >= 3);

    // Check streamed AgentEvents arrived
    std::thread::sleep(Duration::from_millis(30));
    let events = session.drain_events();
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::ElementPicked { .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::RecordedStep { .. })));

    // Failing script captures failure screenshot automatically
    let failing_script = TestScript {
        name: "Mock Fail Script".into(),
        description: String::new(),
        viewport: None,
        steps: vec![
            TestStep::Click {
                locator: LocatorQuery::by_id("submit-btn"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("status"),
                assertion: AssertionKind::ToHaveText {
                    text: "UnreachableText".into(),
                    exact: true,
                },
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("submit-btn"),
                assertion: AssertionKind::ToBeVisible,
            },
        ],
    };

    let trace_fail = session.run_script(&failing_script, None);
    assert!(!trace_fail.passed);
    assert_eq!(trace_fail.steps[0].status, StepStatus::Passed);
    assert_eq!(trace_fail.steps[1].status, StepStatus::Failed);
    assert!(trace_fail.steps[1].screenshot_png_base64.is_some());
    assert_eq!(trace_fail.steps[2].status, StepStatus::Pending);

    session.shutdown();
    th.join().unwrap();
}

#[test]
fn helper_bad_then_good_token() {
    if std::env::var("TUL_STUDIO_TEST_CHILD").ok().as_deref() != Some("1") {
        return;
    }
    let addr = std::env::var(ENV_STUDIO_ADDR).expect("ENV_STUDIO_ADDR");
    let valid_token = std::env::var(ENV_STUDIO_SESSION).expect("ENV_STUDIO_SESSION");

    // 1. Attempt handshake with invalid session token (must be rejected by SandboxSession::launch)
    if let Ok(bad_stream) = TcpStream::connect(&addr) {
        let mut bw = BufWriter::new(bad_stream);
        let _ = write_ndjson(
            &mut bw,
            &WireMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                session_token: "forged-bad-token".into(),
                app_name: "spoof".into(),
                pid: 9999,
            },
        );
    }

    std::thread::sleep(Duration::from_millis(30));

    // 2. Connect with real token and serve Ping / Shutdown
    let good_stream = TcpStream::connect(&addr).expect("connect good");
    let write_clone = good_stream.try_clone().unwrap();
    let mut reader = BufReader::new(good_stream);
    let mut writer = BufWriter::new(write_clone);
    write_ndjson(
        &mut writer,
        &WireMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            session_token: valid_token,
            app_name: "verified-child".into(),
            pid: std::process::id(),
        },
    )
    .unwrap();

    while let Ok(Some(msg)) = read_ndjson(&mut reader) {
        if let WireMessage::Request { id, request } = msg {
            match request {
                AgentRequest::Ping => {
                    let _ = write_ndjson(
                        &mut writer,
                        &WireMessage::Response {
                            id,
                            result: Ok(AgentResponse::Pong { uptime_ms: 42 }),
                        },
                    );
                }
                AgentRequest::Shutdown => {
                    let _ = write_ndjson(
                        &mut writer,
                        &WireMessage::Response {
                            id,
                            result: Ok(AgentResponse::Ok),
                        },
                    );
                    break;
                }
                _ => {
                    let _ = write_ndjson(
                        &mut writer,
                        &WireMessage::Response {
                            id,
                            result: Ok(AgentResponse::Ok),
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn sandbox_launch_rejects_wrong_token_before_accepting_valid_child() {
    let exe = std::env::current_exe().expect("current_exe");
    let cfg = LaunchConfig::binary(exe)
        .with_args(vec![
            "--exact".into(),
            "helper_bad_then_good_token".into(),
            "--nocapture".into(),
        ])
        .with_env("TUL_STUDIO_TEST_CHILD", "1")
        .with_startup_timeout(Duration::from_secs(5));

    let session = SandboxSession::launch(cfg).expect("session should accept valid second connection");
    assert_eq!(session.app_name(), "verified-child");
    assert_eq!(session.page().ping().expect("ping"), 42);
    assert!(
        session
            .logs()
            .iter()
            .any(|l| l.text.contains("Rejected unexpected/invalid handshake")),
        "expected wrong-token rejection log, got: {:?}",
        session.logs()
    );
    session.shutdown();
}
