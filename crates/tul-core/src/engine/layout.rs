use crate::events::LayoutEvent;
use crate::node::NodeKind;
use crate::types::{NodeId, SizeSpec};

use super::{LayoutEngine, SplitterResizeParams, DEFAULT_MIN_ITEM_PX};

impl LayoutEngine {
    pub fn normalize_sizes(&mut self, container_id: &NodeId) {
        let children = match self.nodes.get(container_id) {
            Some(n) if matches!(n.kind, NodeKind::Row | NodeKind::Column) => n.children.clone(),
            _ => return,
        };
        if children.is_empty() {
            return;
        }

        let mut weight_ids: Vec<(NodeId, f64)> = Vec::new();
        let mut unsized_ids: Vec<NodeId> = Vec::new();

        for cid in children {
            let Some(size) = self.nodes.get(&cid).map(|n| n.size) else {
                continue;
            };
            match size {
                None => unsized_ids.push(cid),
                Some(SizeSpec::Weight(w)) => {
                    let clean = if w.is_finite() && w >= 0.0 { w } else { 0.0 };
                    if clean != w
                        && let Some(n) = self.nodes.get_mut(&cid)
                    {
                        n.size = Some(SizeSpec::Weight(clean));
                    }
                    weight_ids.push((cid, clean));
                }
                Some(SizeSpec::Px(v)) => {
                    if (!v.is_finite() || v < 0.0)
                        && let Some(n) = self.nodes.get_mut(&cid)
                    {
                        n.size = Some(SizeSpec::Px(0.0));
                    }
                }
                Some(SizeSpec::Percent(p)) => {
                    if (!p.is_finite() || p < 0.0)
                        && let Some(n) = self.nodes.get_mut(&cid)
                    {
                        n.size = Some(SizeSpec::Percent(0.0));
                    }
                }
            }
        }

        if !unsized_ids.is_empty() {
            let explicit_total: f64 = weight_ids.iter().map(|(_, w)| *w).sum();
            let per_unsized = if explicit_total < 100.0 {
                (100.0 - explicit_total) / (unsized_ids.len() as f64)
            } else if !weight_ids.is_empty() && explicit_total > 0.0 {
                explicit_total / (weight_ids.len() as f64)
            } else {
                100.0 / (unsized_ids.len() as f64)
            };
            for cid in unsized_ids {
                if let Some(n) = self.nodes.get_mut(&cid) {
                    n.size = Some(SizeSpec::Weight(per_unsized));
                }
                weight_ids.push((cid, per_unsized));
            }
        }

        if weight_ids.is_empty() {
            return;
        }

        let total_weight: f64 = weight_ids.iter().map(|(_, w)| *w).sum();
        if total_weight <= 0.0 {
            let equal = 100.0 / (weight_ids.len() as f64);
            for (cid, _) in weight_ids {
                if let Some(n) = self.nodes.get_mut(&cid) {
                    n.size = Some(SizeSpec::Weight(equal));
                }
            }
        } else if (total_weight - 100.0).abs() > 1.0 {
            for (cid, w) in weight_ids {
                if let Some(n) = self.nodes.get_mut(&cid) {
                    n.size = Some(SizeSpec::Weight((w / total_weight) * 100.0));
                }
            }
        }
    }

    pub fn update_all_layouts(&mut self) {
        if let Some(root_id) = self.root.clone() {
            self.update_subtree_layout(&root_id);
        }
        let popout_stack_ids: Vec<NodeId> =
            self.popouts.values().map(|p| p.stack_id.clone()).collect();
        for stack_id in popout_stack_ids {
            self.update_subtree_layout(&stack_id);
        }
    }

    pub(super) fn update_subtree_layout(&mut self, node_id: &NodeId) {
        let (is_container, is_stack, children) = match self.nodes.get(node_id) {
            Some(n) => (
                matches!(n.kind, NodeKind::Row | NodeKind::Column),
                matches!(n.kind, NodeKind::Stack(_)),
                n.children.clone(),
            ),
            None => return,
        };

        if is_container {
            self.normalize_sizes(node_id);
            for cid in children {
                self.update_subtree_layout(&cid);
            }
        } else if is_stack {
            self.sync_stack_active_child(node_id);
            self.emit_stack_resize(node_id);
        }
    }

    pub(super) fn emit_stack_resize(&mut self, stack_id: &NodeId) {
        let (children, active_idx) = match self.nodes.get(stack_id) {
            Some(n) => match &n.kind {
                NodeKind::Stack(s) => (n.children.clone(), s.active_child_index),
                _ => return,
            },
            None => return,
        };
        let only_active = self.settings.only_resize_active_tabs;
        for (idx, cid) in children.into_iter().enumerate() {
            if only_active && idx != active_idx {
                continue;
            }
            self.pending_events
                .push(LayoutEvent::Resize { component_id: cid });
        }
    }

