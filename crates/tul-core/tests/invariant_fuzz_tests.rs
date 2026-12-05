//! Deterministic randomized invariant tests for `LayoutEngine`.

use tul_core::engine::{DragPayload, LayoutEngine, SplitterResizeParams};
use tul_core::geometry::{DropEdge, DropTarget};
use tul_core::node::NodeKind;
use tul_core::types::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, NodeId, SizeSpec, TabPosition,
};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }

    fn f64_range(&mut self, lo: f64, hi: f64) -> f64 {
        let unit = ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64);
        lo + unit * (hi - lo)
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
}

fn stack(title: &str) -> ItemConfig {
    ItemConfig::stack(vec![ItemConfig::component("generic", title)])
}

fn seed_layout(variant: usize) -> LayoutConfig {
    match variant % 4 {
        0 => LayoutConfig {
            settings: Some(LayoutSettings {
                enable_popout: true,
                ..LayoutSettings::default()
            }),
            content: vec![ItemConfig::row(vec![
                stack("Sidebar")
                    .with_size(SizeSpec::Px(260.0))
                    .with_min_width(DimensionConstraint::Px(180.0))
                    .with_tab_position(TabPosition::Left)
                    .with_prevent_empty_closure(true),
                ItemConfig::column(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("editor", "Main"),
                        ItemConfig::component("editor", "Lib"),
                    ])
                    .with_size(SizeSpec::Weight(70.0)),
                    stack("Terminal").with_size(SizeSpec::Weight(30.0)),
                ])
                .with_size(SizeSpec::Weight(80.0)),
                stack("Right")
                    .with_size(SizeSpec::Weight(20.0))
                    .with_minimized(true),
            ])],
        },
        1 => LayoutConfig {
            settings: Some(LayoutSettings {
                enable_popout: true,
                only_resize_active_tabs: false,
                ..LayoutSettings::default()
            }),
            content: vec![ItemConfig::row(vec![
                stack("Tools").with_size(SizeSpec::Px(56.0)),
                stack("Canvas")
                    .with_size(SizeSpec::Weight(100.0))
                    .with_min_width(DimensionConstraint::Px(240.0)),
                ItemConfig::column(vec![stack("Colors"), stack("Layers")])
                    .with_size(SizeSpec::Px(280.0)),
            ])],
        },
        2 => LayoutConfig {
            settings: Some(LayoutSettings {
                enable_popout: true,
                ..LayoutSettings::default()
            }),
            content: vec![ItemConfig::row(vec![
                stack("A"),
                stack("B"),
                stack("C"),
                stack("D"),
            ])],
        },
        _ => LayoutConfig {
            settings: Some(LayoutSettings {
                enable_popout: true,
                ..LayoutSettings::default()
            }),
            content: vec![ItemConfig::column(vec![
                ItemConfig::row(vec![
                    stack("NW").with_size(SizeSpec::Percent(35.0)),
                    stack("NE").with_size(SizeSpec::Weight(100.0)),
                ])
                .with_size(SizeSpec::Weight(60.0)),
                ItemConfig::row(vec![stack("SW"), stack("SE")])
                    .with_size(SizeSpec::Weight(40.0)),
            ])],
        },
    }
}

fn collect_all_ids(engine: &LayoutEngine) -> (Vec<NodeId>, Vec<NodeId>, Vec<NodeId>) {
    fn walk(
        engine: &LayoutEngine,
        id: &NodeId,
        containers: &mut Vec<NodeId>,
        stacks: &mut Vec<NodeId>,
        comps: &mut Vec<NodeId>,
    ) {
        let Some(node) = engine.node(id) else {
            return;
        };
        match node.kind {
            NodeKind::Row | NodeKind::Column => containers.push(id.clone()),
            NodeKind::Stack(_) => stacks.push(id.clone()),
            NodeKind::Component(_) => comps.push(id.clone()),
        }
        for cid in &node.children {
            walk(engine, cid, containers, stacks, comps);
        }
    }

    let mut containers = Vec::new();
    let mut stacks = Vec::new();
    let mut comps = Vec::new();
    if let Some(root) = engine.root() {
        walk(engine, root, &mut containers, &mut stacks, &mut comps);
    }
    for rec in engine.popouts().values() {
        walk(engine, &rec.stack_id, &mut containers, &mut stacks, &mut comps);
    }
    (containers, stacks, comps)
}

