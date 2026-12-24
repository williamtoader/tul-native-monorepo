use tul_core::engine::{DragPayload, LayoutEngine, SplitterResizeParams};
use tul_core::events::LayoutEvent;
use tul_core::geometry::{
    compute_drop_indicator_rect, compute_stack_body_drop_edge, compute_tab_insert_index,
    find_spatial_focus_target, DropEdge, DropTarget, FocusDirection, Point, Rect,
};
use tul_core::node::NodeKind;
use tul_core::types::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, NodeId, SizeSpec,
    SplitDirection, TabPosition,
};

fn ide_sample_config() -> LayoutConfig {
    LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![
            ItemConfig::component("sidebar", "Toolkit").with_closeable(false),
        ])
        .with_size(SizeSpec::Px(300.0))
        .with_min_width(DimensionConstraint::Px(300.0))
        .with_tab_position(TabPosition::Left)
        .with_controls(true, false, false, true)
        .with_prevent_empty_closure(true),
        ItemConfig::column(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "How to use"),
                ItemConfig::component("generic", "README.md"),
                ItemConfig::component("editor", "main.js"),
                ItemConfig::component("editor", "layout.json"),
            ])
            .with_size(SizeSpec::Weight(70.0))
            .with_controls(false, true, false, true)
            .with_prevent_empty_closure(true),
            ItemConfig::stack(vec![
                ItemConfig::component("console", "Terminal").with_closeable(false),
            ])
            .with_size(SizeSpec::Weight(30.0))
            .with_tab_position(TabPosition::Bottom)
            .with_prevent_empty_closure(true),
        ])
        .with_size(SizeSpec::Weight(80.0)),
        ItemConfig::stack(vec![
            ItemConfig::component("generic", "Assistant"),
            ItemConfig::component("datagrid", "Database"),
        ])
        .with_size(SizeSpec::Weight(20.0))
        .with_tab_position(TabPosition::Right)
        .with_minimized(true)
        .with_controls(true, true, false, true)
        .with_prevent_empty_closure(true),
    ]))
}

#[test]
fn json_roundtrip_matches_tulweb_schema() {
    let mut engine = LayoutEngine::default();
    let cfg = ide_sample_config();
    engine.load_layout(cfg).unwrap();

    let exported = engine.to_config();
    let json_str = serde_json::to_string_pretty(&exported).unwrap();

    // Verify camelCase keys and CSS size units
    assert!(json_str.contains("\"300px\""));
    assert!(json_str.contains("\"tabPosition\": \"left\""));
    assert!(json_str.contains("\"preventEmptyClosure\": true"));
    assert!(json_str.contains("\"componentName\": \"sidebar\""));

    let reparsed: LayoutConfig = serde_json::from_str(&json_str).unwrap();
    let mut engine2 = LayoutEngine::default();
    engine2.load_layout(reparsed).unwrap();
    assert_eq!(engine2.get_all_stacks().len(), 4);
}

#[test]
fn weight_normalization_scales_to_100() {
    let mut engine = LayoutEngine::default();
    let cfg = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![ItemConfig::component("generic", "A")])
            .with_size(SizeSpec::Weight(10.0)),
        ItemConfig::stack(vec![ItemConfig::component("generic", "B")])
            .with_size(SizeSpec::Weight(30.0)),
        ItemConfig::stack(vec![ItemConfig::component("generic", "C")])
            .with_size(SizeSpec::Px(250.0)),
    ]));
    engine.load_layout(cfg).unwrap();

    let root = engine.node(engine.root().unwrap()).unwrap();
    let a = engine.node(&root.children[0]).unwrap();
    let b = engine.node(&root.children[1]).unwrap();
    let c = engine.node(&root.children[2]).unwrap();

    assert_eq!(a.size, Some(SizeSpec::Weight(25.0)));
    assert_eq!(b.size, Some(SizeSpec::Weight(75.0)));
    assert_eq!(c.size, Some(SizeSpec::Px(250.0)));
}

