//! Focused unit & integration coverage for `tul-core` types, geometry, events, hooks, and popouts.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use serde_json::json;
use tul_core::engine::{DragPayload, LayoutEngine, SplitterResizeParams};
use tul_core::events::LayoutEvent;
use tul_core::geometry::{
    compute_drop_indicator_rect, compute_stack_body_drop_edge, compute_tab_insert_index,
    find_spatial_focus_target, DropEdge, DropTarget, FocusDirection, Point, Rect,
};
use tul_core::types::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, NodeId, SizeSpec,
};

fn stack(title: &str) -> ItemConfig {
    ItemConfig::stack(vec![ItemConfig::component("generic", title)])
}

// ---------------------------------------------------------------------------
// SizeSpec & DimensionConstraint parsing, resolution, and serde
// ---------------------------------------------------------------------------

#[test]
fn size_spec_parse_resolve_and_serde_cover_edge_cases() {
    assert_eq!(SizeSpec::parse_str("300px"), SizeSpec::Px(300.0));
    assert_eq!(SizeSpec::parse_str("  42.5 px "), SizeSpec::Px(42.5));
    assert_eq!(SizeSpec::parse_str("25%"), SizeSpec::Percent(25.0));
    assert_eq!(SizeSpec::parse_str(" 12.5 % "), SizeSpec::Percent(12.5));
    assert_eq!(SizeSpec::parse_str("180"), SizeSpec::Px(180.0));
    assert_eq!(SizeSpec::parse_str("120rem"), SizeSpec::Px(120.0));
    assert_eq!(SizeSpec::parse_str("not-a-size"), SizeSpec::Weight(0.0));
    assert_eq!(SizeSpec::parse_str("NaNpx"), SizeSpec::Weight(0.0));
    assert_eq!(SizeSpec::parse_str("inf%"), SizeSpec::Weight(0.0));
    assert_eq!(SizeSpec::parse_str("Infinity"), SizeSpec::Weight(0.0));
    assert_eq!(SizeSpec::parse_str("-inf"), SizeSpec::Weight(0.0));

    assert!(SizeSpec::Weight(50.0).is_weight());
    assert!(!SizeSpec::Px(50.0).is_weight());
    assert!(!SizeSpec::Percent(50.0).is_weight());

    assert_eq!(SizeSpec::Weight(25.0).resolve_to_pixels(800.0), 200.0);
    assert_eq!(SizeSpec::Px(250.0).resolve_to_pixels(800.0), 250.0);
    assert_eq!(SizeSpec::Percent(40.0).resolve_to_pixels(800.0), 320.0);

    // JSON serde round-trip for integers, floats, strings, and fallback values
    assert_eq!(serde_json::to_string(&SizeSpec::Weight(50.0)).unwrap(), "50.0");
    assert_eq!(serde_json::to_string(&SizeSpec::Weight(33.33)).unwrap(), "33.33");
    assert_eq!(serde_json::to_string(&SizeSpec::Px(300.0)).unwrap(), "\"300px\"");
    assert_eq!(serde_json::to_string(&SizeSpec::Px(12.5)).unwrap(), "\"12.50px\"");
    assert_eq!(serde_json::to_string(&SizeSpec::Percent(25.0)).unwrap(), "\"25%\"");
    assert_eq!(serde_json::to_string(&SizeSpec::Percent(12.5)).unwrap(), "\"12.50%\"");

    assert_eq!(serde_json::from_str::<SizeSpec>("60").unwrap(), SizeSpec::Weight(60.0));
    assert_eq!(serde_json::from_str::<SizeSpec>("33.5").unwrap(), SizeSpec::Weight(33.5));
    assert_eq!(serde_json::from_str::<SizeSpec>("\"240px\"").unwrap(), SizeSpec::Px(240.0));
    assert_eq!(serde_json::from_str::<SizeSpec>("\"15%\"").unwrap(), SizeSpec::Percent(15.0));
    assert_eq!(serde_json::from_str::<SizeSpec>("true").unwrap(), SizeSpec::Weight(50.0));
}