    pub(super) fn sync_stack_active_child(&mut self, stack_id: &NodeId) {
        let (children, active_idx) = match self.nodes.get(stack_id) {
            Some(n) => match &n.kind {
                NodeKind::Stack(s) => (n.children.clone(), s.active_child_index),
                _ => return,
            },
            None => return,
        };

        if children.is_empty() {
            return;
        }
        let clamped_idx = active_idx.min(children.len() - 1);
        if clamped_idx != active_idx
            && let Some(n) = self.nodes.get_mut(stack_id)
            && let Some(s) = n.as_stack_mut()
        {
            s.active_child_index = clamped_idx;
        }

        let is_stack_focused = self.active_stack.as_ref() == Some(stack_id);

        for (idx, cid) in children.iter().enumerate() {
            let should_be_active = idx == clamped_idx;
            let should_be_focused = should_be_active && is_stack_focused;

            let (prev_active, prev_focused, needs_init) = match self.nodes.get_mut(cid) {
                Some(node) => match node.as_component_mut() {
                    Some(comp) => {
                        let pa = comp.is_active;
                        let pf = comp.is_focused;
                        let ni = should_be_active && !comp.has_initialized;
                        if ni {
                            comp.has_initialized = true;
                        }
                        comp.is_active = should_be_active;
                        comp.is_focused = should_be_focused;
                        (pa, pf, ni)
                    }
                    None => continue,
                },
                None => continue,
            };

            if needs_init {
                self.pending_events.push(LayoutEvent::Init {
                    component_id: cid.clone(),
                });
            }

            if should_be_active != prev_active {
                if should_be_active {
                    self.pending_events.push(LayoutEvent::Active {
                        component_id: cid.clone(),
                    });
                    if self.settings.only_resize_active_tabs {
                        self.pending_events.push(LayoutEvent::Resize {
                            component_id: cid.clone(),
                        });
                    }
                } else {
                    self.pending_events.push(LayoutEvent::Inactive {
                        component_id: cid.clone(),
                    });
                }
            }

            if should_be_focused != prev_focused {
                if should_be_focused {
                    self.pending_events.push(LayoutEvent::Focus {
                        component_id: cid.clone(),
                    });
                } else {
                    self.pending_events.push(LayoutEvent::Defocus {
                        component_id: cid.clone(),
                    });
                }
            }
        }
    }


    /// Compute and apply splitter drag resizing (matching `SplitterDrag` algorithm).
    pub fn apply_splitter_drag(&mut self, params: &SplitterResizeParams) -> bool {
        if !self.are_adjacent_siblings(&params.parent_id, &params.prev_id, &params.next_id) {
            return false;
        }

        let is_row = match self.nodes.get(&params.parent_id) {
            Some(n) => matches!(n.kind, NodeKind::Row),
            None => return false,
        };

        let (prev_min, prev_minimized) = match self.nodes.get(&params.prev_id) {
            Some(n) => (
                if is_row {
                    n.min_width_px(params.container_px)
                } else {
                    n.min_height_px(params.container_px)
                },
                n.is_minimized(),
            ),
            None => return false,
        };
        let (next_min, next_minimized) = match self.nodes.get(&params.next_id) {
            Some(n) => (
                if is_row {
                    n.min_width_px(params.container_px)
                } else {
                    n.min_height_px(params.container_px)
                },
                n.is_minimized(),
            ),
            None => return false,
        };

        let spec_finite = |s: SizeSpec| match s {
            SizeSpec::Weight(v) | SizeSpec::Px(v) | SizeSpec::Percent(v) => v.is_finite(),
        };
        if prev_minimized
            || next_minimized
            || !params.diff_px.is_finite()
            || !params.container_px.is_finite()
            || params.container_px < 0.0
            || !params.prev_actual_px.is_finite()
            || !params.next_actual_px.is_finite()
            || !params.sibling_fixed_px.is_finite()
            || !params.sibling_total_weight.is_finite()
            || !spec_finite(params.start_prev_size)
            || !spec_finite(params.start_next_size)
        {
            return false;
        }

        let min_prev_px = if prev_min > 0.0 { prev_min } else { DEFAULT_MIN_ITEM_PX };
        let min_next_px = if next_min > 0.0 { next_min } else { DEFAULT_MIN_ITEM_PX };
        let px_per_pct_of_container = (params.container_px / 100.0).max(0.01);

        let available_fallback = (params.container_px - params.sibling_fixed_px).max(1.0);
        let fallback_px_per_weight = if params.sibling_total_weight > 0.0 {
            (available_fallback / params.sibling_total_weight).max(0.01)
        } else {
            px_per_pct_of_container
        };
        let resolve_fallback = |spec: SizeSpec| match spec {
            SizeSpec::Weight(w) => w.max(0.0) * fallback_px_per_weight,
            other => other.resolve_to_pixels(params.container_px),
        };

        // Rendered extents at drag start; fall back to resolving the specs when unmeasured.
        let prev_actual = if params.prev_actual_px > 0.0 {
            params.prev_actual_px
        } else {
            resolve_fallback(params.start_prev_size)
        };
        let next_actual = if params.next_actual_px > 0.0 {
            params.next_actual_px
        } else {
            resolve_fallback(params.start_next_size)
        };

        // Clamp once, in pixels, so neither neighbour drops below its minimum. The bounds never
        // force movement: an item already below its minimum is simply not shrunk further.
        let lower = (min_prev_px - prev_actual).min(0.0);
        let upper = (next_actual - min_next_px).max(0.0);
        let diff = params.diff_px.clamp(lower, upper);

        let adjust_fixed = |spec: SizeSpec, delta_px: f64, min_px: f64| -> SizeSpec {
            match spec {
                SizeSpec::Px(v) => SizeSpec::Px((v + delta_px).max(min_px)),
                SizeSpec::Percent(p) => SizeSpec::Percent(
                    (p + delta_px / px_per_pct_of_container)
                        .max(min_px / px_per_pct_of_container),
                ),
                weight @ SizeSpec::Weight(_) => weight,
            }
        };

        let (new_prev, new_next) = match (params.start_prev_size, params.start_next_size) {
            (SizeSpec::Weight(pw), SizeSpec::Weight(nw)) => {
                let total = pw + nw;
                // The two measured neighbours are the ground truth for the px↔weight ratio:
                // it is immune to minimized siblings, splitter widths, borders and paddings.
                let px_per_weight = if total > 0.0 && prev_actual + next_actual > 0.0 {
                    ((prev_actual + next_actual) / total).max(0.01)
                } else {
                    fallback_px_per_weight
                };
                let diff_w = diff / px_per_weight;
                let np = (pw + diff_w).clamp(0.0, total.max(0.0));
                (SizeSpec::Weight(np), SizeSpec::Weight(total - np))
            }
            // A fixed item next to a flexible one: resize only the fixed side. The flexible
            // side absorbs the difference, so the container keeps following window resizes.
            (prev_fixed, SizeSpec::Weight(nw)) => {
                (adjust_fixed(prev_fixed, diff, min_prev_px), SizeSpec::Weight(nw))
            }
            (SizeSpec::Weight(pw), next_fixed) => {
                (SizeSpec::Weight(pw), adjust_fixed(next_fixed, -diff, min_next_px))
            }
            // Two fixed items trade space; their combined extent is conserved by the clamp.
            (prev_fixed, next_fixed) => (
                adjust_fixed(prev_fixed, diff, min_prev_px),
                adjust_fixed(next_fixed, -diff, min_next_px),
            ),
        };

        let unchanged = self.nodes.get(&params.prev_id).and_then(|n| n.size) == Some(new_prev)
            && self.nodes.get(&params.next_id).and_then(|n| n.size) == Some(new_next);
        if unchanged {
            return false;
        }

        if let Some(prev) = self.nodes.get_mut(&params.prev_id) {
            prev.size = Some(new_prev);
        }
        if let Some(next) = self.nodes.get_mut(&params.next_id) {
            next.size = Some(new_next);
        }

        // A fixed-size change redistributes space among *all* flexible siblings.
        self.emit_subtree_resize(&params.parent_id);
        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        true
    }