#[test]
fn stack_minimize_and_maximize_are_mutually_exclusive() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("generic", "One"),
        ])))
        .unwrap();
    let stack_id = engine.get_all_stacks()[0].clone();

    assert!(engine.toggle_minimize(&stack_id));
    assert!(engine.node(&stack_id).unwrap().is_minimized());
    assert!(!engine.node(&stack_id).unwrap().is_maximized());

    // Maximizing unminimizes first
    assert!(engine.toggle_maximize(&stack_id));
    assert!(!engine.node(&stack_id).unwrap().is_minimized());
    assert!(engine.node(&stack_id).unwrap().is_maximized());

    // Minimizing unmaximizes first
    assert!(engine.toggle_minimize(&stack_id));
    assert!(engine.node(&stack_id).unwrap().is_minimized());
    assert!(!engine.node(&stack_id).unwrap().is_maximized());

    // Activating a tab unminimizes the stack
    assert!(engine.set_active_tab(&stack_id, 0));
    assert!(!engine.node(&stack_id).unwrap().is_minimized());
}

#[test]
fn closing_tabs_updates_active_index_and_collapses_single_child_containers() {
    let mut engine = LayoutEngine::default();
    let cfg = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![
            ItemConfig::component("generic", "Tab1"),
            ItemConfig::component("generic", "Tab2"),
            ItemConfig::component("generic", "Tab3"),
        ]),
        ItemConfig::stack(vec![ItemConfig::component("generic", "Other")]),
    ]));
    engine.load_layout(cfg).unwrap();

    let stacks = engine.get_all_stacks();
    let s1 = stacks[0].clone();
    let s2 = stacks[1].clone();

    engine.set_active_tab(&s1, 2);
    let c3 = engine.node(&s1).unwrap().children[2].clone();
    assert!(engine.close_component(&c3));
    assert_eq!(
        engine.node(&s1).unwrap().as_stack().unwrap().active_child_index,
        1
    );

    // Close remaining tab in s2 => empty stack s2 removed, row has 1 child => s1 stays under root row or promoted
    let other_comp = engine.node(&s2).unwrap().children[0].clone();
    assert!(engine.close_component(&other_comp));
    assert!(engine.get_stack_by_id(&s2).is_none());
    assert_eq!(engine.get_all_stacks(), vec![s1]);
}

#[test]
fn nested_single_child_container_collapses_into_grandparent() {
    let mut engine = LayoutEngine::default();
    let cfg = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![ItemConfig::component("generic", "Left")])
            .with_size(SizeSpec::Weight(40.0)),
        ItemConfig::column(vec![
            ItemConfig::stack(vec![ItemConfig::component("generic", "TopRight")]),
            ItemConfig::stack(vec![ItemConfig::component("generic", "BotRight")]),
        ])
        .with_size(SizeSpec::Weight(60.0)),
    ]));
    engine.load_layout(cfg).unwrap();

    let stacks = engine.get_all_stacks();
    let bot_right_comp = engine.node(&stacks[2]).unwrap().children[0].clone();
    assert!(engine.close_component(&bot_right_comp));

    // Inner column had 1 remaining child -> collapsed directly into root row inheriting 60% weight!
    let root = engine.node(engine.root().unwrap()).unwrap();
    assert_eq!(root.children.len(), 2);
    assert!(matches!(
        engine.node(&root.children[1]).unwrap().kind,
        NodeKind::Stack(_)
    ));
    assert_eq!(
        engine.node(&root.children[1]).unwrap().size,
        Some(SizeSpec::Weight(60.0))
    );
}

#[test]
fn persistent_and_uncloseable_guards_prevent_closure() {
    let mut engine = LayoutEngine::default();
    let cfg = LayoutConfig::from_root(
        ItemConfig::stack(vec![
            ItemConfig::component("sidebar", "Toolkit").with_closeable(false),
            ItemConfig::component("generic", "Closable"),
        ])
        .with_prevent_empty_closure(true),
    );
    engine.load_layout(cfg).unwrap();

    let stack_id = engine.get_all_stacks()[0].clone();
    let comp_locked = engine.node(&stack_id).unwrap().children[0].clone();
    let comp_free = engine.node(&stack_id).unwrap().children[1].clone();

    assert!(!engine.close_component(&comp_locked));
    assert!(engine.close_component(&comp_free));
    assert_eq!(engine.node(&stack_id).unwrap().children.len(), 1);

    // Even if all tabs removed via close_stack on an empty persistent stack, it stays alive
    let cfg2 = LayoutConfig::from_root(
        ItemConfig::stack(vec![ItemConfig::component("generic", "Only")])
            .with_prevent_empty_closure(true),
    );
    engine.load_layout(cfg2).unwrap();
    let s = engine.get_all_stacks()[0].clone();
    engine.close_stack(&s);
    assert!(engine.get_stack_by_id(&s).is_some());
    assert!(engine.node(&s).unwrap().children.is_empty());
}