fn simulate_container_drag_params(
    engine: &LayoutEngine,
    parent_id: &NodeId,
    pair_idx: usize,
    diff_px: f64,
    container_px: f64,
) -> Option<SplitterResizeParams> {
    let parent = engine.node(parent_id)?;
    let prev_id = parent.children.get(pair_idx)?.clone();
    let next_id = parent.children.get(pair_idx + 1)?.clone();
    let start_prev_size = engine.node(&prev_id)?.size?;
    let start_next_size = engine.node(&next_id)?.size?;

    let mut fixed_px = (parent.children.len().saturating_sub(1) as f64) * 6.0;
    let mut total_weight = 0.0;
    let mut active_weights = 0.0;
    for cid in &parent.children {
        let child = engine.node(cid)?;
        if child.is_minimized() {
            fixed_px += 38.0;
        } else {
            match child.size? {
                SizeSpec::Weight(w) => {
                    total_weight += w;
                    active_weights += w;
                }
                SizeSpec::Px(v) => fixed_px += v,
                SizeSpec::Percent(p) => fixed_px += (p / 100.0) * container_px,
            }
        }
    }

    let flex_px = (container_px - fixed_px).max(40.0);
    let actual = |sz: SizeSpec, minimized: bool| -> f64 {
        if minimized {
            return 38.0;
        }
        match sz {
            SizeSpec::Weight(w) if active_weights > 0.0 => (w / active_weights) * flex_px,
            SizeSpec::Weight(_) => 0.0,
            SizeSpec::Px(v) => v,
            SizeSpec::Percent(p) => (p / 100.0) * container_px,
        }
    };
    let prev_min = engine.node(&prev_id)?.is_minimized();
    let next_min = engine.node(&next_id)?.is_minimized();

    Some(SplitterResizeParams {
        parent_id: parent_id.clone(),
        prev_id,
        next_id,
        start_prev_size,
        start_next_size,
        diff_px,
        container_px,
        prev_actual_px: actual(start_prev_size, prev_min),
        next_actual_px: actual(start_next_size, next_min),
        sibling_fixed_px: fixed_px,
        sibling_total_weight: total_weight,
    })
}

fn random_drop_edge(rng: &mut Rng) -> DropEdge {
    match rng.usize(6) {
        0 => DropEdge::Center,
        1 => DropEdge::Top,
        2 => DropEdge::Bottom,
        3 => DropEdge::Left,
        4 => DropEdge::Right,
        _ => DropEdge::TabInsert { index: rng.usize(5) },
    }
}