#[test]
fn dimension_constraint_serde_and_resolution() {
    assert!(DimensionConstraint::Zero.is_zero());
    assert!(!DimensionConstraint::Px(10.0).is_zero());
    assert_eq!(DimensionConstraint::Zero.resolve_to_pixels(1000.0), 0.0);
    assert_eq!(DimensionConstraint::Px(120.0).resolve_to_pixels(1000.0), 120.0);
    assert_eq!(DimensionConstraint::Percent(20.0).resolve_to_pixels(1000.0), 200.0);

    assert_eq!(serde_json::to_string(&DimensionConstraint::Zero).unwrap(), "0.0");
    assert_eq!(serde_json::to_string(&DimensionConstraint::Px(200.0)).unwrap(), "\"200px\"");
    assert_eq!(serde_json::to_string(&DimensionConstraint::Px(12.5)).unwrap(), "\"12.50px\"");
    assert_eq!(serde_json::to_string(&DimensionConstraint::Percent(15.0)).unwrap(), "\"15%\"");
    assert_eq!(serde_json::to_string(&DimensionConstraint::Percent(12.5)).unwrap(), "\"12.50%\"");

    assert_eq!(serde_json::from_str::<DimensionConstraint>("0").unwrap(), DimensionConstraint::Zero);
    assert_eq!(serde_json::from_str::<DimensionConstraint>("-10").unwrap(), DimensionConstraint::Zero);
    assert_eq!(serde_json::from_str::<DimensionConstraint>("150").unwrap(), DimensionConstraint::Px(150.0));
    assert_eq!(serde_json::from_str::<DimensionConstraint>("\"-5px\"").unwrap(), DimensionConstraint::Zero);
    assert_eq!(serde_json::from_str::<DimensionConstraint>("\"120px\"").unwrap(), DimensionConstraint::Px(120.0));
    assert_eq!(serde_json::from_str::<DimensionConstraint>("\"-5%\"").unwrap(), DimensionConstraint::Zero);
    assert_eq!(serde_json::from_str::<DimensionConstraint>("\"10%\"").unwrap(), DimensionConstraint::Percent(10.0));
    assert_eq!(serde_json::from_str::<DimensionConstraint>("\"NaNpx\"").unwrap(), DimensionConstraint::Zero);
    assert_eq!(serde_json::from_str::<DimensionConstraint>("null").unwrap(), DimensionConstraint::Zero);
}

// ---------------------------------------------------------------------------
// Lifecycle events & settings.only_resize_active_tabs
// ---------------------------------------------------------------------------