    /// Double-click reset: split the pair's own space evenly.
    ///
    /// For two weighted items each side gets the pair's average weight, so other siblings are
    /// unaffected. Mixed pairs fall back to an even 50/50 weight split.
    pub fn reset_splitter(&mut self, parent_id: &NodeId, prev_id: &NodeId, next_id: &NodeId) -> bool {
        if !self.are_adjacent_siblings(parent_id, prev_id, next_id) {
            return false;
        }
        let (Some(prev), Some(next)) = (self.nodes.get(prev_id), self.nodes.get(next_id)) else {
            return false;
        };
        if prev.is_minimized() || next.is_minimized() {
            return false;
        }
        let (new_prev, new_next) = match (prev.size, next.size) {
            (Some(SizeSpec::Weight(pw)), Some(SizeSpec::Weight(nw))) => {
                let avg = (pw + nw) * 0.5;
                (avg, avg)
            }
            _ => (50.0, 50.0),
        };
        if let Some(prev) = self.nodes.get_mut(prev_id) {
            prev.size = Some(SizeSpec::Weight(new_prev));
        }
        if let Some(next) = self.nodes.get_mut(next_id) {
            next.size = Some(SizeSpec::Weight(new_next));
        }
        self.update_subtree_layout(parent_id);
        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        true
    }

    pub(super) fn are_adjacent_siblings(&self, parent_id: &NodeId, prev_id: &NodeId, next_id: &NodeId) -> bool {
        let Some(parent) = self.nodes.get(parent_id) else {
            return false;
        };
        if !matches!(parent.kind, NodeKind::Row | NodeKind::Column) {
            return false;
        }
        parent
            .children
            .windows(2)
            .any(|pair| &pair[0] == prev_id && &pair[1] == next_id)
    }

    pub(super) fn emit_subtree_resize(&mut self, node_id: &NodeId) {
        let (is_stack, children) = match self.nodes.get(node_id) {
            Some(n) => (matches!(n.kind, NodeKind::Stack(_)), n.children.clone()),
            None => return,
        };
        if is_stack {
            self.emit_stack_resize(node_id);
        } else {
            for cid in children {
                self.emit_subtree_resize(&cid);
            }
        }
    }

}