#[test]
fn randomized_operations_preserve_engine_invariants_across_seeds() {
    let seeds = [0x1234_5678_9abc_def0_u64, 0xfeed_face, 42, 999_991, 0xcafe_babe];

    for (seed_idx, &seed) in seeds.iter().enumerate() {
        let mut rng = Rng::new(seed);
        let mut engine = LayoutEngine::new(LayoutSettings {
            enable_popout: true,
            ..LayoutSettings::default()
        });
        engine.load_layout(seed_layout(seed_idx)).unwrap();
        engine.check_invariants().unwrap();

        for step in 0..500 {
            let (containers, all_stacks, comps) = collect_all_ids(&engine);
            let op = rng.usize(13);

            match op {
                0 => {
                    // Splitter drag (including occasional multi-move drag sequences)
                    let candidates: Vec<&NodeId> = containers
                        .iter()
                        .filter(|cid| engine.node(cid).is_some_and(|n| n.children.len() >= 2))
                        .collect();
                    if !candidates.is_empty() {
                        let pid = candidates[rng.usize(candidates.len())].clone();
                        let len = engine.node(&pid).unwrap().children.len();
                        let idx = rng.usize(len - 1);
                        let container_px = rng.f64_range(400.0, 1600.0);
                        let diff = rng.f64_range(-500.0, 500.0);
                        if let Some(params) =
                            simulate_container_drag_params(&engine, &pid, idx, diff, container_px)
                        {
                            engine.apply_splitter_drag(&params);
                        }
                    }
                }
                1 => {
                    // Reset splitter
                    let candidates: Vec<&NodeId> = containers
                        .iter()
                        .filter(|cid| engine.node(cid).is_some_and(|n| n.children.len() >= 2))
                        .collect();
                    if !candidates.is_empty() {
                        let pid = candidates[rng.usize(candidates.len())].clone();
                        let ch = engine.node(&pid).unwrap().children.clone();
                        let idx = rng.usize(ch.len() - 1);
                        engine.reset_splitter(&pid, &ch[idx], &ch[idx + 1]);
                    }
                }
                2 => {
                    if !all_stacks.is_empty() {
                        let sid = &all_stacks[rng.usize(all_stacks.len())];
                        engine.toggle_minimize(sid);
                    }
                }
                3 => {
                    if !all_stacks.is_empty() {
                        let sid = &all_stacks[rng.usize(all_stacks.len())];
                        engine.toggle_maximize(sid);
                    }
                }
                4 => {
                    if !all_stacks.is_empty() {
                        let sid = &all_stacks[rng.usize(all_stacks.len())];
                        let idx = rng.usize(6);
                        engine.set_active_tab(sid, idx);
                    }
                }
                5 => {
                    let sid_opt = if all_stacks.is_empty() || rng.usize(5) == 0 {
                        None
                    } else {
                        Some(all_stacks[rng.usize(all_stacks.len())].clone())
                    };
                    engine.set_active_stack(sid_opt);
                }
                6 => {
                    let target = if all_stacks.is_empty() || rng.bool() {
                        None
                    } else {
                        Some(all_stacks[rng.usize(all_stacks.len())].clone())
                    };
                    let cfg = ItemConfig::component("generic", format!("Dyn-{step}"));
                    engine.add_component(target.as_ref(), cfg);
                }
                7 => {
                    if !comps.is_empty() {
                        let cid = &comps[rng.usize(comps.len())];
                        engine.close_component(cid);
                    }
                }
                8 => {
                    // Execute drop: existing tab or external, valid or intentionally stale
                    let target = if engine.root().is_none() || rng.usize(12) == 0 {
                        DropTarget::EmptyRoot
                    } else if rng.usize(15) == 0 {
                        DropTarget::Stack {
                            stack_id: NodeId::from("missing-stack"),
                            edge: random_drop_edge(&mut rng),
                        }
                    } else if !all_stacks.is_empty() {
                        DropTarget::Stack {
                            stack_id: all_stacks[rng.usize(all_stacks.len())].clone(),
                            edge: random_drop_edge(&mut rng),
                        }
                    } else {
                        DropTarget::EmptyRoot
                    };

                    let payload = if comps.is_empty() || rng.bool() {
                        DragPayload::ExternalConfig(
                            ItemConfig::component("generic", format!("Ext-{step}"))
                                .with_tab_position(TabPosition::Top),
                        )
                    } else if rng.usize(15) == 0 && !all_stacks.is_empty() {
                        DragPayload::ExternalConfig(ItemConfig::component("generic", "OK"))
                    } else {
                        let cid = comps[rng.usize(comps.len())].clone();
                        let src = if rng.usize(15) == 0 && !all_stacks.is_empty() {
                            // Possibly stale source stack
                            all_stacks[rng.usize(all_stacks.len())].clone()
                        } else {
                            engine
                                .node(&cid)
                                .and_then(|n| n.parent.clone())
                                .unwrap_or_else(|| NodeId::from("missing"))
                        };
                        DragPayload::ExistingTab {
                            component_id: cid,
                            source_stack_id: src,
                        }
                    };
                    engine.execute_drop(payload, target);
                }
                9 => {
                    if !all_stacks.is_empty() {
                        let sid = &all_stacks[rng.usize(all_stacks.len())];
                        engine.popout_stack(sid);
                    }
                }
                10 => {
                    let popout_ids: Vec<String> = engine.popouts().keys().cloned().collect();
                    if !popout_ids.is_empty() {
                        let pid = &popout_ids[rng.usize(popout_ids.len())];
                        let skip = rng.usize(4) == 0;
                        engine.restore_popout(pid, skip);
                    }
                }
                11 => {
                    // Occasional JSON round-trip reload when popouts are closed
                    if engine.popouts().is_empty() && rng.usize(3) == 0 {
                        let cfg = engine.to_config();
                        let json = serde_json::to_string(&cfg).unwrap();
                        let reparsed: LayoutConfig = serde_json::from_str(&json).unwrap();
                        engine.load_layout(reparsed).unwrap();
                    } else if !all_stacks.is_empty() {
                        let sid = &all_stacks[rng.usize(all_stacks.len())];
                        engine.close_stack(sid);
                    }
                }
                _ => {
                    // Reset to a fresh preset occasionally so empty states and reloads are covered
                    if rng.usize(10) == 0 {
                        engine.load_layout(seed_layout(rng.usize(4))).unwrap();
                    }
                }
            }

            if let Err(err) = engine.check_invariants() {
                panic!("invariant failed on seed={seed:#x}, step={step}, op={op}: {err}");
            }
        }
    }
}

#[test]
fn repeated_splitter_drags_never_eliminate_flexible_children() {
    let configs = [
        seed_layout(0),
        seed_layout(1),
        seed_layout(2),
        seed_layout(3),
    ];

    for (idx, cfg) in configs.into_iter().enumerate() {
        let mut engine = LayoutEngine::default();
        engine.load_layout(cfg).unwrap();
        let mut rng = Rng::new(0x9e37_79b9 + idx as u64);

        for _ in 0..200 {
            let (containers, _, _) = collect_all_ids(&engine);
            let containers_with_weights: Vec<NodeId> = containers
                .into_iter()
                .filter(|cid| {
                    let n = engine.node(cid).unwrap();
                    n.children.len() >= 2
                        && n.children
                            .iter()
                            .any(|k| engine.node(k).and_then(|c| c.size).is_some_and(|s| s.is_weight()))
                })
                .collect();

            for cid in &containers_with_weights {
                let len = engine.node(cid).unwrap().children.len();
                let pair_idx = rng.usize(len - 1);
                let diff = rng.f64_range(-600.0, 600.0);
                if let Some(params) =
                    simulate_container_drag_params(&engine, cid, pair_idx, diff, 1200.0)
                {
                    engine.apply_splitter_drag(&params);
                }
                let still_has_weight = engine
                    .node(cid)
                    .unwrap()
                    .children
                    .iter()
                    .any(|k| engine.node(k).and_then(|c| c.size).is_some_and(|s| s.is_weight()));
                assert!(
                    still_has_weight,
                    "container {cid} lost all flexible Weight children after drag"
                );
            }
            engine.check_invariants().unwrap();
        }
    }
}