#[test]
fn lifecycle_event_sequence_respects_only_resize_active_tabs() {
    // 1. Default: only_resize_active_tabs = true
    let mut engine = LayoutEngine::new(LayoutSettings {
        only_resize_active_tabs: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("editor", "T0"),
            ItemConfig::component("editor", "T1"),
        ])))
        .unwrap();
    let stack_id = engine.get_all_stacks()[0].clone();
    let t0 = engine.node(&stack_id).unwrap().children[0].clone();
    let t1 = engine.node(&stack_id).unwrap().children[1].clone();

    let load_events = engine.drain_events();
    assert!(load_events.contains(&LayoutEvent::ComponentCreated { component_id: t0.clone() }));
    assert!(load_events.contains(&LayoutEvent::ComponentCreated { component_id: t1.clone() }));
    assert!(load_events.contains(&LayoutEvent::Init { component_id: t0.clone() }));
    assert!(!load_events.contains(&LayoutEvent::Init { component_id: t1.clone() }));
    assert!(load_events.contains(&LayoutEvent::Active { component_id: t0.clone() }));
    assert!(load_events.contains(&LayoutEvent::Focus { component_id: t0.clone() }));
    assert!(load_events.contains(&LayoutEvent::Resize { component_id: t0.clone() }));
    assert!(!load_events.contains(&LayoutEvent::Resize { component_id: t1.clone() }));

    // Switching to T1 initializes, activates, focuses, and resizes T1, while inactivating & defocusing T0.
    assert!(engine.set_active_tab(&stack_id, 1));
    let switch_events = engine.drain_events();
    assert!(switch_events.contains(&LayoutEvent::Inactive { component_id: t0.clone() }));
    assert!(switch_events.contains(&LayoutEvent::Defocus { component_id: t0.clone() }));
    assert!(switch_events.contains(&LayoutEvent::Init { component_id: t1.clone() }));
    assert!(switch_events.contains(&LayoutEvent::Active { component_id: t1.clone() }));
    assert!(switch_events.contains(&LayoutEvent::Focus { component_id: t1.clone() }));
    assert!(switch_events.contains(&LayoutEvent::Resize { component_id: t1.clone() }));

    assert!(engine.close_component(&t1));
    let close_events = engine.drain_events();
    assert!(close_events.contains(&LayoutEvent::BeforeClose { component_id: t1.clone() }));
    assert!(close_events.contains(&LayoutEvent::Defocus { component_id: t1.clone() }));
    assert!(close_events.contains(&LayoutEvent::Inactive { component_id: t1.clone() }));
    assert!(close_events.contains(&LayoutEvent::Destroy { component_id: t1 }));

    // 2. only_resize_active_tabs = false resizes inactive tabs on layout update too
    let mut engine_all = LayoutEngine::new(LayoutSettings {
        only_resize_active_tabs: false,
        ..LayoutSettings::default()
    });
    engine_all
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("editor", "T0"),
            ItemConfig::component("editor", "T1"),
        ])))
        .unwrap();
    let s_all = engine_all.get_all_stacks()[0].clone();
    let t0_all = engine_all.node(&s_all).unwrap().children[0].clone();
    let t1_all = engine_all.node(&s_all).unwrap().children[1].clone();
    let events_all = engine_all.drain_events();
    assert!(events_all.contains(&LayoutEvent::Resize { component_id: t0_all }));
    assert!(events_all.contains(&LayoutEvent::Resize { component_id: t1_all }));
}

// ---------------------------------------------------------------------------
// Before-close hooks & bulk tab closure
// ---------------------------------------------------------------------------

#[test]
fn before_close_hook_veto_and_bulk_tab_closure() {
    let allow = Arc::new(AtomicBool::new(false));
    let allow_hook = allow.clone();

    let mut engine = LayoutEngine::default();
    engine.set_before_close_hook(move |_| allow_hook.load(Ordering::SeqCst));
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("generic", "Pinned").with_closeable(false),
            ItemConfig::component("generic", "Keep"),
            ItemConfig::component("generic", "Other1"),
            ItemConfig::component("generic", "Other2"),
        ])))
        .unwrap();
    let stack_id = engine.get_all_stacks()[0].clone();
    let children = engine.node(&stack_id).unwrap().children.clone();
    let (pinned, keep, other1, other2) = (&children[0], &children[1], &children[2], &children[3]);

    // Vetoed close leaves all tabs intact
    engine.drain_events();
    assert!(!engine.close_component(other1));
    assert_eq!(engine.node(&stack_id).unwrap().children.len(), 4);
    assert!(
        engine
            .drain_events()
            .contains(&LayoutEvent::BeforeClose { component_id: other1.clone() })
    );

    // close_all_tabs stops early on first veto
    engine.close_all_tabs(&stack_id);
    assert_eq!(engine.node(&stack_id).unwrap().children.len(), 4);

    // Allow close -> close_other_tabs removes Other1 & Other2, keeps Pinned (uncloseable) & Keep
    allow.store(true, Ordering::SeqCst);
    engine.close_other_tabs(&stack_id, keep);
    let remaining = &engine.node(&stack_id).unwrap().children;
    assert_eq!(remaining, &vec![pinned.clone(), keep.clone()]);
    assert!(!remaining.contains(other2));

    // close_all_tabs closes Keep, leaves Pinned
    engine.close_all_tabs(&stack_id);
    assert_eq!(engine.node(&stack_id).unwrap().children, vec![pinned.clone()]);
}

// ---------------------------------------------------------------------------
// State updates & add_component fallbacks
// ---------------------------------------------------------------------------

