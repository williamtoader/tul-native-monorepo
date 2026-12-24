use crate::events::LayoutEvent;
use crate::geometry::{DropEdge, DropTarget};
use crate::node::{LayoutNode, NodeKind, StackData};
use crate::types::{ItemConfig, ItemType, NodeId, SizeSpec, TabPosition};

use super::{DragPayload, LayoutEngine, PopoutRecord};

impl LayoutEngine {
    pub fn set_active_stack(&mut self, stack_id: Option<NodeId>) {
        self.set_active_stack_internal(stack_id);
        self.debug_check_invariants();
    }

    pub(super) fn set_active_stack_internal(&mut self, stack_id: Option<NodeId>) {
        if let Some(ref id) = stack_id
            && self.get_stack_by_id(id).is_none()
        {
            return;
        }
        if self.active_stack == stack_id {
            return;
        }

        if let Some(old_id) = self.active_stack.clone()
            && let Some(old_stack) = self.nodes.get(&old_id)
            && let Some(s) = old_stack.as_stack()
            && let Some(old_comp_id) = old_stack.children.get(s.active_child_index).cloned()
            && let Some(old_comp_node) = self.nodes.get_mut(&old_comp_id)
            && let Some(comp) = old_comp_node.as_component_mut()
            && comp.is_focused
        {
            comp.is_focused = false;
            self.pending_events.push(LayoutEvent::Defocus {
                component_id: old_comp_id,
            });
        }

        self.active_stack = stack_id.clone();

        if let Some(new_id) = stack_id
            && let Some(new_stack) = self.nodes.get(&new_id)
            && let Some(s) = new_stack.as_stack()
            && let Some(new_comp_id) = new_stack.children.get(s.active_child_index).cloned()
            && let Some(new_comp_node) = self.nodes.get_mut(&new_comp_id)
            && let Some(comp) = new_comp_node.as_component_mut()
            && comp.is_active
            && !comp.is_focused
        {
            comp.is_focused = true;
            self.pending_events.push(LayoutEvent::Focus {
                component_id: new_comp_id,
            });
        }
    }

    pub fn set_active_tab(&mut self, stack_id: &NodeId, index: usize) -> bool {
        let changed = self.set_active_tab_internal(stack_id, index);
        if changed {
            self.debug_check_invariants();
        }
        changed
    }

