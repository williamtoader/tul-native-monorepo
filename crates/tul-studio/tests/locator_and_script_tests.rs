use std::collections::HashSet;

use tul_core::{ItemConfig, LayoutEngine, LayoutSettings};
use tul_studio::protocol::{read_ndjson, write_ndjson};
use tul_studio::{
    append_recorded_step, demo_form_script, demo_tasks_and_resize_script, evaluate_assertion,
    evaluate_query, generate_rust_test, hit_test_element, studio::studio_default_layout,
    suggest_for_element, tul_demo_workspace_script, ActionAck, AgentEvent, AgentMode, AgentRequest,
    AgentResponse, AssertionKind, ElementInfo, LocatorQuery, ModifiersDto, MouseButtonDto, RectDto,
    RpcError, TestScript, TestStep, TextInfo, UiSnapshot, WindowInfo, WireMessage,
    PROTOCOL_VERSION,
};

#[allow(clippy::too_many_arguments)]
fn make_el(
    path: &[&str],
    role: Option<&str>,
    label: Option<&str>,
    text: Option<&str>,
    placeholder: Option<&str>,
    value: Option<&str>,
    bounds: RectDto,
    visible: bool,
) -> ElementInfo {
    let path_vec: Vec<String> = path.iter().map(|s| (*s).to_string()).collect();
    let id = path_vec.last().cloned().unwrap_or_default();
    ElementInfo {
        path: path_vec,
        id,
        role: role.map(str::to_string),
        label: label.map(str::to_string),
        description: None,
        placeholder: placeholder.map(str::to_string),
        value: value.map(str::to_string),
        text: text.map(str::to_string),
        bounds,
        visible,
        focused: Some(false),
        disabled: Some(false),
        checked: Some(false),
        indeterminate: None,
        selected: None,
        expanded: None,
    }
}

fn sample_snapshot() -> UiSnapshot {
    let mut submit = make_el(
        &["root", "form-card", "submit-btn"],
        Some("Button"),
        Some("Submit Profile"),
        Some("Submit Profile"),
        None,
        None,
        RectDto::new(40.0, 260.0, 120.0, 32.0),
        true,
    );
    submit.disabled = Some(true);

    let mut terms = make_el(
        &["root", "form-card", "terms-checkbox"],
        Some("Checkbox"),
        Some("Accept Terms"),
        None,
        None,
        None,
        RectDto::new(40.0, 200.0, 180.0, 24.0),
        true,
    );
    terms.checked = Some(true);

    let mut name_in = make_el(
        &["root", "form-card", "name-input"],
        Some("TextInput"),
        Some("Full Name"),
        None,
        Some("Enter name"),
        Some("Ada Lovelace"),
        RectDto::new(40.0, 80.0, 240.0, 32.0),
        true,
    );
    name_in.focused = Some(true);

    let form_card = make_el(
        &["root", "form-card"],
        Some("Group"),
        Some("Profile Form"),
        None,
        None,
        None,
        RectDto::new(20.0, 40.0, 400.0, 320.0),
        true,
    );
    let side_card = make_el(
        &["root", "side-card"],
        Some("Group"),
        Some("Sidebar"),
        None,
        None,
        None,
        RectDto::new(440.0, 40.0, 300.0, 320.0),
        true,
    );
    let dup_a = make_el(
        &["root", "form-card", "action-btn"],
        Some("Button"),
        None,
        Some("Action A"),
        None,
        None,
        RectDto::new(180.0, 260.0, 90.0, 32.0),
        true,
    );
    let dup_b = make_el(
        &["root", "side-card", "action-btn"],
        Some("Button"),
        None,
        Some("Action B"),
        None,
        None,
        RectDto::new(460.0, 260.0, 90.0, 32.0),
        true,
    );
    let hidden_banner = make_el(
        &["root", "side-card", "hidden-banner"],
        Some("Alert"),
        None,
        Some("Hidden notice"),
        None,
        None,
        RectDto::new(460.0, 80.0, 200.0, 28.0),
        false,
    );

    UiSnapshot {
        window: WindowInfo {
            window_id: 1,
            index: 0,
            width: 1000.0,
            height: 700.0,
            origin_x: 0.0,
            origin_y: 0.0,
            is_active: true,
        },
        elements: vec![
            form_card,
            name_in,
            terms,
            submit,
            dup_a,
            side_card,
            dup_b,
            hidden_banner,
        ],
        texts: vec![TextInfo {
            path: vec!["root".into(), "header".into(), "raw-title".into()],
            text: "Unwrapped Static Title".into(),
            bounds: RectDto::new(24.0, 10.0, 220.0, 20.0),
            visible: true,
            is_alternative: false,
        }],
        timestamp_ms: 12345,
    }
}

