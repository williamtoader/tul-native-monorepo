//! Regression tests for resize / reconfiguration glitches.
//!
//! Each test reproduces a concrete defect found during review. They model the exact
//! parameters `tul-gpui` feeds into the engine (measured pixel sizes, sibling weights),
//! so a failure here corresponds to a visible jump, drift, or layout breakage on screen.

use tul_core::engine::{DragPayload, LayoutEngine, SplitterResizeParams};
use tul_core::events::LayoutEvent;
use tul_core::geometry::{DropEdge, DropTarget};
use tul_core::node::NodeKind;
use tul_core::types::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, NodeId, SizeSpec, TabPosition,
};

const EPS: f64 = 1e-6;

fn weight_of(engine: &LayoutEngine, id: &NodeId) -> f64 {
    match engine.node(id).and_then(|n| n.size) {
        Some(SizeSpec::Weight(w)) => w,
        other => panic!("expected weight size for {id}, got {other:?}"),
    }
}

fn children_of(engine: &LayoutEngine, id: &NodeId) -> Vec<NodeId> {
    engine.node(id).expect("node exists").children.clone()
}

fn root_id(engine: &LayoutEngine) -> NodeId {
    engine.root().expect("layout has a root").clone()
}

fn stack(title: &str) -> ItemConfig {
    ItemConfig::stack(vec![ItemConfig::component("generic", title)])
}

fn ide_like_row() -> LayoutConfig {
    // Mirrors the demo IDE preset: fixed-width sidebar, flexible centre, minimized right dock.
    LayoutConfig::from_root(ItemConfig::row(vec![
        stack("Sidebar")
            .with_size(SizeSpec::Px(300.0))
            .with_min_width(DimensionConstraint::Px(300.0))
            .with_tab_position(TabPosition::Left),
        ItemConfig::column(vec![
            stack("Editor").with_size(SizeSpec::Weight(70.0)),
            stack("Terminal").with_size(SizeSpec::Weight(30.0)),
        ])
        .with_size(SizeSpec::Weight(80.0)),
        stack("Assistant")
            .with_size(SizeSpec::Weight(20.0))
            .with_minimized(true),
    ]))
}

// ---------------------------------------------------------------------------
// Splitter drag
// ---------------------------------------------------------------------------

/// Dragging the splitter between a fixed (px) item and a flexible (weight) item must only
/// change the fixed item. Converting the flexible neighbour to px leaves the container with
/// no flexible child, so subsequent *window* resizes leave gaps / overflow.
#[test]
fn splitter_drag_between_px_and_weight_keeps_weight_sibling_flexible() {
    let mut engine = LayoutEngine::default();
    engine.load_layout(ide_like_row()).unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);
    let (sidebar, centre) = (kids[0].clone(), kids[1].clone());

    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root.clone(),
        prev_id: sidebar.clone(),
        next_id: centre.clone(),
        start_prev_size: SizeSpec::Px(300.0),
        start_next_size: SizeSpec::Weight(80.0),
        diff_px: 100.0,
        container_px: 1400.0,
        prev_actual_px: 300.0,
        next_actual_px: 1060.0,
        sibling_fixed_px: 300.0,
        sibling_total_weight: 100.0,
    }));

    assert_eq!(engine.node(&sidebar).unwrap().size, Some(SizeSpec::Px(400.0)));
    assert_eq!(
        engine.node(&centre).unwrap().size,
        Some(SizeSpec::Weight(80.0)),
        "flexible neighbour must stay flexible so window resizes keep filling the row"
    );
}

/// Two fixed-size neighbours must trade pixels: their combined extent is conserved and
/// neither may exceed `combined - other_min`. Previously the growing side was unbounded.
#[test]
fn splitter_drag_between_two_px_items_conserves_combined_extent() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A").with_size(SizeSpec::Px(200.0)),
            stack("B").with_size(SizeSpec::Px(200.0)),
            stack("C").with_size(SizeSpec::Weight(100.0)),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Px(200.0),
        start_next_size: SizeSpec::Px(200.0),
        diff_px: 500.0,
        container_px: 1000.0,
        prev_actual_px: 200.0,
        next_actual_px: 200.0,
        sibling_fixed_px: 400.0,
        sibling_total_weight: 100.0,
    }));

    // Default minimum is 40px, so A can grow to at most 400 - 40.
    assert_eq!(engine.node(&kids[0]).unwrap().size, Some(SizeSpec::Px(360.0)));
    assert_eq!(engine.node(&kids[1]).unwrap().size, Some(SizeSpec::Px(40.0)));
}

