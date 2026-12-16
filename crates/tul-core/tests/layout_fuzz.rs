use tul_core::{
    DragPayload, DropEdge, DropTarget, ItemConfig, LayoutConfig, LayoutEngine, LayoutSettings,
    NodeId, NodeKind,
};

#[derive(Clone)]
struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }
}

#[derive(Clone, Debug)]
enum FuzzOp {
    AddComponent {
        stack_pick: usize,
        id_seq: usize,
    },
    SetActiveTab {
        stack_pick: usize,
        tab_pick: usize,
    },
    ToggleMinimize {
        stack_pick: usize,
    },
    ToggleMaximize {
        stack_pick: usize,
    },
    DropExisting {
        comp_pick: usize,
        target_stack_pick: usize,
        edge_pick: usize,
    },
    DropExternal {
        target_stack_pick: usize,
        edge_pick: usize,
        id_seq: usize,
    },
    PopoutStack {
        stack_pick: usize,
    },
    RestorePopout {
        popout_pick: usize,
    },
    CloseComponent {
        comp_pick: usize,
    },
    CloseOtherTabs {
        stack_pick: usize,
        tab_pick: usize,
    },
    CloseStack {
        stack_pick: usize,
    },
    ResetSplitter {
        container_pick: usize,
        pair_pick: usize,
    },
    RoundtripSerde,
}

fn initial_engine() -> LayoutEngine {
    let mut engine = LayoutEngine::new(LayoutSettings {
        enable_popout: true,
        ..Default::default()
    });
    let cfg = LayoutConfig {
        settings: Some(engine.settings.clone()),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("editor", "main.rs"),
                ItemConfig::component("editor", "lib.rs"),
            ]),
            ItemConfig::stack(vec![ItemConfig::component("console", "Console")]),
        ])],
    };
    engine.load_layout(cfg).expect("initial layout loads");
    engine
}

fn collect_components(engine: &LayoutEngine) -> Vec<(NodeId, NodeId)> {
    let mut out = Vec::new();
    for sid in engine.get_all_stacks() {
        if let Some(node) = engine.node(&sid) {
            for cid in &node.children {
                out.push((cid.clone(), sid.clone()));
            }
        }
    }
    out
}

fn collect_split_containers(engine: &LayoutEngine) -> Vec<(NodeId, Vec<NodeId>)> {
    let mut out = Vec::new();
    let Some(root) = engine.root().cloned() else {
        return out;
    };
    let mut queue = vec![root];
    while let Some(id) = queue.pop() {
        if let Some(node) = engine.node(&id) {
            if matches!(node.kind, NodeKind::Row | NodeKind::Column) {
                if node.children.len() >= 2 {
                    out.push((id.clone(), node.children.clone()));
                }
                for child in &node.children {
                    queue.push(child.clone());
                }
            }
        }
    }
    out
}

fn pick_edge(edge_pick: usize, tab_count: usize) -> DropEdge {
    match edge_pick % 6 {
        0 => DropEdge::Center,
        1 => DropEdge::Top,
        2 => DropEdge::Bottom,
        3 => DropEdge::Left,
        4 => DropEdge::Right,
        _ => DropEdge::TabInsert {
            index: edge_pick % (tab_count + 1),
        },
    }
}