#[test]
fn locator_queries_and_combinators_cover_all_variants() {
    let snap = sample_snapshot();

    assert_eq!(evaluate_query(&snap, &LocatorQuery::by_id("name-input")).len(), 1);
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_role("button", Some("submit"), false)).len(),
        1
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_role("button", Some("Submit"), true)).len(),
        0
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_role("button", Some("Submit Profile"), true)).len(),
        1
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_label("Accept Terms", true)).len(),
        1
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_label("terms", false)).len(),
        1
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_placeholder("Enter name", true)).len(),
        1
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_placeholder("enter", false)).len(),
        1
    );
    // Element text match
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_text("Action A", true)).len(),
        1
    );
    // Fallback to TextInfo when no ElementInfo has the text
    let fallback = evaluate_query(&snap, &LocatorQuery::by_text("Static Title", false));
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].id, "raw-title");
    assert_eq!(fallback[0].role.as_deref(), Some("StaticText"));

    // ByPath
    assert_eq!(
        evaluate_query(
            &snap,
            &LocatorQuery::by_path(vec![
                "root".into(),
                "side-card".into(),
                "action-btn".into()
            ])
        )
        .len(),
        1
    );

    // Within scope disambiguation
    let scoped = LocatorQuery::by_id("action-btn").within(LocatorQuery::by_id("side-card"));
    let scoped_matches = evaluate_query(&snap, &scoped);
    assert_eq!(scoped_matches.len(), 1);
    assert_eq!(scoped_matches[0].text.as_deref(), Some("Action B"));

    // FilterText & FilterVisible
    let dup_filtered = LocatorQuery::by_id("action-btn").filter_text("Ada", false);
    assert!(evaluate_query(&snap, &dup_filtered).is_empty());
    let side_action = LocatorQuery::by_id("action-btn").filter_text("Action B", true);
    assert_eq!(evaluate_query(&snap, &side_action).len(), 1);

    assert!(
        evaluate_query(
            &snap,
            &LocatorQuery::by_id("hidden-banner").filter_visible()
        )
        .is_empty()
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_id("action-btn").first())[0]
            .text
            .as_deref(),
        Some("Action A")
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_id("action-btn").last())[0]
            .text
            .as_deref(),
        Some("Action B")
    );
    assert_eq!(
        evaluate_query(&snap, &LocatorQuery::by_id("action-btn").nth(1))[0]
            .text
            .as_deref(),
        Some("Action B")
    );
}

#[test]
fn suggest_for_element_and_hit_test_select_most_specific() {
    let mut snap = sample_snapshot();
    // Point inside submit-btn (which also lies inside form-card) must hit submit-btn (smallest area)
    let hit = hit_test_element(&snap, 80.0, 275.0).expect("should hit submit-btn");
    assert_eq!(hit.id, "submit-btn");

    // Hidden elements are skipped by hit_test_element
    let hit_hidden_area = hit_test_element(&snap, 500.0, 90.0).expect("should hit side-card instead");
    assert_eq!(hit_hidden_area.id, "side-card");

    // Role + exact name preferred when unique
    let loc_submit = suggest_for_element(&hit, &snap);
    assert_eq!(
        loc_submit,
        LocatorQuery::by_role("Button", Some("Submit Profile"), true)
    );

    // Duplicate IDs without unique label/role+name -> disambiguates cleanly via text or .nth()
    let anon_dup1 = make_el(
        &["root", "list", "dup-item"],
        Some("Div"),
        None,
        None,
        None,
        None,
        RectDto::new(10.0, 10.0, 50.0, 20.0),
        true,
    );
    let anon_dup2 = make_el(
        &["root", "list", "dup-item-2-parent", "dup-item"],
        Some("Div"),
        None,
        None,
        None,
        None,
        RectDto::new(10.0, 40.0, 50.0, 20.0),
        true,
    );
    snap.elements.push(anon_dup1.clone());
    snap.elements.push(anon_dup2.clone());
    assert_eq!(
        suggest_for_element(&anon_dup2, &snap),
        LocatorQuery::by_id("dup-item").nth(1)
    );
}

