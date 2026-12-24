use std::collections::HashSet;

use crate::events::LayoutEvent;
use crate::node::{ComponentData, LayoutNode, NodeKind, StackData};
use crate::types::{
    DimensionConstraint, ItemConfig, ItemType, LayoutConfig, NodeId, SizeSpec, TabPosition,
};

use super::LayoutEngine;

impl LayoutEngine {
    pub(super) fn validate_item_config(cfg: &ItemConfig) -> Result<(), String> {
        let size_ok = match cfg.size {
            Some(SizeSpec::Weight(v) | SizeSpec::Px(v) | SizeSpec::Percent(v)) => v.is_finite(),
            None => true,
        };
        if !size_ok {
            return Err("Item has non-finite size".to_string());
        }
        let constraint_ok = |c: Option<DimensionConstraint>| match c {
            Some(DimensionConstraint::Px(v) | DimensionConstraint::Percent(v)) => v.is_finite(),
            Some(DimensionConstraint::Zero) | None => true,
        };
        if !constraint_ok(cfg.min_width) || !constraint_ok(cfg.min_height) {
            return Err("Item has non-finite minimum constraint".to_string());
        }

        match cfg.item_type {
            ItemType::Stack => {
                for child in &cfg.content {
                    if child.item_type != ItemType::Component {
                        return Err(format!(
                            "Stack cannot contain {:?} child",
                            child.item_type
                        ));
                    }
                    Self::validate_item_config(child)?;
                }
                Ok(())
            }
            ItemType::Component => {
                if !cfg.content.is_empty() {
                    return Err("Component cannot have children".to_string());
                }
                Ok(())
            }
            ItemType::Row | ItemType::Column => {
                for child in &cfg.content {
                    Self::validate_item_config(child)?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn wrap_bare_component(comp_cfg: &ItemConfig) -> ItemConfig {
        let mut inner = comp_cfg.clone();
        inner.size = None;
        inner.min_width = None;
        inner.min_height = None;

        let mut stack = ItemConfig::stack(vec![inner]);
        stack.size = comp_cfg.size;
        stack.min_width = comp_cfg.min_width;
        stack.min_height = comp_cfg.min_height;
        stack.tab_position = comp_cfg.tab_position;
        stack
    }

    pub fn load_layout(&mut self, config: LayoutConfig) -> Result<(), String> {
        if let Some(root_cfg) = config.content.first() {
            Self::validate_item_config(root_cfg)?;
        }

        // Destroy existing component nodes cleanly
        let existing_components: Vec<NodeId> = self
            .nodes
            .iter()
            .filter(|&(_, n)| matches!(n.kind, NodeKind::Component(_)))
            .map(|(id, _)| id.clone())
            .collect();
        for comp_id in existing_components {
            self.emit_component_teardown(&comp_id);
        }

        self.nodes.clear();
        self.root = None;
        self.active_stack = None;
        self.popouts.clear();

        if let Some(settings) = config.settings {
            self.settings = settings;
        }

        if config.content.is_empty() {
            self.pending_events.push(LayoutEvent::StateChanged);
            self.debug_check_invariants();
            return Ok(());
        }

        let root_cfg = &config.content[0];
        let root_id = if root_cfg.item_type == ItemType::Component {
            let wrapped = Self::wrap_bare_component(root_cfg);
            self.build_subtree(&wrapped, None)?
        } else {
            self.build_subtree(root_cfg, None)?
        };
        self.root = Some(root_id);

        // Enforce maximize/minimize exclusivity on loaded stacks.
        let stacks = self.get_all_stacks();
        let mut seen_maximized = false;
        for sid in stacks {
            if let Some(stack) = self.nodes.get_mut(&sid).and_then(|n| n.as_stack_mut())
                && stack.is_maximized
            {
                if seen_maximized {
                    stack.is_maximized = false;
                } else {
                    seen_maximized = true;
                    stack.is_minimized = false;
                }
            }
        }

        self.update_all_layouts();

        // Set first non-popout stack as active stack if available
        if let Some(first_stack) = self.get_all_stacks().into_iter().next() {
            self.set_active_stack_internal(Some(first_stack));
        }

        self.pending_events.push(LayoutEvent::StateChanged);
        self.debug_check_invariants();
        Ok(())
    }

    pub(super) fn build_subtree(
        &mut self,
        cfg: &ItemConfig,
        parent: Option<NodeId>,
    ) -> Result<NodeId, String> {
        let mut id = cfg
            .id
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| NodeId(s.clone()))
            .unwrap_or_else(NodeId::generate);
        while self.nodes.contains_key(&id) {
            id = NodeId::generate();
        }

        let kind = match cfg.item_type {
            ItemType::Row => NodeKind::Row,
            ItemType::Column => NodeKind::Column,
            ItemType::Stack => {
                let mut active_idx = cfg.active_child_index;
                if !cfg.content.is_empty() && active_idx >= cfg.content.len() {
                    active_idx = cfg.content.len() - 1;
                }
                NodeKind::Stack(StackData {
                    active_child_index: active_idx,
                    tab_position: cfg.tab_position.unwrap_or(TabPosition::Top),
                    is_minimized: cfg.minimized,
                    is_maximized: cfg.is_maximized,
                    display_minimize_button: cfg.display_minimize_button,
                    display_maximize_button: cfg.display_maximize_button,
                    display_close_button: cfg.display_close_button,
                    display_popout_button: cfg.display_popout_button,
                    prevent_empty_closure: cfg.prevent_empty_closure,
                    disable_split: cfg.disable_split,
                    disabled_split_directions: crate::types::dedup_split_directions(
                        cfg.disabled_split_directions.iter().copied(),
                    ),
                    disable_tab_drop: cfg.disable_tab_drop,
                    is_popout_child: false,
                })
            }
            ItemType::Component => {
                let title = cfg
                    .title
                    .clone()
                    .or_else(|| cfg.component_name.clone())
                    .unwrap_or_else(|| "Tab".to_string());
                let component_name = cfg
                    .component_name
                    .clone()
                    .unwrap_or_else(|| "generic".to_string());
                NodeKind::Component(ComponentData {
                    title,
                    component_name,
                    component_state: cfg
                        .component_state
                        .clone()
                        .unwrap_or_else(|| serde_json::json!({})),
                    is_closeable: cfg.closeable.unwrap_or(true),
                    is_active: false,
                    is_focused: false,
                    has_initialized: false,
                    preferred_tab_position: cfg.tab_position,
                })
            }
        };

        let node = LayoutNode {
            id: id.clone(),
            parent,
            children: Vec::new(),
            size: cfg.size,
            min_width: cfg.min_width,
            min_height: cfg.min_height,
            kind,
        };

        self.nodes.insert(id.clone(), node);

        if cfg.item_type == ItemType::Component {
            self.pending_events.push(LayoutEvent::ComponentCreated {
                component_id: id.clone(),
            });
            return Ok(id);
        }

        let mut child_ids = Vec::with_capacity(cfg.content.len());
        for child_cfg in &cfg.content {
            let child_id = if matches!(cfg.item_type, ItemType::Row | ItemType::Column)
                && child_cfg.item_type == ItemType::Component
            {
                let wrapped = Self::wrap_bare_component(child_cfg);
                self.build_subtree(&wrapped, Some(id.clone()))?
            } else {
                self.build_subtree(child_cfg, Some(id.clone()))?
            };
            child_ids.push(child_id);
        }

        if let Some(parent_node) = self.nodes.get_mut(&id) {
            parent_node.children = child_ids;
        }

        Ok(id)
    }

    pub fn to_config(&self) -> LayoutConfig {
        LayoutConfig {
            settings: Some(self.settings.clone()),
            content: self
                .root
                .as_ref()
                .and_then(|id| self.node_to_config(id))
                .into_iter()
                .collect(),
        }
    }

    pub(super) fn node_to_config(&self, id: &NodeId) -> Option<ItemConfig> {
        let node = self.nodes.get(id)?;
        let content: Vec<ItemConfig> = node
            .children
            .iter()
            .filter_map(|cid| self.node_to_config(cid))
            .collect();

        let mut cfg = match &node.kind {
            NodeKind::Row => ItemConfig::row(content),
            NodeKind::Column => ItemConfig::column(content),
            NodeKind::Stack(s) => {
                let mut stack_cfg = ItemConfig::stack(content);
                stack_cfg.active_child_index = s.active_child_index;
                if s.tab_position != TabPosition::Top {
                    stack_cfg.tab_position = Some(s.tab_position);
                }
                stack_cfg.minimized = s.is_minimized;
                stack_cfg.is_maximized = s.is_maximized;
                stack_cfg.display_minimize_button = s.display_minimize_button;
                stack_cfg.display_maximize_button = s.display_maximize_button;
                stack_cfg.display_close_button = s.display_close_button;
                stack_cfg.display_popout_button = s.display_popout_button;
                stack_cfg.prevent_empty_closure = s.prevent_empty_closure;
                stack_cfg.disable_split = s.disable_split;
                stack_cfg.disabled_split_directions = s.disabled_split_directions.clone();
                stack_cfg.disable_tab_drop = s.disable_tab_drop;
                stack_cfg
            }
            NodeKind::Component(c) => {
                let mut comp_cfg = ItemConfig::component(&c.component_name, &c.title);
                comp_cfg.component_state = Some(c.component_state.clone());
                if !c.is_closeable {
                    comp_cfg.closeable = Some(false);
                }
                comp_cfg
            }
        };

        cfg.id = Some(node.id.0.clone());
        cfg.size = node.size;
        cfg.min_width = node.min_width;
        cfg.min_height = node.min_height;
        Some(cfg)
    }

    /// Verify structural, sizing, lifecycle, and popout invariants across the entire arena.
    pub fn check_invariants(&self) -> Result<(), String> {
        let mut visited: HashSet<NodeId> = HashSet::new();

        if let Some(root_id) = &self.root {
            let root = self
                .nodes
                .get(root_id)
                .ok_or_else(|| format!("root {root_id} missing from nodes"))?;
            if root.parent.is_some() {
                return Err(format!("root {root_id} has parent {:?}", root.parent));
            }
            if matches!(root.kind, NodeKind::Component(_)) {
                return Err(format!("root {root_id} must not be a Component"));
            }
            if let Some(s) = root.as_stack()
                && s.is_popout_child
            {
                return Err(format!("root stack {root_id} marked is_popout_child"));
            }
            self.check_subtree_invariants(root_id, None, false, &mut visited)?;
        }

        let mut popout_stacks: HashSet<NodeId> = HashSet::new();
        for (pid, rec) in &self.popouts {
            if pid != &rec.popout_id {
                return Err(format!(
                    "popout key {pid} != record.popout_id {}",
                    rec.popout_id
                ));
            }
            if !popout_stacks.insert(rec.stack_id.clone()) {
                return Err(format!("duplicate popout stack_id {}", rec.stack_id));
            }
            let node = self
                .nodes
                .get(&rec.stack_id)
                .ok_or_else(|| format!("popout stack {} missing from nodes", rec.stack_id))?;
            if node.parent.is_some() {
                return Err(format!(
                    "popout stack {} has non-None parent {:?}",
                    rec.stack_id, node.parent
                ));
            }
            let Some(s) = node.as_stack() else {
                return Err(format!("popout node {} is not a Stack", rec.stack_id));
            };
            if !s.is_popout_child {
                return Err(format!(
                    "popout stack {} is missing is_popout_child = true",
                    rec.stack_id
                ));
            }
            self.check_subtree_invariants(&rec.stack_id, None, true, &mut visited)?;
        }

        if visited.len() != self.nodes.len() {
            let orphan_count = self.nodes.len().saturating_sub(visited.len());
            return Err(format!(
                "arena contains {orphan_count} orphan node(s) unreachable from root or popouts"
            ));
        }

        if let Some(active_id) = &self.active_stack
            && self.get_stack_by_id(active_id).is_none()
        {
            return Err(format!(
                "active_stack {active_id} does not reference a valid Stack"
            ));
        }

        let max_count = self
            .get_all_stacks()
            .into_iter()
            .filter(|sid| self.nodes.get(sid).is_some_and(|n| n.is_maximized()))
            .count();
        if max_count > 1 {
            return Err(format!(
                "expected at most 1 maximized stack, found {max_count}"
            ));
        }

        Ok(())
    }

    pub(super) fn check_subtree_invariants(
        &self,
        node_id: &NodeId,
        expected_parent: Option<&NodeId>,
        in_popout: bool,
        visited: &mut HashSet<NodeId>,
    ) -> Result<(), String> {
        let node = self
            .nodes
            .get(node_id)
            .ok_or_else(|| format!("node {node_id} missing from nodes"))?;
        if !visited.insert(node_id.clone()) {
            return Err(format!("cycle or shared child detected at {node_id}"));
        }
        if node.parent.as_ref() != expected_parent {
            return Err(format!(
                "parent mismatch on {node_id}: expected {expected_parent:?}, got {:?}",
                node.parent
            ));
        }

        match &node.kind {
            NodeKind::Row | NodeKind::Column => {
                if in_popout {
                    return Err(format!("container {node_id} cannot live inside a popout"));
                }
                let mut weight_sum = 0.0;
                let mut has_weights = false;
                for cid in &node.children {
                    let child = self.nodes.get(cid).ok_or_else(|| {
                        format!("container {node_id} references missing child {cid}")
                    })?;
                    if matches!(child.kind, NodeKind::Component(_)) {
                        return Err(format!(
                            "container {node_id} directly holds Component {cid}"
                        ));
                    }
                    if child.as_stack().is_some_and(|s| s.is_popout_child) {
                        return Err(format!(
                            "container {node_id} holds popout stack {cid}"
                        ));
                    }
                    let size = child.size.ok_or_else(|| {
                        format!("child {cid} of container {node_id} has size None")
                    })?;
                    match size {
                        SizeSpec::Weight(w) => {
                            if !w.is_finite() || w < 0.0 {
                                return Err(format!("child {cid} has invalid weight {w}"));
                            }
                            has_weights = true;
                            weight_sum += w;
                        }
                        SizeSpec::Px(v) => {
                            if !v.is_finite() || v < 0.0 {
                                return Err(format!("child {cid} has invalid px size {v}"));
                            }
                        }
                        SizeSpec::Percent(p) => {
                            if !p.is_finite() || p < 0.0 {
                                return Err(format!("child {cid} has invalid percent size {p}"));
                            }
                        }
                    }
                    self.check_subtree_invariants(cid, Some(node_id), false, visited)?;
                }
                if has_weights && (weight_sum - 100.0).abs() > 1.0 + 1e-4 {
                    return Err(format!(
                        "container {node_id} weights sum to {weight_sum}, expected ~100"
                    ));
                }
            }
            NodeKind::Stack(s) => {
                if s.is_popout_child != in_popout {
                    return Err(format!(
                        "stack {node_id} is_popout_child={} in_popout={in_popout}",
                        s.is_popout_child
                    ));
                }
                if s.is_minimized && s.is_maximized {
                    return Err(format!(
                        "stack {node_id} is simultaneously minimized and maximized"
                    ));
                }
                if node.children.is_empty() {
                    if s.active_child_index != 0 {
                        return Err(format!(
                            "empty stack {node_id} has non-zero active_child_index {}",
                            s.active_child_index
                        ));
                    }
                } else if s.active_child_index >= node.children.len() {
                    return Err(format!(
                        "stack {node_id} active_child_index {} out of bounds (len={})",
                        s.active_child_index,
                        node.children.len()
                    ));
                }
                let is_stack_focused = self.active_stack.as_ref() == Some(node_id);
                for (idx, cid) in node.children.iter().enumerate() {
                    self.check_subtree_invariants(cid, Some(node_id), in_popout, visited)?;
                    let comp = self
                        .nodes
                        .get(cid)
                        .and_then(|n| n.as_component())
                        .ok_or_else(|| {
                            format!("stack {node_id} child {cid} is not a Component")
                        })?;
                    let expected_active = idx == s.active_child_index;
                    let expected_focused = expected_active && is_stack_focused;
                    if comp.is_active != expected_active {
                        return Err(format!(
                            "component {cid} is_active={} expected {expected_active}",
                            comp.is_active
                        ));
                    }
                    if comp.is_focused != expected_focused {
                        return Err(format!(
                            "component {cid} is_focused={} expected {expected_focused}",
                            comp.is_focused
                        ));
                    }
                }
            }
            NodeKind::Component(_) => {
                let Some(parent_id) = expected_parent else {
                    return Err(format!("component {node_id} cannot have None parent"));
                };
                if self.get_stack_by_id(parent_id).is_none() {
                    return Err(format!(
                        "component {node_id} parent {parent_id} is not a Stack"
                    ));
                }
                if !node.children.is_empty() {
                    return Err(format!("component {node_id} must not have children"));
                }
            }
        }

        Ok(())
    }

    pub(super) fn debug_check_invariants(&self) {
        #[cfg(debug_assertions)]
        if let Err(err) = self.check_invariants() {
            panic!("LayoutEngine invariant violated: {err}");
        }
    }
}