/// The splitter must follow the cursor 1:1. `tul-gpui` reports `sibling_total_weight`
/// including minimized siblings (which render as a thin strip), so deriving px-per-weight
/// from the container overshoots. The two measured neighbours are the ground truth.
#[test]
fn splitter_drag_tracks_cursor_when_weighted_sibling_is_minimized() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A").with_size(SizeSpec::Weight(40.0)),
            stack("B").with_size(SizeSpec::Weight(40.0)),
            stack("C").with_size(SizeSpec::Weight(20.0)).with_minimized(true),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    // 1000px row, C collapsed to a 20px strip, A and B share the remaining 980px.
    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Weight(40.0),
        start_next_size: SizeSpec::Weight(40.0),
        diff_px: 100.0,
        container_px: 1000.0,
        prev_actual_px: 490.0,
        next_actual_px: 490.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));

    let wa = weight_of(&engine, &kids[0]);
    let wb = weight_of(&engine, &kids[1]);
    let rendered_a_px = wa / (wa + wb) * 980.0;
    assert!(
        (rendered_a_px - 590.0).abs() < 0.5,
        "A should be rendered at 590px after a 100px drag, got {rendered_a_px:.2}px"
    );
    assert!((wa + wb - 80.0).abs() < EPS, "pair weight must be conserved");
}

/// Splitter drags inside a container whose children were declared without `size`
/// must not collapse the untouched siblings.
#[test]
fn splitter_drag_in_unsized_container_does_not_collapse_other_siblings() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A"),
            stack("B"),
            stack("C"),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    // Exactly how tul-gpui derives the start sizes.
    let start = |id: &NodeId| engine.node(id).unwrap().size.unwrap_or(SizeSpec::Weight(50.0));
    let (sp, sn) = (start(&kids[0]), start(&kids[1]));
    let c_before = engine.node(&kids[2]).unwrap().size;

    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: sp,
        start_next_size: sn,
        diff_px: 50.0,
        container_px: 900.0,
        prev_actual_px: 300.0,
        next_actual_px: 300.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 150.0,
    }));

    let wa = weight_of(&engine, &kids[0]);
    let wb = weight_of(&engine, &kids[1]);
    let wc = weight_of(&engine, &kids[2]);
    assert_eq!(engine.node(&kids[2]).unwrap().size, c_before, "C must be untouched");
    // C must keep rendering at ~1/3 of the row: its share of total weight is unchanged.
    assert!((wc / (wa + wb + wc) - 1.0 / 3.0).abs() < 1e-3);
}

// ---------------------------------------------------------------------------
// Splitter reset
// ---------------------------------------------------------------------------

/// Double-click reset must split the pair's own space evenly without resizing other siblings.
#[test]
fn reset_splitter_preserves_weights_of_uninvolved_siblings() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A").with_size(SizeSpec::Weight(30.0)),
            stack("B").with_size(SizeSpec::Weight(20.0)),
            stack("C").with_size(SizeSpec::Weight(50.0)),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    assert!(engine.reset_splitter(&root, &kids[0], &kids[1]));

    assert!((weight_of(&engine, &kids[0]) - 25.0).abs() < EPS);
    assert!((weight_of(&engine, &kids[1]) - 25.0).abs() < EPS);
    assert!((weight_of(&engine, &kids[2]) - 50.0).abs() < EPS);
}

// ---------------------------------------------------------------------------
// Sizing normalisation
// ---------------------------------------------------------------------------

/// Children declared without `size` must get explicit weights so the renderer and the
/// splitter math agree (renderer used `flex: 1` while splitter assumed weight 50).
#[test]
fn unsized_container_children_receive_explicit_weights() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A"),
            stack("B"),
            stack("C"),
        ])))
        .unwrap();
    let root = root_id(&engine);
    for kid in children_of(&engine, &root) {
        assert!((weight_of(&engine, &kid) - 100.0 / 3.0).abs() < 1e-6);
    }

    // Unsized children share whatever explicit weights leave over.
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::column(vec![
            stack("Top").with_size(SizeSpec::Weight(70.0)),
            stack("Bottom"),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);
    assert!((weight_of(&engine, &kids[0]) - 70.0).abs() < EPS);
    assert!((weight_of(&engine, &kids[1]) - 30.0).abs() < EPS);
}