#[test]
fn drag_drop_geometry_matches_tulweb_quadrants_and_center() {
    let rect = Rect::new(0.0, 0.0, 400.0, 200.0);
    // Center 25% half-extent: x in (100, 300), y in (50, 150)
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(200.0, 100.0), rect),
        DropEdge::Center
    );
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(200.0, 10.0), rect),
        DropEdge::Top
    );
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(200.0, 190.0), rect),
        DropEdge::Bottom
    );
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(10.0, 100.0), rect),
        DropEdge::Left
    );
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(390.0, 100.0), rect),
        DropEdge::Right
    );

    let right_indicator = compute_drop_indicator_rect(rect, DropEdge::Right);
    assert_eq!(right_indicator, Rect::new(200.0, 0.0, 200.0, 200.0));

    let tabs = vec![
        Rect::new(10.0, 0.0, 80.0, 30.0),
        Rect::new(92.0, 0.0, 80.0, 30.0),
    ];
    let (idx0, _) = compute_tab_insert_index(
        Point::new(30.0, 15.0),
        &tabs,
        Rect::new(0.0, 0.0, 300.0, 30.0),
        false,
    );
    let (idx2, _) = compute_tab_insert_index(
        Point::new(160.0, 15.0),
        &tabs,
        Rect::new(0.0, 0.0, 300.0, 30.0),
        false,
    );
    assert_eq!(idx0, 0);
    assert_eq!(idx2, 2);
}

#[test]
fn drag_drop_moves_tab_preserving_id_and_splits_orthogonally() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("editor", "A"),
                ItemConfig::component("editor", "B"),
            ])
            .with_size(SizeSpec::Weight(50.0)),
            ItemConfig::stack(vec![ItemConfig::component("console", "C")])
                .with_size(SizeSpec::Weight(50.0)),
        ])))
        .unwrap();
    let _ = engine.drain_events();

    let stacks = engine.get_all_stacks();
    let s1 = stacks[0].clone();
    let s2 = stacks[1].clone();
    let comp_a = engine.node(&s1).unwrap().children[0].clone();

    // Drop tab A onto bottom of s2 -> wraps s2 in a Column [s2, new_stack(A)]
    let moved = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: comp_a.clone(),
            source_stack_id: s1.clone(),
        },
        DropTarget::Stack {
            stack_id: s2.clone(),
            edge: DropEdge::Bottom,
        },
    );
    assert_eq!(moved, Some(comp_a.clone()));
    assert_eq!(engine.get_all_stacks().len(), 3);

    let events = engine.drain_events();
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::WillMove { component_id, .. } if component_id == &comp_a)));
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::DidMove { component_id, .. } if component_id == &comp_a)));
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::Move { component_id } if component_id == &comp_a)));
}

#[test]
fn splitter_drag_respects_min_width_and_minimized_guard() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![ItemConfig::component("generic", "Left")])
                .with_size(SizeSpec::Weight(50.0))
                .with_min_width(DimensionConstraint::Px(200.0)),
            ItemConfig::stack(vec![ItemConfig::component("generic", "Right")])
                .with_size(SizeSpec::Weight(50.0)),
        ])))
        .unwrap();

    let root_id = engine.root().unwrap().clone();
    let stacks = engine.get_all_stacks();
    let left = stacks[0].clone();
    let right = stacks[1].clone();

    // Drag left by -450px on a 1000px container -> clamped to minWidth 200px (20%)
    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root_id.clone(),
        prev_id: left.clone(),
        next_id: right.clone(),
        start_prev_size: SizeSpec::Weight(50.0),
        start_next_size: SizeSpec::Weight(50.0),
        diff_px: -450.0,
        container_px: 1000.0,
        prev_actual_px: 500.0,
        next_actual_px: 500.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));

    assert_eq!(engine.node(&left).unwrap().size, Some(SizeSpec::Weight(20.0)));
    assert_eq!(engine.node(&right).unwrap().size, Some(SizeSpec::Weight(80.0)));

    // Reset splitter restores 50/50
    assert!(engine.reset_splitter(&root_id, &left, &right));
    assert_eq!(engine.node(&left).unwrap().size, Some(SizeSpec::Weight(50.0)));

    // Minimized adjacent item refuses splitter drag
    engine.toggle_minimize(&left);
    assert!(!engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root_id,
        prev_id: left,
        next_id: right,
        start_prev_size: SizeSpec::Weight(50.0),
        start_next_size: SizeSpec::Weight(50.0),
        diff_px: 50.0,
        container_px: 1000.0,
        prev_actual_px: 40.0,
        next_actual_px: 960.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));
}