fn apply_op(engine: &mut LayoutEngine, op: &FuzzOp) -> Result<(), String> {
    let stacks = engine.get_all_stacks();
    match op {
        FuzzOp::AddComponent { stack_pick, id_seq } => {
            let target = if stacks.is_empty() {
                None
            } else {
                Some(&stacks[stack_pick % stacks.len()])
            };
            let comp = ItemConfig::component("panel", format!("P{id_seq}"));
            let _ = engine.add_component(target, comp);
        }
        FuzzOp::SetActiveTab {
            stack_pick,
            tab_pick,
        } => {
            if !stacks.is_empty() {
                let sid = &stacks[stack_pick % stacks.len()];
                let count = engine.node(sid).map_or(0, |n| n.children.len());
                if count > 0 {
                    let _ = engine.set_active_tab(sid, tab_pick % count);
                }
            }
        }
        FuzzOp::ToggleMinimize { stack_pick } => {
            if !stacks.is_empty() {
                let sid = &stacks[stack_pick % stacks.len()];
                let _ = engine.toggle_minimize(sid);
            }
        }
        FuzzOp::ToggleMaximize { stack_pick } => {
            if !stacks.is_empty() {
                let sid = &stacks[stack_pick % stacks.len()];
                let _ = engine.toggle_maximize(sid);
            }
        }
        FuzzOp::DropExisting {
            comp_pick,
            target_stack_pick,
            edge_pick,
        } => {
            let comps = collect_components(engine);
            if !comps.is_empty() && !stacks.is_empty() {
                let (cid, src_sid) = &comps[comp_pick % comps.len()];
                let dst_sid = &stacks[target_stack_pick % stacks.len()];
                let tab_count = engine.node(dst_sid).map_or(0, |n| n.children.len());
                let edge = pick_edge(*edge_pick, tab_count);
                let _ = engine.execute_drop(
                    DragPayload::ExistingTab {
                        component_id: cid.clone(),
                        source_stack_id: src_sid.clone(),
                    },
                    DropTarget::Stack {
                        stack_id: dst_sid.clone(),
                        edge,
                    },
                );
            }
        }
        FuzzOp::DropExternal {
            target_stack_pick,
            edge_pick,
            id_seq,
        } => {
            let comp = ItemConfig::component("ext", format!("Ext{id_seq}"));
            let target = if stacks.is_empty() {
                DropTarget::EmptyRoot
            } else {
                let dst_sid = &stacks[target_stack_pick % stacks.len()];
                let tab_count = engine.node(dst_sid).map_or(0, |n| n.children.len());
                DropTarget::Stack {
                    stack_id: dst_sid.clone(),
                    edge: pick_edge(*edge_pick, tab_count),
                }
            };
            let _ = engine.execute_drop(DragPayload::ExternalConfig(comp), target);
        }
        FuzzOp::PopoutStack { stack_pick } => {
            if stacks.len() > 1 {
                let sid = &stacks[stack_pick % stacks.len()];
                let _ = engine.popout_stack(sid);
            }
        }
        FuzzOp::RestorePopout { popout_pick } => {
            let mut ids: Vec<String> = engine.popouts().keys().cloned().collect();
            ids.sort();
            if !ids.is_empty() {
                let pid = &ids[popout_pick % ids.len()];
                let _ = engine.restore_popout(pid, false);
            }
        }
        FuzzOp::CloseComponent { comp_pick } => {
            let comps = collect_components(engine);
            if !comps.is_empty() {
                let (cid, _) = &comps[comp_pick % comps.len()];
                let _ = engine.close_component(cid);
            }
        }
        FuzzOp::CloseOtherTabs {
            stack_pick,
            tab_pick,
        } => {
            if !stacks.is_empty() {
                let sid = &stacks[stack_pick % stacks.len()];
                if let Some(node) = engine.node(sid)
                    && node.children.len() > 1
                {
                    let keep = node.children[tab_pick % node.children.len()].clone();
                    engine.close_other_tabs(sid, &keep);
                }
            }
        }
        FuzzOp::CloseStack { stack_pick } => {
            if !stacks.is_empty() {
                let sid = &stacks[stack_pick % stacks.len()];
                engine.close_stack(sid);
            }
        }
        FuzzOp::ResetSplitter {
            container_pick,
            pair_pick,
        } => {
            let containers = collect_split_containers(engine);
            if !containers.is_empty() {
                let (pid, children) = &containers[container_pick % containers.len()];
                let idx = pair_pick % (children.len() - 1);
                let _ = engine.reset_splitter(pid, &children[idx], &children[idx + 1]);
            }
        }
        FuzzOp::RoundtripSerde => {
            let cfg = engine.to_config();
            engine.load_layout(cfg)?;
        }
    }
    engine.update_all_layouts();
    engine.check_invariants()
}