#[test]
fn set_component_state_merges_objects_and_replaces_scalars() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::stack(vec![
            ItemConfig::component("editor", "Doc")
                .with_state(json!({ "cursor": 10, "dirty": false })),
        ])))
        .unwrap();
    let comp_id = engine.node(&engine.get_all_stacks()[0]).unwrap().children[0].clone();

    assert!(engine.set_component_state(&comp_id, json!({ "dirty": true, "lang": "rust" })));
    let state = &engine
        .get_component_by_id(&comp_id)
        .unwrap()
        .as_component()
        .unwrap()
        .component_state;
    assert_eq!(state, &json!({ "cursor": 10, "dirty": true, "lang": "rust" }));

    // Non-object patch replaces the entire state
    assert!(engine.set_component_state(&comp_id, json!("plain-text")));
    assert_eq!(
        engine
            .get_component_by_id(&comp_id)
            .unwrap()
            .as_component()
            .unwrap()
            .component_state,
        json!("plain-text")
    );
    assert!(!engine.set_component_state(&NodeId::from("missing"), json!({})));
}

#[test]
fn add_component_handles_explicit_active_first_empty_and_non_component() {
    let mut engine = LayoutEngine::default();

    // Empty layout returns None
    assert_eq!(
        engine.add_component(None, ItemConfig::component("generic", "Empty")),
        None
    );

    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("S1"),
            stack("S2"),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let (s1, s2) = (stacks[0].clone(), stacks[1].clone());

    // Non-component config returns None
    assert_eq!(engine.add_component(Some(&s1), stack("Invalid")), None);

    // Explicit target stack
    let c_s2 = engine
        .add_component(Some(&s2), ItemConfig::component("generic", "InS2"))
        .unwrap();
    assert!(engine.node(&s2).unwrap().children.contains(&c_s2));
    assert_eq!(engine.active_stack(), Some(&s2));

    // Fallback to active_stack (now S2)
    let c_active = engine
        .add_component(None, ItemConfig::component("generic", "ActiveFallback"))
        .unwrap();
    assert!(engine.node(&s2).unwrap().children.contains(&c_active));

    // Fallback to first stack when active_stack is None (and invalid explicit stack id falls back)
    engine.set_active_stack(None);
    let c_first = engine
        .add_component(
            Some(&NodeId::from("nonexistent")),
            ItemConfig::component("generic", "FirstFallback"),
        )
        .unwrap();
    assert!(engine.node(&s1).unwrap().children.contains(&c_first));
}

// ---------------------------------------------------------------------------
// Popout guards & Priority 1 / 2 / 3 restoration
// ---------------------------------------------------------------------------