#[test]
fn popout_detach_and_restore_preserves_stack_and_state() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![ItemConfig::component("editor", "Main")]),
            ItemConfig::stack(vec![ItemConfig::component("console", "Logs")]),
        ])))
        .unwrap();

    let stacks = engine.get_all_stacks();
    let logs_stack = stacks[1].clone();
    let record = engine.popout_stack(&logs_stack).unwrap();

    assert!(engine.node(&logs_stack).unwrap().as_stack().unwrap().is_popout_child);
    assert_eq!(engine.get_all_stacks().len(), 1);

    assert!(engine.restore_popout(&record.popout_id, false));
    assert!(!engine.node(&logs_stack).unwrap().as_stack().unwrap().is_popout_child);
    assert_eq!(engine.get_all_stacks().len(), 2);
}

#[test]
fn spatial_focus_picks_nearest_center_in_direction() {
    let a = NodeId::from("a");
    let b = NodeId::from("b");
    let c = NodeId::from("c");
    let candidates = vec![
        (a.clone(), Rect::new(0.0, 0.0, 100.0, 100.0)),
        (b.clone(), Rect::new(120.0, 0.0, 100.0, 100.0)),
        (c.clone(), Rect::new(300.0, 0.0, 100.0, 100.0)),
    ];

    assert_eq!(
        find_spatial_focus_target(&a, candidates[0].1, &candidates, FocusDirection::Right),
        Some(b)
    );
    assert_eq!(
        find_spatial_focus_target(&a, candidates[0].1, &candidates, FocusDirection::Left),
        None
    );
}

#[test]
fn tab_reorder_within_same_stack_adjusts_index_correctly() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("editor", "T0"),
            ItemConfig::component("editor", "T1"),
            ItemConfig::component("editor", "T2"),
        ])))
        .unwrap();

    let stack_id = engine.get_all_stacks()[0].clone();
    let t0 = engine.node(&stack_id).unwrap().children[0].clone();
    let t1 = engine.node(&stack_id).unwrap().children[1].clone();
    let t2 = engine.node(&stack_id).unwrap().children[2].clone();

    // Drag T0 past T2 (insert_index = 3 -> adjusted to 2)
    engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: t0.clone(),
            source_stack_id: stack_id.clone(),
        },
        DropTarget::Stack {
            stack_id: stack_id.clone(),
            edge: DropEdge::TabInsert { index: 3 },
        },
    );

    assert_eq!(engine.node(&stack_id).unwrap().children, vec![t1, t2, t0]);
    assert_eq!(
        engine
            .node(&stack_id)
            .unwrap()
            .as_stack()
            .unwrap()
            .active_child_index,
        2
    );
}

#[test]
fn external_drop_onto_empty_root_builds_row_and_stack_with_tab_position() {
    let mut engine = LayoutEngine::default();
    engine.load_layout(LayoutConfig::default()).unwrap();
    assert!(engine.root().is_none());

    let cfg = ItemConfig::component("generic", "Left Stack").with_tab_position(TabPosition::Left);
    let comp_id = engine
        .execute_drop(DragPayload::ExternalConfig(cfg), DropTarget::EmptyRoot)
        .unwrap();

    let stacks = engine.get_all_stacks();
    assert_eq!(stacks.len(), 1);
    let stack = engine.node(&stacks[0]).unwrap();
    assert_eq!(stack.as_stack().unwrap().tab_position, TabPosition::Left);
    assert_eq!(stack.children, vec![comp_id]);
}