#[test]
fn evaluate_assertion_covers_all_ten_variants() {
    let snap = sample_snapshot();

    // 1. ToBeVisible
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToBeVisible
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("hidden-banner"),
        &AssertionKind::ToBeVisible
    )
    .is_err());

    // Strict violation on duplicate match
    let strict_err = evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("action-btn"),
        &AssertionKind::ToBeVisible,
    )
    .unwrap_err();
    assert!(strict_err.contains("Strict locator violation"));

    // 2. ToBeHidden
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("hidden-banner"),
        &AssertionKind::ToBeHidden
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("does-not-exist"),
        &AssertionKind::ToBeHidden
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToBeHidden
    )
    .is_err());

    // 3. ToExist
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("hidden-banner"),
        &AssertionKind::ToExist
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("missing"),
        &AssertionKind::ToExist
    )
    .is_err());

    // 4. ToHaveCount
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("action-btn"),
        &AssertionKind::ToHaveCount { count: 2 }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("action-btn"),
        &AssertionKind::ToHaveCount { count: 1 }
    )
    .is_err());

    // 5. ToHaveText
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToHaveText {
            text: "submit".into(),
            exact: false
        }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToHaveText {
            text: "submit".into(),
            exact: true
        }
    )
    .is_err());

    // 6. ToHaveValue
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("name-input"),
        &AssertionKind::ToHaveValue {
            value: "Ada Lovelace".into()
        }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("name-input"),
        &AssertionKind::ToHaveValue {
            value: "Grace".into()
        }
    )
    .is_err());

    // 7. ToBeChecked
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("terms-checkbox"),
        &AssertionKind::ToBeChecked { expected: true }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("terms-checkbox"),
        &AssertionKind::ToBeChecked { expected: false }
    )
    .is_err());

    // 8. ToBeDisabled
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToBeDisabled { expected: true }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("name-input"),
        &AssertionKind::ToBeDisabled { expected: false }
    )
    .is_ok());

    // 9. ToBeFocused
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("name-input"),
        &AssertionKind::ToBeFocused
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToBeFocused
    )
    .is_err());

    // 10. ToHaveBoundsMin
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToHaveBoundsMin {
            min_width: 100.0,
            min_height: 30.0
        }
    )
    .is_ok());
    assert!(evaluate_assertion(
        &snap,
        &LocatorQuery::by_id("submit-btn"),
        &AssertionKind::ToHaveBoundsMin {
            min_width: 500.0,
            min_height: 30.0
        }
    )
    .is_err());
}

#[test]
fn append_recorded_step_coalesces_consecutive_untargeted_typing() {
    let mut steps = Vec::new();
    append_recorded_step(
        &mut steps,
        TestStep::Click {
            locator: LocatorQuery::by_id("name-input"),
        },
    );
    append_recorded_step(
        &mut steps,
        TestStep::TypeText {
            locator: None,
            text: "A".into(),
        },
    );
    append_recorded_step(
        &mut steps,
        TestStep::TypeText {
            locator: None,
            text: "da".into(),
        },
    );
    // Targeted TypeText must not merge into previous None TypeText
    append_recorded_step(
        &mut steps,
        TestStep::TypeText {
            locator: Some(LocatorQuery::by_id("email-input")),
            text: "x".into(),
        },
    );

    assert_eq!(steps.len(), 3);
    assert_eq!(
        steps[1],
        TestStep::TypeText {
            locator: None,
            text: "Ada".into(),
        }
    );
}

#[test]
fn script_presets_round_trip_and_rust_codegen() {
    for preset in [
        demo_form_script(),
        demo_tasks_and_resize_script(),
        tul_demo_workspace_script(),
    ] {
        let json = serde_json::to_string_pretty(&preset).expect("serialize preset");
        let parsed: TestScript = serde_json::from_str(&json).expect("deserialize preset");
        assert_eq!(parsed, preset);
    }

    let code = generate_rust_test(&demo_form_script(), "env!(\"CARGO_BIN_EXE_tul-studio-demo-app\")");
    assert!(code.contains("#[test]"));
    assert!(code.contains("fn demo_app_profile_form_flow() -> Result<(), String>"));
    assert!(code.contains("SandboxSession::launch(config)?"));
    assert!(code.contains("page.get_by_id(\"name-input\").fill(\"Ada Lovelace\")?;"));
    assert!(code.contains("expect(page.get_by_id(\"submit-btn\")).to_be_enabled()?;"));
    assert!(code.contains("page.screenshot_png()?"));
}

fn collect_component_names(items: &[ItemConfig], out: &mut HashSet<String>) {
    for item in items {
        if let Some(ref name) = item.component_name {
            out.insert(name.clone());
        }
        collect_component_names(&item.content, out);
    }
}