fn generate_ops(seed: u64, steps: usize) -> Vec<FuzzOp> {
    let mut rng = XorShift64::new(seed);
    let mut ops = Vec::with_capacity(steps);
    for seq in 0..steps {
        let op = match rng.next_usize(13) {
            0 => FuzzOp::AddComponent {
                stack_pick: rng.next_usize(64),
                id_seq: seq,
            },
            1 => FuzzOp::SetActiveTab {
                stack_pick: rng.next_usize(64),
                tab_pick: rng.next_usize(64),
            },
            2 => FuzzOp::ToggleMinimize {
                stack_pick: rng.next_usize(64),
            },
            3 => FuzzOp::ToggleMaximize {
                stack_pick: rng.next_usize(64),
            },
            4 => FuzzOp::DropExisting {
                comp_pick: rng.next_usize(64),
                target_stack_pick: rng.next_usize(64),
                edge_pick: rng.next_usize(64),
            },
            5 => FuzzOp::DropExternal {
                target_stack_pick: rng.next_usize(64),
                edge_pick: rng.next_usize(64),
                id_seq: seq,
            },
            6 => FuzzOp::PopoutStack {
                stack_pick: rng.next_usize(64),
            },
            7 => FuzzOp::RestorePopout {
                popout_pick: rng.next_usize(64),
            },
            8 => FuzzOp::CloseComponent {
                comp_pick: rng.next_usize(64),
            },
            9 => FuzzOp::CloseOtherTabs {
                stack_pick: rng.next_usize(64),
                tab_pick: rng.next_usize(64),
            },
            10 => FuzzOp::CloseStack {
                stack_pick: rng.next_usize(64),
            },
            11 => FuzzOp::ResetSplitter {
                container_pick: rng.next_usize(64),
                pair_pick: rng.next_usize(64),
            },
            _ => FuzzOp::RoundtripSerde,
        };
        ops.push(op);
    }
    ops
}

fn eval_ops_with<F>(ops: &[FuzzOp], mut runner: F) -> Result<(), (usize, String)>
where
    F: FnMut(&FuzzOp) -> Result<(), String>,
{
    for (idx, op) in ops.iter().enumerate() {
        if let Err(err) = runner(op) {
            return Err((idx, err));
        }
    }
    Ok(())
}

fn shrink_ops_with<F>(ops: &[FuzzOp], fails: F) -> Vec<FuzzOp>
where
    F: Fn(&[FuzzOp]) -> bool,
{
    let mut current = ops.to_vec();
    let mut i = 0;
    while i < current.len() {
        if current.len() <= 1 {
            break;
        }
        let mut candidate = current.clone();
        candidate.remove(i);
        if fails(&candidate) {
            current = candidate;
        } else {
            i += 1;
        }
    }
    current
}

fn run_fuzz_seed(seed: u64, steps: usize) -> Result<(), (usize, Vec<FuzzOp>, String)> {
    let ops = generate_ops(seed, steps);
    let mut engine = initial_engine();
    if let Err((fail_step, err)) = eval_ops_with(&ops, |op| apply_op(&mut engine, op)) {
        let prefix = &ops[..=fail_step];
        let shrunk = shrink_ops_with(prefix, |cand| {
            let mut e = initial_engine();
            eval_ops_with(cand, |op| apply_op(&mut e, op)).is_err()
        });
        return Err((fail_step, shrunk, err));
    }
    Ok(())
}

#[test]
fn layout_fuzz_multi_seed_invariants() {
    for seed in 1..=20u64 {
        if let Err((step, shrunk, err)) = run_fuzz_seed(seed, 250) {
            panic!(
                "layout_fuzz failed on seed={seed} at step={step}: {err}\nShrunk ({} ops): {:#?}",
                shrunk.len(),
                shrunk
            );
        }
    }
}

#[test]
fn shrinker_minimizes_failing_sequence() {
    let ops = vec![
        FuzzOp::AddComponent {
            stack_pick: 0,
            id_seq: 1,
        },
        FuzzOp::ToggleMinimize { stack_pick: 0 },
        FuzzOp::RoundtripSerde,
        FuzzOp::CloseStack { stack_pick: 0 },
    ];
    let shrunk = shrink_ops_with(&ops, |cand| {
        cand.iter()
            .any(|op| matches!(op, FuzzOp::CloseStack { .. }))
    });
    assert_eq!(shrunk.len(), 1);
    assert!(matches!(shrunk[0], FuzzOp::CloseStack { .. }));
}