#[test]
fn popout_rejects_body_split_and_auto_closes_when_last_tab_closed() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![ItemConfig::component("editor", "Main")]),
            ItemConfig::stack(vec![ItemConfig::component("console", "Logs")]),
        ])))
        .unwrap();

    let logs_stack = engine.get_all_stacks()[1].clone();
    let logs_comp = engine.node(&logs_stack).unwrap().children[0].clone();
    let record = engine.popout_stack(&logs_stack).unwrap();

    // Body split drop onto popped-out stack must be rejected
    let rejected = engine.execute_drop(
        DragPayload::ExternalConfig(ItemConfig::component("generic", "Nope")),
        DropTarget::Stack {
            stack_id: logs_stack.clone(),
            edge: DropEdge::Left,
        },
    );
    assert!(rejected.is_none());

    // Closing the only tab inside the popout auto-closes popout without reintegration
    assert!(engine.close_component(&logs_comp));
    assert!(!engine.popouts().contains_key(&record.popout_id));
    assert!(engine.get_item_by_id(&logs_stack).is_none());
}

#[test]
fn popout_nested_bottom_stack_restores_to_original_column_and_size() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine.load_layout(ide_sample_config()).unwrap();

    let root_id = engine.root().unwrap().clone();
    let mid_col_id = engine.node(&root_id).unwrap().children[1].clone();
    let editor_stack_id = engine.node(&mid_col_id).unwrap().children[0].clone();
    let terminal_stack_id = engine.node(&mid_col_id).unwrap().children[1].clone();

    // Pop out the bottom Terminal stack inside the middle Column
    let record = engine.popout_stack(&terminal_stack_id).unwrap();

    // Middle Column should remain alive with its single Editor stack child
    assert_eq!(
        engine.node(&mid_col_id).unwrap().children,
        vec![editor_stack_id.clone()]
    );
    assert_eq!(engine.node(&root_id).unwrap().children.len(), 3);

    // Close popout and restore -> Terminal must return to middle Column at index 1 with 70/30 weights
    assert!(engine.restore_popout(&record.popout_id, false));
    assert_eq!(engine.node(&root_id).unwrap().children.len(), 3);
    assert_eq!(
        engine.node(&mid_col_id).unwrap().children,
        vec![editor_stack_id.clone(), terminal_stack_id.clone()]
    );
    assert_eq!(
        engine.node(&editor_stack_id).unwrap().size,
        Some(SizeSpec::Weight(70.0))
    );
    assert_eq!(
        engine.node(&terminal_stack_id).unwrap().size,
        Some(SizeSpec::Weight(30.0))
    );
}

#[test]
fn cross_window_tab_moves_between_main_and_popout_windows() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine.load_layout(ide_sample_config()).unwrap();

    let root_id = engine.root().unwrap().clone();
    let mid_col_id = engine.node(&root_id).unwrap().children[1].clone();
    let editor_stack_id = engine.node(&mid_col_id).unwrap().children[0].clone();
    let terminal_stack_id = engine.node(&mid_col_id).unwrap().children[1].clone();
    let right_stack_id = engine.node(&root_id).unwrap().children[2].clone();

    // Pop out the Terminal stack (which has prevent_empty_closure: true)
    let term_pop = engine.popout_stack(&terminal_stack_id).unwrap();
    let main_js = engine.node(&editor_stack_id).unwrap().children[2].clone();

    // 1. Move main.js from Main window into Popout window via TabInsert
    let moved_into_popout = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: main_js.clone(),
            source_stack_id: editor_stack_id.clone(),
        },
        DropTarget::Stack {
            stack_id: terminal_stack_id.clone(),
            edge: DropEdge::TabInsert { index: 1 },
        },
    );
    assert_eq!(moved_into_popout, Some(main_js.clone()));
    assert_eq!(engine.node(&terminal_stack_id).unwrap().children.len(), 2);

    // 2. Pop out the Right stack too, then move a tab from Terminal popout into Right popout via Center
    let _right_pop = engine.popout_stack(&right_stack_id).unwrap();
    let moved_popout_to_popout = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: main_js.clone(),
            source_stack_id: terminal_stack_id.clone(),
        },
        DropTarget::Stack {
            stack_id: right_stack_id.clone(),
            edge: DropEdge::Center,
        },
    );
    assert_eq!(moved_popout_to_popout, Some(main_js.clone()));
    assert_eq!(engine.node(&right_stack_id).unwrap().children.len(), 3);

    // 3. Drag the sole remaining tab (Terminal) out of the popped-out Terminal stack back into Main
    let terminal_comp = engine.node(&terminal_stack_id).unwrap().children[0].clone();
    let moved_back_to_main = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: terminal_comp.clone(),
            source_stack_id: terminal_stack_id.clone(),
        },
        DropTarget::Stack {
            stack_id: editor_stack_id.clone(),
            edge: DropEdge::Center,
        },
    );
    assert_eq!(moved_back_to_main, Some(terminal_comp.clone()));
    // Popout auto-closed despite prevent_empty_closure: true
    assert!(!engine.popouts().contains_key(&term_pop.popout_id));
    assert!(engine.get_item_by_id(&terminal_stack_id).is_none());
    assert!(engine.node(&editor_stack_id).unwrap().children.contains(&terminal_comp));
}