    pub(super) fn set_active_tab_internal(&mut self, stack_id: &NodeId, index: usize) -> bool {
        let (len, was_minimized) = match self.nodes.get(stack_id) {
            Some(n) => match n.as_stack() {
                Some(s) => (n.children.len(), s.is_minimized),
                None => return false,
            },
            None => return false,
        };
        if len == 0 {
            return false;
        }
        let target_idx = index.min(len - 1);

        if let Some(n) = self.nodes.get_mut(stack_id)
            && let Some(s) = n.as_stack_mut()
        {
            s.active_child_index = target_idx;
        }

        if was_minimized {
            self.toggle_minimize_internal(stack_id);
        } else {
            self.sync_stack_active_child(stack_id);
        }

        self.pending_events.push(LayoutEvent::StackChanged {
            stack_id: stack_id.clone(),
        });
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub fn toggle_minimize(&mut self, stack_id: &NodeId) -> bool {
        let changed = self.toggle_minimize_internal(stack_id);
        if changed {
            self.debug_check_invariants();
        }
        changed
    }

    pub(super) fn toggle_minimize_internal(&mut self, stack_id: &NodeId) -> bool {
        let (was_maximized, is_popout) = match self.nodes.get(stack_id).and_then(|n| n.as_stack()) {
            Some(s) => (s.is_maximized, s.is_popout_child),
            None => return false,
        };
        if is_popout {
            return false;
        }
        if was_maximized {
            self.toggle_maximize_internal(stack_id);
        }

        let Some(node) = self.nodes.get_mut(stack_id) else {
            return false;
        };
        let Some(stack) = node.as_stack_mut() else {
            return false;
        };
        stack.is_minimized = !stack.is_minimized;

        let parent_id = node.parent.clone();
        if let Some(pid) = parent_id {
            self.update_subtree_layout(&pid);
        } else {
            self.update_subtree_layout(stack_id);
        }
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub fn toggle_maximize(&mut self, stack_id: &NodeId) -> bool {
        let changed = self.toggle_maximize_internal(stack_id);
        if changed {
            self.debug_check_invariants();
        }
        changed
    }

    pub(super) fn toggle_maximize_internal(&mut self, stack_id: &NodeId) -> bool {
        let (was_minimized, was_maximized, is_popout) =
            match self.nodes.get(stack_id).and_then(|n| n.as_stack()) {
                Some(s) => (s.is_minimized, s.is_maximized, s.is_popout_child),
                None => return false,
            };
        if is_popout {
            return false;
        }
        if was_minimized {
            self.toggle_minimize_internal(stack_id);
        }

        if !was_maximized {
            for (nid, node) in &mut self.nodes {
                if nid != stack_id
                    && let Some(other) = node.as_stack_mut()
                    && !other.is_popout_child
                {
                    other.is_maximized = false;
                }
            }
        }

        let Some(node) = self.nodes.get_mut(stack_id) else {
            return false;
        };
        let Some(stack) = node.as_stack_mut() else {
            return false;
        };
        stack.is_maximized = !was_maximized;

        if !was_maximized {
            self.emit_stack_resize(stack_id);
        } else if let Some(root_id) = self.root.clone() {
            self.emit_subtree_resize(&root_id);
        }
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub fn add_component(&mut self, stack_id: Option<&NodeId>, config: ItemConfig) -> Option<NodeId> {
        if config.item_type != ItemType::Component || !config.content.is_empty() {
            return None;
        }
        let target_stack_id = stack_id
            .filter(|id| self.get_stack_by_id(id).is_some())
            .cloned()
            .or_else(|| self.active_stack.clone())
            .or_else(|| self.get_all_stacks().into_iter().next())?;

        let comp_id = self.build_subtree(&config, Some(target_stack_id.clone())).ok()?;
        let new_idx = {
            let stack = self.nodes.get_mut(&target_stack_id)?;
            stack.children.push(comp_id.clone());
            let idx = stack.children.len() - 1;
            if let Some(s) = stack.as_stack_mut() {
                s.active_child_index = idx;
            }
            idx
        };

        self.set_active_stack_internal(Some(target_stack_id.clone()));
        self.set_active_tab_internal(&target_stack_id, new_idx);
        self.update_all_layouts();
        self.debug_check_invariants();
        Some(comp_id)
    }

    pub fn set_component_state(&mut self, comp_id: &NodeId, patch: serde_json::Value) -> bool {
        let Some(node) = self.nodes.get_mut(comp_id) else {
            return false;
        };
        let Some(comp) = node.as_component_mut() else {
            return false;
        };
        match (&mut comp.component_state, patch) {
            (serde_json::Value::Object(existing), serde_json::Value::Object(updates)) => {
                for (k, v) in updates {
                    existing.insert(k, v);
                }
            }
            (existing, new_val) => {
                *existing = new_val;
            }
        }
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub fn set_component_title(&mut self, comp_id: &NodeId, title: impl Into<String>) -> bool {
        let Some(node) = self.nodes.get_mut(comp_id) else {
            return false;
        };
        let Some(comp) = node.as_component_mut() else {
            return false;
        };
        comp.title = title.into();
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub fn find_stack_for_component(&self, comp_id: &NodeId) -> Option<NodeId> {
        let parent_id = self.nodes.get(comp_id)?.parent.as_ref()?;
        self.get_stack_by_id(parent_id)?;
        Some(parent_id.clone())
    }

    pub fn find_first_stack_with_component_type(&self, component_type: &str) -> Option<NodeId> {
        for stack_id in self.get_all_stacks() {
            let Some(stack) = self.nodes.get(&stack_id) else {
                continue;
            };
            let has_match = stack.children.iter().any(|cid| {
                self.nodes
                    .get(cid)
                    .and_then(|n| n.as_component())
                    .is_some_and(|c| c.component_name == component_type)
            });
            if has_match {
                return Some(stack_id);
            }
        }
        None
    }

    pub fn close_component(&mut self, comp_id: &NodeId) -> bool {
        let (is_closeable, parent_id) = match self.nodes.get(comp_id) {
            Some(n) => match n.as_component() {
                Some(c) => (c.is_closeable, n.parent.clone()),
                None => return false,
            },
            None => return false,
        };
        if !is_closeable {
            return false;
        }
        self.pending_events.push(LayoutEvent::BeforeClose {
            component_id: comp_id.clone(),
        });
        if let Some(hook) = &self.before_close_hook
            && !hook(comp_id)
        {
            return false;
        }

        self.emit_component_teardown(comp_id);
        self.nodes.remove(comp_id);

        if let Some(pid) = parent_id {
            let mut removed_idx = None;
            if let Some(parent) = self.nodes.get_mut(&pid) {
                if let Some(idx) = parent.children.iter().position(|c| c == comp_id) {
                    parent.children.remove(idx);
                    removed_idx = Some(idx);
                }
                let remaining = parent.children.len();
                if let Some(stack) = parent.as_stack_mut()
                    && let Some(idx) = removed_idx
                {
                    if remaining == 0 {
                        stack.active_child_index = 0;
                    } else if idx < stack.active_child_index {
                        stack.active_child_index -= 1;
                    } else if idx == stack.active_child_index {
                        stack.active_child_index = idx.saturating_sub(1);
                    }
                    if remaining > 0 {
                        stack.active_child_index = stack.active_child_index.min(remaining - 1);
                    }
                }
            }

            let is_empty = self
                .nodes
                .get(&pid)
                .is_some_and(|p| p.children.is_empty());
            if is_empty {
                self.cleanup_empty_stack_internal(&pid);
            } else {
                self.update_subtree_layout(&pid);
            }
        }

        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        true
    }

    pub fn close_other_tabs(&mut self, stack_id: &NodeId, keep_comp_id: &NodeId) {
        let to_close: Vec<NodeId> = match self.nodes.get(stack_id) {
            Some(s) => s
                .children
                .iter()
                .filter(|cid| *cid != keep_comp_id)
                .filter(|cid| {
                    self.nodes
                        .get(cid)
                        .and_then(|n| n.as_component())
                        .is_some_and(|c| c.is_closeable)
                })
                .cloned()
                .collect(),
            None => return,
        };
        for cid in to_close {
            self.close_component(&cid);
        }
    }

    pub fn close_all_tabs(&mut self, stack_id: &NodeId) {
        let to_close: Vec<NodeId> = match self.nodes.get(stack_id) {
            Some(s) => s
                .children
                .iter()
                .filter(|cid| {
                    self.nodes
                        .get(cid)
                        .and_then(|n| n.as_component())
                        .is_some_and(|c| c.is_closeable)
                })
                .cloned()
                .collect(),
            None => return,
        };
        for cid in to_close {
            if !self.close_component(&cid) {
                break;
            }
        }
    }

    /// Close stack button behavior: closes closeable tabs, and destroys stack if empty and not persistent.
    pub fn close_stack(&mut self, stack_id: &NodeId) {
        self.close_all_tabs(stack_id);
        let can_cleanup = self
            .nodes
            .get(stack_id)
            .is_some_and(|n| n.children.is_empty());
        if can_cleanup {
            self.cleanup_empty_stack(stack_id);
        }
    }

    pub(super) fn emit_component_teardown(&mut self, comp_id: &NodeId) {
        if let Some(node) = self.nodes.get_mut(comp_id)
            && let Some(comp) = node.as_component_mut()
        {
            if comp.is_focused {
                comp.is_focused = false;
                self.pending_events.push(LayoutEvent::Defocus {
                    component_id: comp_id.clone(),
                });
            }
            if comp.is_active {
                comp.is_active = false;
                self.pending_events.push(LayoutEvent::Inactive {
                    component_id: comp_id.clone(),
                });
            }
        }
        self.pending_events.push(LayoutEvent::Destroy {
            component_id: comp_id.clone(),
        });
    }

    pub fn cleanup_empty_stack(&mut self, item_id: &NodeId) {
        self.cleanup_empty_stack_internal(item_id);
        self.debug_check_invariants();
    }

    pub(super) fn cleanup_empty_stack_internal(&mut self, item_id: &NodeId) {
        let Some(node) = self.nodes.get(item_id).cloned() else {
            return;
        };
        if let NodeKind::Stack(ref s) = node.kind
            && s.is_popout_child
            && node.children.is_empty()
        {
            if let Some(popout_id) = self
                .popouts
                .iter()
                .find_map(|(pid, rec)| (&rec.stack_id == item_id).then(|| pid.clone()))
            {
                self.restore_popout_internal(&popout_id, true);
            }
            return;
        }
        if let NodeKind::Stack(ref s) = node.kind
            && s.prevent_empty_closure
        {
            return;
        }

        if self.active_stack.as_ref() == Some(item_id) {
            self.set_active_stack_internal(None);
        }

        let Some(parent_id) = node.parent.clone() else {
            if self.root.as_ref() == Some(item_id) && node.children.is_empty() {
                self.nodes.remove(item_id);
                self.root = None;
            }
            return;
        };

        // Detach item from parent and remove empty item node
        if let Some(parent) = self.nodes.get_mut(&parent_id) {
            parent.children.retain(|c| c != item_id);
        }
        self.nodes.remove(item_id);

        let parent_snapshot = match self.nodes.get(&parent_id).cloned() {
            Some(p) => p,
            None => return,
        };

        if parent_snapshot.children.is_empty() {
            self.cleanup_empty_stack_internal(&parent_id);
        } else if parent_snapshot.children.len() == 1
            && self.root.as_ref() != Some(&parent_id)
        {
            let single_child_id = parent_snapshot.children[0].clone();
            if let Some(grandparent_id) = parent_snapshot.parent.clone() {
                if let Some(child_node) = self.nodes.get_mut(&single_child_id) {
                    child_node.size = parent_snapshot.size;
                    child_node.parent = Some(grandparent_id.clone());
                }
                if let Some(gp) = self.nodes.get_mut(&grandparent_id)
                    && let Some(idx) = gp.children.iter().position(|c| c == &parent_id)
                {
                    gp.children[idx] = single_child_id;
                }
                self.nodes.remove(&parent_id);
                self.update_subtree_layout(&grandparent_id);
            } else {
                // Parent was root, promote single child
                if let Some(child_node) = self.nodes.get_mut(&single_child_id) {
                    child_node.parent = None;
                }
                self.nodes.remove(&parent_id);
                self.root = Some(single_child_id.clone());
                self.update_subtree_layout(&single_child_id);
            }
        } else {
            self.update_subtree_layout(&parent_id);
        }
    }

    /// Execute a drag-and-drop operation, preserving component `NodeId` & state when moving tabs.
    pub fn execute_drop(&mut self, payload: DragPayload, target: DropTarget) -> Option<NodeId> {
        match &target {
            DropTarget::EmptyRoot => {
                if self.root.is_some() {
                    return None;
                }
            }
            DropTarget::Stack { stack_id, edge } => {
                let target_stack = self.get_stack_by_id(stack_id)?;
                let target_stack_data = target_stack.as_stack()?;
                let is_popout = target_stack_data.is_popout_child;
                let is_same_stack = matches!(
                    &payload,
                    DragPayload::ExistingTab { source_stack_id, .. } if source_stack_id == stack_id
                );
                match edge {
                    DropEdge::Top | DropEdge::Bottom | DropEdge::Left | DropEdge::Right => {
                        if !target_stack_data.is_edge_split_allowed(*edge) {
                            return None;
                        }
                    }
                    DropEdge::Center | DropEdge::TabInsert { .. } => {
                        if !target_stack_data.allows_tab_drop(is_same_stack) {
                            return None;
                        }
                    }
                }
                if !is_popout
                    && let Some(max_id) = self.find_maximized_stack()
                    && (stack_id != &max_id || !matches!(edge, DropEdge::TabInsert { .. }))
                {
                    return None;
                }
                match &payload {
                    DragPayload::ExistingTab {
                        source_stack_id, ..
                    } => {
                        if is_popout {
                            let allowed = match edge {
                                DropEdge::TabInsert { .. } => true,
                                DropEdge::Center => source_stack_id != stack_id,
                                DropEdge::Top
                                | DropEdge::Bottom
                                | DropEdge::Left
                                | DropEdge::Right => false,
                            };
                            if !allowed {
                                return None;
                            }
                        }
                        if source_stack_id == stack_id && target_stack.children.len() <= 1 {
                            return None;
                        }
                    }
                    DragPayload::ExternalConfig(_) => {
                        if is_popout
                            && !matches!(edge, DropEdge::TabInsert { .. } | DropEdge::Center)
                        {
                            return None;
                        }
                    }
                }
            }
        }

        match &payload {
            DragPayload::ExistingTab {
                component_id,
                source_stack_id,
            } => {
                let source_has_comp = self
                    .get_stack_by_id(source_stack_id)
                    .is_some_and(|s| s.children.contains(component_id));
                let comp_owned_by_source = self
                    .get_component_by_id(component_id)
                    .is_some_and(|c| c.parent.as_ref() == Some(source_stack_id));
                if !source_has_comp || !comp_owned_by_source {
                    return None;
                }
            }
            DragPayload::ExternalConfig(cfg) => {
                if cfg.item_type != ItemType::Component
                    || !cfg.content.is_empty()
                    || Self::validate_item_config(cfg).is_err()
                {
                    return None;
                }
            }
        }

        // Acquire component NodeId: either detach existing node without destroying it, or build new
        let (comp_id, tab_position_hint, adjust_idx, moved_from_stack) = match payload {
            DragPayload::ExistingTab {
                component_id,
                source_stack_id,
            } => {
                let target_stack_opt = match &target {
                    DropTarget::Stack { stack_id, .. } => Some(stack_id.clone()),
                    DropTarget::EmptyRoot => None,
                };
                self.pending_events.push(LayoutEvent::WillMove {
                    component_id: component_id.clone(),
                    source_stack: source_stack_id.clone(),
                    target_stack: target_stack_opt,
                });

                let mut adjust = false;
                if let Some(src_stack) = self.nodes.get_mut(&source_stack_id)
                    && let Some(old_idx) = src_stack.children.iter().position(|c| c == &component_id)
                {
                    if let DropTarget::Stack {
                        stack_id,
                        edge: DropEdge::TabInsert { index },
                    } = &target
                        && stack_id == &source_stack_id
                        && old_idx < *index
                    {
                        adjust = true;
                    }
                    src_stack.children.remove(old_idx);
                    let remaining = src_stack.children.len();
                    if let Some(s) = src_stack.as_stack_mut() {
                        if remaining == 0 {
                            s.active_child_index = 0;
                        } else if old_idx < s.active_child_index {
                            s.active_child_index -= 1;
                        } else if old_idx == s.active_child_index {
                            s.active_child_index = old_idx.saturating_sub(1);
                        }
                        if remaining > 0 {
                            s.active_child_index = s.active_child_index.min(remaining - 1);
                        }
                    }
                }
                if let Some(comp_node) = self.nodes.get_mut(&component_id) {
                    comp_node.parent = None;
                }

                let src_empty = self
                    .nodes
                    .get(&source_stack_id)
                    .is_some_and(|s| s.children.is_empty());
                if src_empty {
                    // Only cleanup if it's NOT the target stack itself (already guarded above)
                    self.cleanup_empty_stack_internal(&source_stack_id);
                }

                let hint = self
                    .nodes
                    .get(&component_id)
                    .and_then(|n| n.as_component())
                    .and_then(|c| c.preferred_tab_position);

                (component_id, hint, adjust, Some(source_stack_id))
            }
            DragPayload::ExternalConfig(cfg) => {
                let hint = cfg.tab_position;
                let comp_id = self.build_subtree(&cfg, None).ok()?;
                (comp_id, hint, false, None)
            }
        };

        let target_stack_id = match target {
            DropTarget::EmptyRoot => {
                let row_id = self.create_container_node(NodeKind::Row, None, None);
                let stack_id = self.create_stack_node(
                    tab_position_hint.unwrap_or(TabPosition::Top),
                    Some(row_id.clone()),
                    Some(SizeSpec::Weight(100.0)),
                );
                self.attach_child(&row_id, &stack_id, None);
                self.attach_child(&stack_id, &comp_id, None);
                self.root = Some(row_id);
                stack_id
            }
            DropTarget::Stack { stack_id, edge } => match edge {
                DropEdge::Center => {
                    self.attach_child(&stack_id, &comp_id, None);
                    let idx = self
                        .nodes
                        .get(&stack_id)
                        .map_or(0, |s| s.children.len().saturating_sub(1));
                    if let Some(s) = self.nodes.get_mut(&stack_id).and_then(|n| n.as_stack_mut()) {
                        s.active_child_index = idx;
                    }
                    stack_id
                }
                DropEdge::TabInsert { index } => {
                    let mut insert_idx = index;
                    if adjust_idx && insert_idx > 0 {
                        insert_idx -= 1;
                    }
                    let current_len = self
                        .nodes
                        .get(&stack_id)
                        .map_or(0, |s| s.children.len());
                    let clamped_idx = insert_idx.min(current_len);
                    self.attach_child(&stack_id, &comp_id, Some(clamped_idx));
                    if let Some(s) = self.nodes.get_mut(&stack_id).and_then(|n| n.as_stack_mut()) {
                        s.active_child_index = clamped_idx;
                    }
                    stack_id
                }
                DropEdge::Top | DropEdge::Bottom | DropEdge::Left | DropEdge::Right => {
                    let is_horiz = matches!(edge, DropEdge::Left | DropEdge::Right);
                    let is_first = matches!(edge, DropEdge::Left | DropEdge::Top);
                    let target_parent_id = self.nodes.get(&stack_id).and_then(|n| n.parent.clone());
                    let parent_matches_axis = target_parent_id.as_ref().is_some_and(|pid| {
                        self.nodes.get(pid).is_some_and(|p| {
                            (is_horiz && matches!(p.kind, NodeKind::Row))
                                || (!is_horiz && matches!(p.kind, NodeKind::Column))
                        })
                    });

                    let new_stack_id = self.create_stack_node(
                        tab_position_hint.unwrap_or(TabPosition::Top),
                        None,
                        None,
                    );
                    self.attach_child(&new_stack_id, &comp_id, None);

                    if parent_matches_axis {
                        let parent_id = target_parent_id.expect("checked parent_matches_axis");
                        let target_idx = self
                            .nodes
                            .get(&parent_id)
                            .and_then(|p| p.children.iter().position(|c| c == &stack_id))
                            .unwrap_or(0);
                        let target_size = self
                            .nodes
                            .get(&stack_id)
                            .and_then(|n| n.size)
                            .unwrap_or(SizeSpec::Weight(50.0));
                        let half = match target_size {
                            SizeSpec::Weight(w) => SizeSpec::Weight(w * 0.5),
                            SizeSpec::Px(px) => SizeSpec::Px(px * 0.5),
                            SizeSpec::Percent(pct) => SizeSpec::Percent(pct * 0.5),
                        };
                        if let Some(target_node) = self.nodes.get_mut(&stack_id) {
                            target_node.size = Some(half);
                        }
                        if let Some(new_node) = self.nodes.get_mut(&new_stack_id) {
                            new_node.size = Some(half);
                        }
                        let insert_at = if is_first { target_idx } else { target_idx + 1 };
                        self.attach_child(&parent_id, &new_stack_id, Some(insert_at));
                    } else {
                        let wrapper_kind = if is_horiz {
                            NodeKind::Row
                        } else {
                            NodeKind::Column
                        };
                        let old_target_size =
                            self.nodes.get(&stack_id).and_then(|n| n.size);
                        let wrapper_id = self.create_container_node(
                            wrapper_kind,
                            target_parent_id.clone(),
                            old_target_size,
                        );

                        if let Some(parent_id) = target_parent_id {
                            if let Some(parent) = self.nodes.get_mut(&parent_id)
                                && let Some(idx) =
                                    parent.children.iter().position(|c| c == &stack_id)
                            {
                                parent.children[idx] = wrapper_id.clone();
                            }
                        } else {
                            self.root = Some(wrapper_id.clone());
                        }

                        if let Some(target_node) = self.nodes.get_mut(&stack_id) {
                            target_node.size = Some(SizeSpec::Weight(50.0));
                        }
                        if let Some(new_node) = self.nodes.get_mut(&new_stack_id) {
                            new_node.size = Some(SizeSpec::Weight(50.0));
                        }

                        if is_first {
                            self.attach_child(&wrapper_id, &new_stack_id, None);
                            self.attach_child(&wrapper_id, &stack_id, None);
                        } else {
                            self.attach_child(&wrapper_id, &stack_id, None);
                            self.attach_child(&wrapper_id, &new_stack_id, None);
                        }
                    }

                    new_stack_id
                }
            },
        };

        self.set_active_stack_internal(Some(target_stack_id.clone()));
        self.update_all_layouts();

        if let Some(source_stack_id) = moved_from_stack {
            self.pending_events.push(LayoutEvent::DidMove {
                component_id: comp_id.clone(),
                source_stack: source_stack_id,
                target_stack: target_stack_id,
            });
            self.pending_events.push(LayoutEvent::Move {
                component_id: comp_id.clone(),
            });
        }
        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        Some(comp_id)
    }

    pub(super) fn create_container_node(
        &mut self,
        kind: NodeKind,
        parent: Option<NodeId>,
        size: Option<SizeSpec>,
    ) -> NodeId {
        let id = NodeId::generate();
        self.nodes.insert(
            id.clone(),
            LayoutNode {
                id: id.clone(),
                parent,
                children: Vec::new(),
                size,
                min_width: None,
                min_height: None,
                kind,
            },
        );
        id
    }

    pub(super) fn create_stack_node(
        &mut self,
        tab_position: TabPosition,
        parent: Option<NodeId>,
        size: Option<SizeSpec>,
    ) -> NodeId {
        let id = NodeId::generate();
        self.nodes.insert(
            id.clone(),
            LayoutNode {
                id: id.clone(),
                parent,
                children: Vec::new(),
                size,
                min_width: None,
                min_height: None,
                kind: NodeKind::Stack(StackData {
                    tab_position,
                    ..StackData::default()
                }),
            },
        );
        id
    }

    pub(super) fn attach_child(&mut self, parent_id: &NodeId, child_id: &NodeId, index: Option<usize>) {
        if let Some(child) = self.nodes.get_mut(child_id) {
            child.parent = Some(parent_id.clone());
        }
        if let Some(parent) = self.nodes.get_mut(parent_id) {
            if let Some(idx) = index {
                let clamped = idx.min(parent.children.len());
                parent.children.insert(clamped, child_id.clone());
            } else {
                parent.children.push(child_id.clone());
            }
        }
    }

    pub fn popout_stack(&mut self, stack_id: &NodeId) -> Option<PopoutRecord> {
        if !self.settings.enable_popout {
            return None;
        }
        let stack_node = self.nodes.get(stack_id)?.clone();
        let stack_data = stack_node.as_stack()?.clone();
        if stack_node.children.is_empty() || stack_data.is_popout_child {
            return None;
        }

        let parent_id = stack_node.parent.clone();
        let (original_parent_kind, original_index, original_sibling_id, original_sibling_sizes) =
            if let Some(pid) = &parent_id
                && let Some(parent) = self.nodes.get(pid)
            {
                let idx = parent
                    .children
                    .iter()
                    .position(|c| c == stack_id)
                    .unwrap_or(0);
                let sibling_id = if idx > 0 {
                    parent.children.get(idx - 1).cloned()
                } else {
                    parent.children.get(idx + 1).cloned()
                };
                let sizes = parent
                    .children
                    .iter()
                    .filter_map(|cid| self.nodes.get(cid).map(|n| (cid.clone(), n.size)))
                    .collect();
                (Some(parent.kind.clone()), idx, sibling_id, sizes)
            } else {
                (None, 0, None, Vec::new())
            };

        // Detach without destroying stack or components.
        // Intentionally preserve a 1-child parent container (matching TulWEB PopoutManager.js)
        // so closing the popout restores it to its exact parent, index, and proportions.
        if let Some(pid) = &parent_id {
            if let Some(parent) = self.nodes.get_mut(pid) {
                parent.children.retain(|c| c != stack_id);
            }
            if let Some(stack_mut) = self.nodes.get_mut(stack_id) {
                stack_mut.parent = None;
            }
            let parent_empty = self
                .nodes
                .get(pid)
                .is_some_and(|p| p.children.is_empty());
            if parent_empty {
                self.cleanup_empty_stack_internal(pid);
            } else {
                self.update_subtree_layout(pid);
            }
        } else if self.root.as_ref() == Some(stack_id) {
            self.root = None;
        }

        if self.active_stack.as_ref() == Some(stack_id) {
            let next_active = self.get_all_stacks().into_iter().next();
            self.set_active_stack_internal(next_active);
        }

        if let Some(stack_mut) = self.nodes.get_mut(stack_id)
            && let Some(s) = stack_mut.as_stack_mut()
        {
            s.is_popout_child = true;
            s.is_minimized = false;
            s.is_maximized = true;
        }

        let popout_id = format!("popout-{}", NodeId::generate());
        let record = PopoutRecord {
            popout_id: popout_id.clone(),
            stack_id: stack_id.clone(),
            original_parent_id: parent_id,
            original_parent_kind,
            original_index,
            original_sibling_id,
            original_sibling_sizes,
            pre_popout_minimized: stack_data.is_minimized,
            pre_popout_maximized: stack_data.is_maximized,
        };
        self.popouts.insert(popout_id.clone(), record.clone());

        self.emit_stack_resize(stack_id);
        self.pending_events.push(LayoutEvent::PopoutCreated {
            popout_id: popout_id.clone(),
            stack_id: stack_id.clone(),
        });
        self.pending_events.push(LayoutEvent::PopoutReady { popout_id });
        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        Some(record)
    }

    pub fn restore_popout(&mut self, popout_id: &str, skip_reintegration: bool) -> bool {
        let ok = self.restore_popout_internal(popout_id, skip_reintegration);
        if ok {
            self.debug_check_invariants();
        }
        ok
    }

    pub(super) fn restore_popout_internal(&mut self, popout_id: &str, skip_reintegration: bool) -> bool {
        let Some(record) = self.popouts.remove(popout_id) else {
            return false;
        };
        let stack_id = record.stack_id.clone();

        if skip_reintegration {
            if self.active_stack.as_ref() == Some(&stack_id) {
                let next_active = self.get_all_stacks().into_iter().next();
                self.set_active_stack_internal(next_active);
            }
            self.destroy_subtree(&stack_id);
            self.pending_events.push(LayoutEvent::PopoutClosed {
                popout_id: popout_id.to_string(),
                stack_id,
            });
            self.pending_events.push(LayoutEvent::StateChanged);
            return true;
        }

        if self.get_stack_by_id(&stack_id).is_none() {
            return false;
        }

        let has_other_maximized = self.find_maximized_stack().is_some();
        if let Some(stack_node) = self.nodes.get_mut(&stack_id)
            && let Some(s) = stack_node.as_stack_mut()
        {
            s.is_popout_child = false;
            if record.pre_popout_maximized && !has_other_maximized {
                s.is_maximized = true;
                s.is_minimized = false;
            } else {
                s.is_maximized = false;
                s.is_minimized = record.pre_popout_minimized;
            }
        }

        let mut restored = false;

        // Priority 1: Original parent container still exists — restore exact position and sizes.
        if let Some(orig_pid) = record.original_parent_id.clone()
            && self.nodes.get(&orig_pid).is_some_and(|n| {
                matches!(n.kind, NodeKind::Row | NodeKind::Column)
            })
        {
            let len = self.nodes.get(&orig_pid).map_or(0, |p| p.children.len());
            self.attach_child(&orig_pid, &stack_id, Some(record.original_index.min(len)));
            for (cid, saved_size) in &record.original_sibling_sizes {
                if let Some(node) = self.nodes.get_mut(cid)
                    && node.parent.as_ref() == Some(&orig_pid)
                {
                    node.size = *saved_size;
                }
            }
            restored = true;
        }

        // Priority 2: Original parent was collapsed by another edit, but original sibling still exists
        // in the main tree (not itself popped out).
        if !restored
            && let Some(sibling_id) = record.original_sibling_id.clone()
            && let Some(parent_kind) = record.original_parent_kind.clone()
            && matches!(parent_kind, NodeKind::Row | NodeKind::Column)
            && let Some(sibling_snapshot) = self.nodes.get(&sibling_id).cloned()
            && (sibling_snapshot.parent.is_some() || self.root.as_ref() == Some(&sibling_id))
            && !sibling_snapshot
                .as_stack()
                .is_some_and(|s| s.is_popout_child)
        {
            let wrapper_id = self.create_container_node(
                parent_kind,
                sibling_snapshot.parent.clone(),
                sibling_snapshot.size,
            );
            if let Some(gp_id) = sibling_snapshot.parent {
                if let Some(gp) = self.nodes.get_mut(&gp_id)
                    && let Some(idx) = gp.children.iter().position(|c| c == &sibling_id)
                {
                    gp.children[idx] = wrapper_id.clone();
                }
            } else {
                self.root = Some(wrapper_id.clone());
            }

            let saved_sib_size = record
                .original_sibling_sizes
                .iter()
                .find_map(|(id, sz)| (id == &sibling_id).then_some(*sz))
                .flatten()
                .unwrap_or(SizeSpec::Weight(50.0));
            let saved_stack_size = record
                .original_sibling_sizes
                .iter()
                .find_map(|(id, sz)| (id == &stack_id).then_some(*sz))
                .flatten()
                .unwrap_or(SizeSpec::Weight(50.0));

            if let Some(sib) = self.nodes.get_mut(&sibling_id) {
                sib.size = Some(saved_sib_size);
            }
            if let Some(stk) = self.nodes.get_mut(&stack_id) {
                stk.size = Some(saved_stack_size);
            }

            if record.original_index == 0 {
                self.attach_child(&wrapper_id, &stack_id, None);
                self.attach_child(&wrapper_id, &sibling_id, None);
            } else {
                self.attach_child(&wrapper_id, &sibling_id, None);
                self.attach_child(&wrapper_id, &stack_id, None);
            }
            restored = true;
        }

        // Priority 3: Fallback to root if neither parent nor sibling exists anymore.
        if !restored {
            match self.root.clone() {
                None => {
                    let row_id = self.create_container_node(NodeKind::Row, None, None);
                    if let Some(s) = self.nodes.get_mut(&stack_id)
                        && s.size.is_none()
                    {
                        s.size = Some(SizeSpec::Weight(100.0));
                    }
                    self.attach_child(&row_id, &stack_id, None);
                    self.root = Some(row_id);
                }
                Some(root_id) => {
                    let root_is_container = self.nodes.get(&root_id).is_some_and(|n| {
                        matches!(n.kind, NodeKind::Row | NodeKind::Column)
                    });
                    if root_is_container {
                        let children = self
                            .nodes
                            .get(&root_id)
                            .map(|r| r.children.clone())
                            .unwrap_or_default();
                        for cid in children {
                            if let Some(c) = self.nodes.get_mut(&cid)
                                && let Some(SizeSpec::Weight(w)) = c.size
                            {
                                c.size = Some(SizeSpec::Weight(w * 0.8));
                            }
                        }
                        if let Some(s) = self.nodes.get_mut(&stack_id) {
                            s.size = Some(SizeSpec::Weight(50.0));
                        }
                        self.attach_child(&root_id, &stack_id, None);
                    } else {
                        let wrapper_id = self.create_container_node(NodeKind::Row, None, None);
                        if let Some(old_root) = self.nodes.get_mut(&root_id) {
                            old_root.size = Some(SizeSpec::Weight(50.0));
                        }
                        if let Some(s) = self.nodes.get_mut(&stack_id) {
                            s.size = Some(SizeSpec::Weight(50.0));
                        }
                        self.attach_child(&wrapper_id, &root_id, None);
                        self.attach_child(&wrapper_id, &stack_id, None);
                        self.root = Some(wrapper_id);
                    }
                }
            }
        }

        self.update_all_layouts();
        self.set_active_stack_internal(Some(stack_id.clone()));

        self.pending_events.push(LayoutEvent::PopoutClosed {
            popout_id: popout_id.to_string(),
            stack_id: stack_id.clone(),
        });
        self.pending_events
            .push(LayoutEvent::PopoutRestored { stack_id });
        self.pending_events.push(LayoutEvent::StateChanged);
        true
    }

    pub(super) fn destroy_subtree(&mut self, node_id: &NodeId) {
        let Some(node) = self.nodes.get(node_id).cloned() else {
            return;
        };
        for cid in node.children {
            self.destroy_subtree(&cid);
        }
        if matches!(node.kind, NodeKind::Component(_)) {
            self.emit_component_teardown(node_id);
        }
        self.nodes.remove(node_id);
    }

}