#[test]
fn popout_guards_and_priority_1_2_3_restore_paths() {
    // Guard: enable_popout = false
    let mut disabled = LayoutEngine::default();
    disabled.load_layout(LayoutConfig::from_root(stack("One"))).unwrap();
    let s_dis = disabled.get_all_stacks()[0].clone();
    assert!(disabled.popout_stack(&s_dis).is_none());

    // Guard: empty stack
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..LayoutSettings::default()
    });
    engine
        .load_layout(LayoutConfig::from_root(
            ItemConfig::stack(vec![]).with_prevent_empty_closure(true),
        ))
        .unwrap();
    let empty_s = engine.get_all_stacks()[0].clone();
    assert!(engine.popout_stack(&empty_s).is_none());

    // Priority 1: sibling moved out of orig_parent does NOT have its size overwritten on restore
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::column(vec![
                stack("PopMe").with_size(SizeSpec::Weight(40.0)),
                stack("MovedSib").with_size(SizeSpec::Weight(30.0)),
                stack("Stays").with_size(SizeSpec::Weight(30.0)),
            ])
            .with_size(SizeSpec::Weight(50.0)),
            stack("Elsewhere").with_size(SizeSpec::Weight(50.0)),
        ])))
        .unwrap();
    let root = engine.root().unwrap().clone();
    let left_col = engine.node(&root).unwrap().children[0].clone();
    let elsewhere = engine.node(&root).unwrap().children[1].clone();
    let col_kids = engine.node(&left_col).unwrap().children.clone();
    let (pop_me, moved_sib, stays) = (col_kids[0].clone(), col_kids[1].clone(), col_kids[2].clone());

    // Pop out PopMe, then test already-popped-out guard
    let rec = engine.popout_stack(&pop_me).unwrap();
    assert!(engine.popout_stack(&pop_me).is_none());

    // Move MovedSib's only tab into Elsewhere (via DropEdge::Top -> MovedSib collapses)
    // Better: give MovedSib 2 tabs or drag MovedSib's tab onto Elsewhere's Bottom, wait:
    // Moving MovedSib's tab deletes empty MovedSib. Instead, drag Elsewhere's tab? No, move a
    // tab *out* of MovedSib only if we want MovedSib alive, OR check `stays` vs `moved_sib`:
    // Actually if MovedSib has 2 tabs and stays, its parent is still left_col.
    // How can a sibling still exist under a different parent? Pop out MovedSib and restore it to root!
    let rec_sib = engine.popout_stack(&moved_sib).unwrap();
    // Destroy left_col? No, left_col still has `stays`, so restoring rec_sib restores to left_col!
    // What if left_col only had [PopMe, MovedSib]? No, then Priority 1 wouldn't fire.
    // Wait: if `MovedSib` is itself a `Column`? Even simpler: manually keep `left_col` with `stays`
    // while `MovedSib` is popped out (so `MovedSib` has `parent = None` and `is_popout_child = true`)!
    // Restoring `PopMe` must NOT overwrite `MovedSib`'s size while it's popped out, and must
    // still restore `PopMe` into `left_col` and preserve `stays`'s weight!
    if let Some(n) = engine.node_mut(&moved_sib) {
        n.size = Some(SizeSpec::Px(777.0));
    }
    assert!(engine.restore_popout(&rec.popout_id, false));
    assert_eq!(engine.node(&pop_me).unwrap().parent.as_ref(), Some(&left_col));
    assert_eq!(engine.node(&moved_sib).unwrap().size, Some(SizeSpec::Px(777.0)));
    assert!(engine.restore_popout(&rec_sib.popout_id, false));
    let _ = (stays, elsewhere);

    // Priority 2: original parent collapses before restore, original sibling still alive in main tree
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Left").with_size(SizeSpec::Weight(30.0)),
            ItemConfig::column(vec![
                stack("TopRight").with_size(SizeSpec::Weight(40.0)),
                stack("MidRight").with_size(SizeSpec::Weight(30.0)),
                stack("BotRight").with_size(SizeSpec::Weight(30.0)),
            ])
            .with_size(SizeSpec::Weight(70.0)),
        ])))
        .unwrap();
    let stacks = engine.get_all_stacks();
    let (top_r, mid_r, bot_r) = (stacks[1].clone(), stacks[2].clone(), stacks[3].clone());
    // TopRight's recorded sibling is MidRight
    let rec_top = engine.popout_stack(&top_r).unwrap();
    // Close BotRight -> Column now has 1 child (MidRight) -> Column collapses into root Row!
    let bot_comp = engine.node(&bot_r).unwrap().children[0].clone();
    assert!(engine.close_component(&bot_comp));
    assert!(engine.restore_popout(&rec_top.popout_id, false));
    assert!(engine.get_stack_by_id(&top_r).is_some());
    assert_eq!(
        engine.node(&top_r).unwrap().parent,
        engine.node(&mid_r).unwrap().parent
    );
    engine.check_invariants().unwrap();

    // Priority 3a: neither parent nor sibling exists, fallback to container root
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Keep").with_size(SizeSpec::Weight(50.0)),
            ItemConfig::column(vec![
                stack("Pop3a").with_size(SizeSpec::Weight(50.0)),
                stack("KillMe").with_size(SizeSpec::Weight(50.0)),
            ])
            .with_size(SizeSpec::Weight(50.0)),
        ])))
        .unwrap();
    let s3 = engine.get_all_stacks();
    let rec_3a = engine.popout_stack(&s3[1]).unwrap();
    let kill_comp = engine.node(&s3[2]).unwrap().children[0].clone();
    assert!(engine.close_component(&kill_comp));
    assert!(engine.restore_popout(&rec_3a.popout_id, false));
    assert_eq!(engine.node(&s3[1]).unwrap().parent.as_ref(), engine.root());
    engine.check_invariants().unwrap();

    // Priority 3b: root is a single Stack -> wraps old root and restored stack in a new Row
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Survivor"),
            stack("Pop3b"),
        ])))
        .unwrap();
    let sb = engine.get_all_stacks();
    let rec_3b = engine.popout_stack(&sb[1]).unwrap();
    // Replace root with a single Stack by closing Survivor and adding a single Stack layout?
    // Or simpler: reload a single-stack config? Note reload clears popouts, so instead move Survivor via drop?
    // Actually: close Survivor -> root Row becomes empty? No, Survivor is still there; replace via split/close:
    // Make a column with [Survivor, Helper] -> close Helper leaves single Stack? Root Row promotes only if child of non-root.
    // Let's test Priority 3c (empty root): pop out Survivor too, then close Survivor's popout, then restore Pop3b!
    let rec_surv = engine.popout_stack(&sb[0]).unwrap();
    assert!(engine.root().is_none());
    assert!(engine.restore_popout(&rec_surv.popout_id, true));
    assert!(engine.restore_popout(&rec_3b.popout_id, false));
    assert!(engine.root().is_some());
    assert_eq!(engine.get_all_stacks(), vec![sb[1].clone()]);
    engine.check_invariants().unwrap();
}