#[test]
fn set_component_title_and_find_stack_by_component_type_work() {
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(ide_sample_config()).unwrap();

    let found_editor_stack = engine.find_first_stack_with_component_type("editor").unwrap();
    let main_js = engine.node(&found_editor_stack).unwrap().children[0].clone();
    assert_eq!(engine.find_stack_for_component(&main_js), Some(found_editor_stack.clone()));
    assert!(engine.find_first_stack_with_component_type("nonexistent").is_none());

    assert!(engine.set_component_title(&main_js, "renamed.js"));
    let updated_title = engine
        .get_component_by_id(&main_js)
        .unwrap()
        .as_component()
        .unwrap()
        .title
        .clone();
    assert_eq!(updated_title, "renamed.js");
}

#[test]
fn toggle_maximize_enters_switches_and_restores_cleanly() {
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(ide_sample_config()).unwrap();

    let stacks = engine.get_all_stacks();
    let first = &stacks[0];
    let second = &stacks[1];

    assert_eq!(engine.find_maximized_stack(), None);
    assert!(engine.toggle_maximize(first));
    assert_eq!(engine.find_maximized_stack(), Some(first.clone()));

    // Maximizing a second stack clears the first
    assert!(engine.toggle_maximize(second));
    assert_eq!(engine.find_maximized_stack(), Some(second.clone()));
    assert!(!engine.node(first).unwrap().is_maximized());

    // Toggling the maximized stack restores to normal tiling
    assert!(engine.toggle_maximize(second));
    assert_eq!(engine.find_maximized_stack(), None);
    assert!(!engine.node(second).unwrap().is_maximized());
}