#[test]
fn studio_default_layout_loads_all_seven_panels() {
    let layout = studio_default_layout();
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(layout).expect("studio layout loads cleanly");

    let cfg = engine.to_config();
    let mut names = HashSet::new();
    collect_component_names(&cfg.content, &mut names);

    for expected in [
        "launcher",
        "project_files",
        "preview",
        "script_editor",
        "codegen",
        "trace",
        "perf",
        "console",
        "debugger",
        "inspector",
        "state_inspector",
    ] {
        assert!(
            names.contains(expected),
            "studio_default_layout missing panel {expected:?}"
        );
    }
}

#[test]
fn studio_sidebar_stacks_disable_splitting_while_center_allows_it() {
    let layout = studio_default_layout();
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(layout).expect("studio layout loads cleanly");

    let mut left_split_disabled = false;
    let mut right_split_disabled = false;
    let mut center_split_allowed = false;

    for sid in engine.get_all_stacks() {
        let s = engine.node(&sid).unwrap().as_stack().unwrap();
        match s.tab_position {
            tul_core::TabPosition::Left => left_split_disabled = s.disable_split,
            tul_core::TabPosition::Right => right_split_disabled = s.disable_split,
            tul_core::TabPosition::Top => center_split_allowed = !s.disable_split,
            _ => {}
        }
    }

    assert!(left_split_disabled, "left sidebar stack must disable split");
    assert!(right_split_disabled, "right sidebar stack must disable split");
    assert!(center_split_allowed, "center editor stack must allow split");
}

#[test]
fn wire_protocol_round_trips_every_request_response_and_event_variant() {
    let snap = sample_snapshot();
    let win = snap.window.clone();
    let el = snap.elements[0].clone();

    let messages = vec![
        WireMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            session_token: "tok-123".into(),
            app_name: "demo".into(),
            pid: 100,
        },
        WireMessage::Request {
            id: 1,
            request: AgentRequest::Ping,
        },
        WireMessage::Request {
            id: 2,
            request: AgentRequest::ListWindows,
        },
        WireMessage::Request {
            id: 3,
            request: AgentRequest::Snapshot {
                window_index: Some(0),
            },
        },
        WireMessage::Request {
            id: 4,
            request: AgentRequest::Query {
                window_index: Some(0),
                query: LocatorQuery::by_id("submit-btn"),
            },
        },
        WireMessage::Request {
            id: 5,
            request: AgentRequest::Click {
                window_index: Some(0),
                query: Some(LocatorQuery::by_id("submit-btn")),
                point: None,
                button: MouseButtonDto::Left,
                click_count: 1,
                modifiers: ModifiersDto::default(),
            },
        },
        WireMessage::Request {
            id: 6,
            request: AgentRequest::Screenshot {
                window_index: Some(0),
            },
        },
        WireMessage::Request {
            id: 7,
            request: AgentRequest::SetMode {
                mode: AgentMode::PickLocator,
            },
        },
        WireMessage::Response {
            id: 1,
            result: Ok(AgentResponse::Ok),
        },
        WireMessage::Response {
            id: 2,
            result: Ok(AgentResponse::Pong { uptime_ms: 99 }),
        },
        WireMessage::Response {
            id: 3,
            result: Ok(AgentResponse::Windows(vec![win.clone()])),
        },
        WireMessage::Response {
            id: 4,
            result: Ok(AgentResponse::Snapshot(snap.clone())),
        },
        WireMessage::Response {
            id: 5,
            result: Ok(AgentResponse::Matches(vec![el.clone()])),
        },
        WireMessage::Response {
            id: 6,
            result: Ok(AgentResponse::Action(ActionAck {
                target: Some(el.clone()),
                point: (10.0, 20.0),
            })),
        },
        WireMessage::Response {
            id: 7,
            result: Ok(AgentResponse::WindowResized(win.clone())),
        },
        WireMessage::Response {
            id: 8,
            result: Ok(AgentResponse::Screenshot {
                width: 100,
                height: 80,
                png_base64: "AAAA".into(),
            }),
        },
        WireMessage::Response {
            id: 9,
            result: Err(RpcError::new("not_found", "missing")),
        },
        WireMessage::Event {
            event: AgentEvent::ElementPicked {
                window_index: 0,
                element: el,
                suggested_locator: LocatorQuery::by_id("form-card"),
            },
        },
        WireMessage::Event {
            event: AgentEvent::WindowChanged { windows: vec![win] },
        },
    ];

    for msg in messages {
        let mut buf = Vec::new();
        write_ndjson(&mut buf, &msg).expect("write_ndjson must serialize every variant");
        let mut cursor = std::io::Cursor::new(buf);
        let decoded = read_ndjson(&mut cursor)
            .expect("read_ndjson must deserialize")
            .expect("expected message");
        assert_eq!(decoded, msg);
    }
}