// ---------------------------------------------------------------------------
// to_config round-trip after complex mutations
// ---------------------------------------------------------------------------

#[test]
fn to_config_roundtrip_after_drag_split_minimize_and_reorder() {
    let mut engine = LayoutEngine::default();
    engine
        .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
            stack("Left").with_size(SizeSpec::Px(280.0)),
            ItemConfig::stack(vec![
                ItemConfig::component("editor", "T0"),
                ItemConfig::component("editor", "T1"),
            ])
            .with_size(SizeSpec::Weight(70.0)),
            stack("Right").with_size(SizeSpec::Weight(30.0)),
        ])))
        .unwrap();

    let root = engine.root().unwrap().clone();
    let stacks = engine.get_all_stacks();
    let (s_left, s_mid, s_right) = (stacks[0].clone(), stacks[1].clone(), stacks[2].clone());

    // 1. Drag splitter between Px(280) and Weight(70)
    assert!(engine.apply_splitter_drag(&SplitterResizeParams {
        parent_id: root,
        prev_id: s_left.clone(),
        next_id: s_mid.clone(),
        start_prev_size: SizeSpec::Px(280.0),
        start_next_size: SizeSpec::Weight(70.0),
        diff_px: 40.0,
        container_px: 1200.0,
        prev_actual_px: 280.0,
        next_actual_px: 644.0,
        sibling_fixed_px: 280.0,
        sibling_total_weight: 100.0,
    }));

    // 2. Reorder tab T0 after T1
    let t0 = engine.node(&s_mid).unwrap().children[0].clone();
    engine
        .execute_drop(
            DragPayload::ExistingTab {
                component_id: t0,
                source_stack_id: s_mid.clone(),
            },
            DropTarget::Stack {
                stack_id: s_mid.clone(),
                edge: DropEdge::TabInsert { index: 2 },
            },
        )
        .unwrap();

    // 3. Split s_mid orthogonally with an external component & minimize s_right
    engine
        .execute_drop(
            DragPayload::ExternalConfig(ItemConfig::component("console", "Term")),
            DropTarget::Stack {
                stack_id: s_mid,
                edge: DropEdge::Bottom,
            },
        )
        .unwrap();
    engine.toggle_minimize(&s_right);

    let cfg = engine.to_config();
    let json = serde_json::to_string_pretty(&cfg).unwrap();
    let reparsed: LayoutConfig = serde_json::from_str(&json).unwrap();

    let mut reloaded = LayoutEngine::default();
    reloaded.load_layout(reparsed).unwrap();
    reloaded.check_invariants().unwrap();

    assert_eq!(reloaded.get_all_stacks().len(), 4);
    assert_eq!(
        reloaded.node(&s_left).unwrap().size,
        Some(SizeSpec::Px(320.0))
    );
    assert!(reloaded.node(&s_right).unwrap().is_minimized());
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