#[test]
fn maximized_stack_only_allows_header_reorder_or_cross_window_drop() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..Default::default()
    });
    engine.load_layout(ide_sample_config()).unwrap();

    let editor_stack = engine.find_first_stack_with_component_type("editor").unwrap();
    let sidebar_stack = engine.find_first_stack_with_component_type("sidebar").unwrap();
    let terminal_stack = engine.find_first_stack_with_component_type("console").unwrap();

    let editor_children = engine.node(&editor_stack).unwrap().children.clone();
    assert!(editor_children.len() >= 2);
    let first_tab = editor_children[0].clone();
    let second_tab = editor_children[1].clone();

    // Pop out terminal stack into a separate window before maximizing editor_stack
    let _popout = engine.popout_stack(&terminal_stack).unwrap();
    assert!(engine.toggle_maximize(&editor_stack));

    // 1. Dropping onto a hidden background stack (sidebar_stack) must be rejected
    for edge in [
        DropEdge::TabInsert { index: 0 },
        DropEdge::Center,
        DropEdge::Left,
    ] {
        let res = engine.execute_drop(
            DragPayload::ExistingTab {
                component_id: first_tab.clone(),
                source_stack_id: editor_stack.clone(),
            },
            DropTarget::Stack {
                stack_id: sidebar_stack.clone(),
                edge,
            },
        );
        assert_eq!(res, None, "expected hidden background stack drop to be rejected");
    }

    // 2. Body splits / center drops on the maximized stack itself must be rejected
    for edge in [
        DropEdge::Center,
        DropEdge::Left,
        DropEdge::Right,
        DropEdge::Top,
        DropEdge::Bottom,
    ] {
        let res = engine.execute_drop(
            DragPayload::ExistingTab {
                component_id: first_tab.clone(),
                source_stack_id: editor_stack.clone(),
            },
            DropTarget::Stack {
                stack_id: editor_stack.clone(),
                edge,
            },
        );
        assert_eq!(res, None, "expected body drop on maximized stack to be rejected");
    }

    // 3. Reordering within the maximized stack's header (TabInsert) must succeed
    let reordered = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: first_tab.clone(),
            source_stack_id: editor_stack.clone(),
        },
        DropTarget::Stack {
            stack_id: editor_stack.clone(),
            edge: DropEdge::TabInsert { index: 2 },
        },
    );
    assert_eq!(reordered, Some(first_tab.clone()));
    assert_eq!(
        &engine.node(&editor_stack).unwrap().children[..2],
        &[second_tab.clone(), first_tab.clone()]
    );

    // 4. Dragging a tab from the maximized stack into another (popout) window must succeed
    let moved_to_popout = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: first_tab.clone(),
            source_stack_id: editor_stack.clone(),
        },
        DropTarget::Stack {
            stack_id: terminal_stack.clone(),
            edge: DropEdge::Center,
        },
    );
    assert_eq!(moved_to_popout, Some(first_tab.clone()));
    assert!(engine.node(&terminal_stack).unwrap().children.contains(&first_tab));
}

#[test]
fn stack_disable_split_blocks_all_splits_and_allows_tab_docking() {
    let config = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![ItemConfig::component("sidebar", "Left")])
            .with_disable_split(true),
        ItemConfig::stack(vec![ItemConfig::component("editor", "Editor")]),
    ]));
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(config).unwrap();

    let stacks = engine.get_all_stacks();
    let left_id = stacks[0].clone();
    let right_id = stacks[1].clone();
    let editor_comp = engine.node(&right_id).unwrap().children[0].clone();

    for edge in [DropEdge::Top, DropEdge::Bottom, DropEdge::Left, DropEdge::Right] {
        let res = engine.execute_drop(
            DragPayload::ExistingTab {
                component_id: editor_comp.clone(),
                source_stack_id: right_id.clone(),
            },
            DropTarget::Stack {
                stack_id: left_id.clone(),
                edge,
            },
        );
        assert!(res.is_none(), "expected split edge {edge:?} to be blocked");
    }

    // Center drop into left stack is still allowed
    let docked = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: editor_comp.clone(),
            source_stack_id: right_id.clone(),
        },
        DropTarget::Stack {
            stack_id: left_id.clone(),
            edge: DropEdge::Center,
        },
    );
    assert_eq!(docked, Some(editor_comp));
    assert_eq!(engine.node(&left_id).unwrap().children.len(), 2);
}

#[test]
fn stack_disabled_split_directions_only_blocks_listed_edges() {
    let config = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![ItemConfig::component("a", "A")])
            .with_disabled_split_directions([SplitDirection::Left, SplitDirection::Right]),
        ItemConfig::stack(vec![ItemConfig::component("b", "B")]),
    ]));
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(config).unwrap();

    let stacks = engine.get_all_stacks();
    let target_id = stacks[0].clone();
    let src_id = stacks[1].clone();
    let comp_b = engine.node(&src_id).unwrap().children[0].clone();

    assert!(engine
        .execute_drop(
            DragPayload::ExistingTab {
                component_id: comp_b.clone(),
                source_stack_id: src_id.clone(),
            },
            DropTarget::Stack {
                stack_id: target_id.clone(),
                edge: DropEdge::Left,
            },
        )
        .is_none());
    assert!(engine
        .execute_drop(
            DragPayload::ExistingTab {
                component_id: comp_b.clone(),
                source_stack_id: src_id.clone(),
            },
            DropTarget::Stack {
                stack_id: target_id.clone(),
                edge: DropEdge::Right,
            },
        )
        .is_none());

    // Unlisted Bottom split succeeds
    let moved = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: comp_b.clone(),
            source_stack_id: src_id,
        },
        DropTarget::Stack {
            stack_id: target_id,
            edge: DropEdge::Bottom,
        },
    );
    assert_eq!(moved, Some(comp_b));
}