// ---------------------------------------------------------------------------
// Maximize / restore
// ---------------------------------------------------------------------------

/// Leaving maximize mode re-reveals every other stack (possibly at a new window size),
/// so their active components must receive a `Resize`.
#[test]
fn restoring_from_maximize_emits_resize_for_previously_hidden_stacks() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("One"),
            stack("Two"),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let other_comp = children_of(&engine, &stacks[1])[0].clone();

    engine.toggle_maximize(&stacks[0]);
    engine.drain_events();
    engine.toggle_maximize(&stacks[0]);

    let events = engine.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, LayoutEvent::Resize { component_id } if component_id == &other_comp)),
        "hidden stack's component must be told to resize on restore, got {events:?}"
    );
}

/// Restoring a popout that was maximized before popping out must not produce a second
/// maximized stack when the user has since maximized another one.
#[test]
fn restoring_maximized_popout_keeps_maximize_exclusive() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("One"),
            stack("Two"),
            stack("Three"),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let (s1, s2) = (stacks[0].clone(), stacks[1].clone());

    engine.toggle_maximize(&s2);
    let record = engine.popout_stack(&s2).unwrap();
    engine.toggle_maximize(&s1);
    assert!(engine.restore_popout(&record.popout_id, false));

    let maximized: Vec<NodeId> = engine
        .get_all_stacks()
        .into_iter()
        .filter(|id| engine.node(id).unwrap().is_maximized())
        .collect();
    assert_eq!(maximized, vec![s1], "only the user's current maximize may remain");
}

// ---------------------------------------------------------------------------
// Drag & drop validation
// ---------------------------------------------------------------------------

/// A stale drop preview (target stack no longer exists) must be rejected. Previously the
/// tab was detached from its stack and attached to a non-existent parent: it vanished.
#[test]
fn drop_onto_missing_target_stack_is_rejected_without_losing_the_tab() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "A"),
                ItemConfig::component("generic", "B"),
            ]),
            stack("C"),
        ])))
        .unwrap();
    let s1 = engine.get_all_stacks()[0].clone();
    let before = children_of(&engine, &s1);

    let res = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: before[0].clone(),
            source_stack_id: s1.clone(),
        },
        DropTarget::Stack {
            stack_id: NodeId::from("ghost-stack"),
            edge: DropEdge::Center,
        },
    );

    assert_eq!(res, None);
    assert_eq!(children_of(&engine, &s1), before);
    assert_eq!(engine.node(&before[0]).unwrap().parent.as_ref(), Some(&s1));
}

/// A payload whose `source_stack_id` no longer owns the component must be rejected,
/// otherwise the component ends up referenced by two stacks.
#[test]
fn drop_with_stale_source_stack_is_rejected() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "A"),
                ItemConfig::component("generic", "B"),
            ]),
            stack("C"),
            stack("D"),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let a = children_of(&engine, &stacks[0])[0].clone();

    let res = engine.execute_drop(
        DragPayload::ExistingTab {
            component_id: a.clone(),
            source_stack_id: stacks[1].clone(), // wrong owner
        },
        DropTarget::Stack {
            stack_id: stacks[2].clone(),
            edge: DropEdge::Center,
        },
    );

    assert_eq!(res, None);
    assert!(children_of(&engine, &stacks[0]).contains(&a));
    assert!(!children_of(&engine, &stacks[2]).contains(&a));
}

// ---------------------------------------------------------------------------
// Layout loading (user-edited JSON)
// ---------------------------------------------------------------------------

/// A component placed directly in a row/column (or as root) has no stack chrome and
/// renders as an empty, unsized div. It must be wrapped in a stack like GoldenLayout does.
#[test]
fn bare_components_are_wrapped_in_stacks() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::component("generic", "Bare"),
            stack("Stacked"),
        ])))
        .unwrap();
    let root = root_id(&engine);
    assert_eq!(engine.get_all_stacks().len(), 2);
    for kid in children_of(&engine, &root) {
        assert!(matches!(engine.node(&kid).unwrap().kind, NodeKind::Stack(_)));
    }

    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::component("generic", "Root")))
        .unwrap();
    let root = root_id(&engine);
    assert!(
        !matches!(engine.node(&root).unwrap().kind, NodeKind::Component(_)),
        "a component must never be the layout root"
    );
    assert_eq!(engine.get_all_stacks().len(), 1);
}