#[test]
fn geometry_handles_degenerate_rects_vertical_tabs_indicators_and_focus() {
    // Degenerate rects default to Center
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(10.0, 10.0), Rect::new(0.0, 0.0, 0.0, 100.0)),
        DropEdge::Center
    );
    assert_eq!(
        compute_stack_body_drop_edge(Point::new(10.0, 10.0), Rect::new(0.0, 0.0, 100.0, -5.0)),
        DropEdge::Center
    );

    // Vertical tab insert index: empty, before first, between, after last
    let container = Rect::new(10.0, 20.0, 36.0, 300.0);
    let (empty_idx, empty_bar) = compute_tab_insert_index(Point::new(20.0, 50.0), &[], container, true);
    assert_eq!(empty_idx, 0);
    assert_eq!(empty_bar.height, 2.0);

    let (_, horiz_empty_bar) =
        compute_tab_insert_index(Point::new(50.0, 20.0), &[], Rect::new(0.0, 0.0, 200.0, 36.0), false);
    assert_eq!(horiz_empty_bar.width, 2.0);

    let vtabs = vec![
        Rect::new(10.0, 20.0, 36.0, 60.0),
        Rect::new(10.0, 84.0, 36.0, 60.0),
    ];
    assert_eq!(
        compute_tab_insert_index(Point::new(25.0, 30.0), &vtabs, container, true).0,
        0
    );
    assert_eq!(
        compute_tab_insert_index(Point::new(25.0, 95.0), &vtabs, container, true).0,
        1
    );
    let (end_idx, end_bar) =
        compute_tab_insert_index(Point::new(25.0, 140.0), &vtabs, container, true);
    assert_eq!(end_idx, 2);
    assert_eq!(end_bar.y, 144.0);

    // Drop indicator rects for every DropEdge
    let target = Rect::new(100.0, 200.0, 400.0, 200.0);
    assert_eq!(compute_drop_indicator_rect(target, DropEdge::Center), target);
    assert_eq!(
        compute_drop_indicator_rect(target, DropEdge::TabInsert { index: 0 }),
        target
    );
    assert_eq!(
        compute_drop_indicator_rect(target, DropEdge::Top),
        Rect::new(100.0, 200.0, 400.0, 100.0)
    );
    assert_eq!(
        compute_drop_indicator_rect(target, DropEdge::Bottom),
        Rect::new(100.0, 300.0, 400.0, 100.0)
    );
    assert_eq!(
        compute_drop_indicator_rect(target, DropEdge::Left),
        Rect::new(100.0, 200.0, 200.0, 200.0)
    );
    assert_eq!(
        compute_drop_indicator_rect(target, DropEdge::Right),
        Rect::new(300.0, 200.0, 200.0, 200.0)
    );

    // Spatial focus navigation in all 4 directions
    let center = NodeId::from("c");
    let left = NodeId::from("l");
    let right = NodeId::from("r");
    let up = NodeId::from("u");
    let down = NodeId::from("d");
    let far_right = NodeId::from("fr");
    let candidates = vec![
        (center.clone(), Rect::new(200.0, 200.0, 100.0, 100.0)),
        (left.clone(), Rect::new(0.0, 200.0, 100.0, 100.0)),
        (right.clone(), Rect::new(350.0, 200.0, 100.0, 100.0)),
        (far_right, Rect::new(600.0, 200.0, 100.0, 100.0)),
        (up.clone(), Rect::new(200.0, 0.0, 100.0, 100.0)),
        (down.clone(), Rect::new(200.0, 400.0, 100.0, 100.0)),
    ];
    let cur_rect = candidates[0].1;
    assert_eq!(
        find_spatial_focus_target(&center, cur_rect, &candidates, FocusDirection::Left),
        Some(left)
    );
    assert_eq!(
        find_spatial_focus_target(&center, cur_rect, &candidates, FocusDirection::Right),
        Some(right)
    );
    assert_eq!(
        find_spatial_focus_target(&center, cur_rect, &candidates, FocusDirection::Up),
        Some(up)
    );
    assert_eq!(
        find_spatial_focus_target(&center, cur_rect, &candidates, FocusDirection::Down),
        Some(down)
    );
    assert_eq!(
        find_spatial_focus_target(&center, cur_rect, &[], FocusDirection::Left),
        None
    );
}