#[test]
fn stack_disable_tab_drop_blocks_external_and_cross_stack_but_allows_reorder() {
    let config = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![
            ItemConfig::component("tool", "Tool A"),
            ItemConfig::component("tool", "Tool B"),
        ])
        .with_disable_tab_drop(true),
        ItemConfig::stack(vec![ItemConfig::component("editor", "Editor")]),
    ]));
    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(config).unwrap();

    let stacks = engine.get_all_stacks();
    let locked_id = stacks[0].clone();
    let editor_id = stacks[1].clone();
    let tool_a = engine.node(&locked_id).unwrap().children[0].clone();
    let tool_b = engine.node(&locked_id).unwrap().children[1].clone();
    let editor_comp = engine.node(&editor_id).unwrap().children[0].clone();

    // Cross-stack Center and TabInsert are rejected
    assert!(engine
        .execute_drop(
            DragPayload::ExistingTab {
                component_id: editor_comp.clone(),
                source_stack_id: editor_id.clone(),
            },
            DropTarget::Stack {
                stack_id: locked_id.clone(),
                edge: DropEdge::Center,
            },
        )
        .is_none());
    assert!(engine
        .execute_drop(
            DragPayload::ExistingTab {
                component_id: editor_comp,
                source_stack_id: editor_id,
            },
            DropTarget::Stack {
                stack_id: locked_id.clone(),
                edge: DropEdge::TabInsert { index: 0 },
            },
        )
        .is_none());

    // External drop is rejected
    assert!(engine
        .execute_drop(
            DragPayload::ExternalConfig(ItemConfig::component("ext", "Ext")),
            DropTarget::Stack {
                stack_id: locked_id.clone(),
                edge: DropEdge::Center,
            },
        )
        .is_none());

    // Same-stack TabInsert reorder is allowed
    let reordered = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: tool_a.clone(),
            source_stack_id: locked_id.clone(),
        },
        DropTarget::Stack {
            stack_id: locked_id.clone(),
            edge: DropEdge::TabInsert { index: 2 },
        },
    );
    assert_eq!(reordered, Some(tool_a.clone()));
    assert_eq!(engine.node(&locked_id).unwrap().children, vec![tool_b, tool_a]);
}

#[test]
fn stack_policy_fields_roundtrip_and_omit_defaults() {
    let config = LayoutConfig::from_root(ItemConfig::row(vec![
        ItemConfig::stack(vec![ItemConfig::component("a", "A")]),
        ItemConfig::stack(vec![ItemConfig::component("b", "B")])
            .with_disable_split(true)
            .with_disabled_split_directions([SplitDirection::Left, SplitDirection::Left, SplitDirection::Bottom])
            .with_disable_tab_drop(true),
    ]));
    let json = serde_json::to_string(&config).unwrap();
    assert!(json.contains("\"disableSplit\":true"));
    assert!(json.contains("\"disabledSplitDirections\":[\"left\",\"bottom\"]"));
    assert!(json.contains("\"disableTabDrop\":true"));
    // First stack defaults are omitted
    let parsed_val: serde_json::Value = serde_json::from_str(&json).unwrap();
    let first_stack = &parsed_val["content"][0]["content"][0];
    assert!(first_stack.get("disableSplit").is_none());
    assert!(first_stack.get("disabledSplitDirections").is_none());
    assert!(first_stack.get("disableTabDrop").is_none());

    let mut engine = LayoutEngine::new(LayoutSettings::default());
    engine.load_layout(config).unwrap();
    let roundtripped = engine.to_config();
    let second = &roundtripped.content[0].content[1];
    assert!(second.disable_split);
    assert_eq!(
        second.disabled_split_directions,
        vec![SplitDirection::Left, SplitDirection::Bottom]
    );
    assert!(second.disable_tab_drop);
}