/// Structurally invalid layouts must be rejected *before* the current layout is torn down.
#[test]
fn invalid_layout_is_rejected_atomically() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A"),
            stack("B"),
        ])))
        .unwrap();
    let root_before = root_id(&engine);
    let stacks_before = engine.get_all_stacks();
    engine.drain_events();

    // A stack may only contain components.
    let invalid = LayoutConfig::from_root(ItemConfig::stack(vec![ItemConfig::row(vec![stack(
        "Nested",
    )])]));
    assert!(engine.load_layout(invalid).is_err());

    assert_eq!(engine.root(), Some(&root_before));
    assert_eq!(engine.get_all_stacks(), stacks_before);
    assert!(
        !engine
            .drain_events()
            .iter()
            .any(|e| matches!(e, LayoutEvent::Destroy { .. })),
        "a rejected layout must not tear down live components"
    );
}

#[test]
fn splitter_drag_weight_left_px_right_and_percent_weight_keep_weight_flexible() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Tools").with_size(SizeSpec::Px(56.0)),
            stack("Canvas").with_size(SizeSpec::Weight(70.0)),
            stack("Inspector").with_size(SizeSpec::Px(296.0)),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    // Drag between Weight(Canvas) and Px(Inspector): dragging right (+50) shrinks Inspector by 50px.
    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root.clone(),
        prev_id: kids[1].clone(),
        next_id: kids[2].clone(),
        start_prev_size: SizeSpec::Weight(100.0),
        start_next_size: SizeSpec::Px(296.0),
        diff_px: 50.0,
        container_px: 1200.0,
        prev_actual_px: 840.0,
        next_actual_px: 296.0,
        sibling_fixed_px: 352.0,
        sibling_total_weight: 100.0,
    }));
    assert_eq!(engine.node(&kids[1]).unwrap().size, Some(SizeSpec::Weight(100.0)));
    assert_eq!(engine.node(&kids[2]).unwrap().size, Some(SizeSpec::Px(246.0)));

    // Percent + Weight keeps the Weight neighbour flexible as well.
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Left").with_size(SizeSpec::Percent(30.0)),
            stack("Right").with_size(SizeSpec::Weight(100.0)),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Percent(30.0),
        start_next_size: SizeSpec::Weight(100.0),
        diff_px: 100.0,
        container_px: 1000.0,
        prev_actual_px: 300.0,
        next_actual_px: 700.0,
        sibling_fixed_px: 300.0,
        sibling_total_weight: 100.0,
    }));
    assert_eq!(engine.node(&kids[0]).unwrap().size, Some(SizeSpec::Percent(40.0)));
    assert_eq!(engine.node(&kids[1]).unwrap().size, Some(SizeSpec::Weight(100.0)));
}

#[test]
fn splitter_drag_and_reset_reject_invalid_targets_and_nan() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A"),
            stack("B"),
            stack("C"),
        ])))
        .unwrap();
    let root = root_id(&engine);
    let kids = children_of(&engine, &root);

    // Non-adjacent siblings (A and C)
    assert!(!engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root.clone(),
        prev_id: kids[0].clone(),
        next_id: kids[2].clone(),
        start_prev_size: SizeSpec::Weight(33.33),
        start_next_size: SizeSpec::Weight(33.33),
        diff_px: 20.0,
        container_px: 900.0,
        prev_actual_px: 300.0,
        next_actual_px: 300.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));
    assert!(!engine.reset_splitter(&root, &kids[0], &kids[2]));

    // Non-container parent (passing a stack as parent)
    assert!(!engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: kids[0].clone(),
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Weight(50.0),
        start_next_size: SizeSpec::Weight(50.0),
        diff_px: 20.0,
        container_px: 900.0,
        prev_actual_px: 300.0,
        next_actual_px: 300.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));

    // NaN / negative container_px
    assert!(!engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root.clone(),
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Weight(33.33),
        start_next_size: SizeSpec::Weight(33.33),
        diff_px: f64::NAN,
        container_px: 900.0,
        prev_actual_px: 300.0,
        next_actual_px: 300.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));
    assert!(!engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: kids[0].clone(),
        next_id: kids[1].clone(),
        start_prev_size: SizeSpec::Weight(33.33),
        start_next_size: SizeSpec::Weight(33.33),
        diff_px: 10.0,
        container_px: -10.0,
        prev_actual_px: 300.0,
        next_actual_px: 300.0,
        sibling_fixed_px: 0.0,
        sibling_total_weight: 100.0,
    }));
}

#[test]
fn set_active_tab_on_minimized_root_stack_syncs_active_and_focused() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "Tab 0"),
                ItemConfig::component("generic", "Tab 1"),
            ])
            .with_minimized(true),
        ))
        .unwrap();
    let root_stack = root_id(&engine);
    let tabs = children_of(&engine, &root_stack);
    engine.drain_events();

    assert!(engine.set_active_tab(&root_stack, 1));
    assert!(!engine.node(&root_stack).unwrap().is_minimized());
    let c0 = engine.node(&tabs[0]).unwrap().as_component().unwrap();
    let c1 = engine.node(&tabs[1]).unwrap().as_component().unwrap();
    assert!(!c0.is_active && !c0.is_focused);
    assert!(c1.is_active && c1.is_focused);

    let events = engine.drain_events();
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::Init { component_id } if component_id == &tabs[1])));
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::Active { component_id } if component_id == &tabs[1])));
    assert!(events.iter().any(|e| matches!(e, LayoutEvent::Focus { component_id } if component_id == &tabs[1])));
}

#[test]
fn restore_popout_skips_popped_out_sibling_and_clears_active_on_close() {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("A"),
            stack("B"),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let (s_a, s_b) = (stacks[0].clone(), stacks[1].clone());

    // Pop out A, then pop out B (which collapses/empties the root row!).
    let pop_a = engine.popout_stack(&s_a).unwrap();
    let pop_b = engine.popout_stack(&s_b).unwrap();
    assert!(engine.root().is_none());

    // Popped-out stacks refuse minimize and maximize toggles.
    assert!(!engine.toggle_minimize(&s_a));
    assert!(!engine.toggle_maximize(&s_a));

    // Restoring A when its original sibling B is also popped out must fall back to Priority 3
    // cleanly without touching popped-out B.
    assert!(engine.restore_popout(&pop_a.popout_id, false));
    assert!(engine.node(&s_b).unwrap().as_stack().unwrap().is_popout_child);
    engine.check_invariants().unwrap();

    // Make B active_stack then close B without reintegration -> active_stack must not dangle.
    engine.set_active_stack(Some(s_b.clone()));
    assert!(engine.restore_popout(&pop_b.popout_id, true));
    assert_ne!(engine.active_stack(), Some(&s_b));
    engine.check_invariants().unwrap();
}

#[test]
fn execute_drop_rejects_empty_root_when_populated_and_non_component_external() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(stack("Existing")))
        .unwrap();
    let s = engine.get_all_stacks()[0].clone();

    assert_eq!(
        engine.execute_drop(
            DragPayload::ExternalConfig(ItemConfig::component("generic", "New")),
            DropTarget::EmptyRoot,
        ),
        None
    );

    assert_eq!(
        engine.execute_drop(
            DragPayload::ExternalConfig(ItemConfig::row(vec![stack("Bad")])),
            DropTarget::Stack {
                stack_id: s,
                edge: DropEdge::Center,
            },
        ),
        None
    );
    engine.check_invariants().unwrap();
}

#[test]
fn load_layout_resolves_conflicting_and_duplicate_maximize_flags() {
    let mut engine = LayoutEngine::default();
    let mut s1 = stack("One").with_minimized(true);
    s1.is_maximized = true;
    let mut s2 = stack("Two");
    s2.is_maximized = true;

    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![s1, s2])))
        .unwrap();

    let stacks = engine.get_all_stacks();
    let n1 = engine.node(&stacks[0]).unwrap();
    let n2 = engine.node(&stacks[1]).unwrap();
    assert!(n1.is_maximized() && !n1.is_minimized());
    assert!(!n2.is_maximized());
    engine.check_invariants().unwrap();
}

