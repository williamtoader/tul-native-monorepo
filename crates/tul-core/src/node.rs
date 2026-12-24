use crate::geometry::DropEdge;
use crate::types::{DimensionConstraint, ItemType, NodeId, SizeSpec, SplitDirection, TabPosition};

#[derive(Clone, Debug, PartialEq)]
pub struct StackData {
    pub active_child_index: usize,
    pub tab_position: TabPosition,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub display_minimize_button: bool,
    pub display_maximize_button: bool,
    pub display_close_button: bool,
    pub display_popout_button: bool,
    pub prevent_empty_closure: bool,
    pub disable_split: bool,
    pub disabled_split_directions: Vec<SplitDirection>,
    pub disable_tab_drop: bool,
    pub is_popout_child: bool,
}

impl StackData {
    pub fn is_split_allowed(&self, dir: SplitDirection) -> bool {
        !self.disable_split && !self.disabled_split_directions.contains(&dir)
    }

    pub fn is_edge_split_allowed(&self, edge: DropEdge) -> bool {
        SplitDirection::from_drop_edge(edge).is_none_or(|d| self.is_split_allowed(d))
    }

    pub fn allows_tab_drop(&self, is_same_stack: bool) -> bool {
        !self.disable_tab_drop || is_same_stack
    }
}

impl Default for StackData {
    fn default() -> Self {
        Self {
            active_child_index: 0,
            tab_position: TabPosition::Top,
            is_minimized: false,
            is_maximized: false,
            display_minimize_button: true,
            display_maximize_button: true,
            display_close_button: true,
            display_popout_button: true,
            prevent_empty_closure: false,
            disable_split: false,
            disabled_split_directions: Vec::new(),
            disable_tab_drop: false,
            is_popout_child: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentData {
    pub title: String,
    pub component_name: String,
    pub component_state: serde_json::Value,
    pub is_closeable: bool,
    pub is_active: bool,
    pub is_focused: bool,
    pub has_initialized: bool,
    pub preferred_tab_position: Option<TabPosition>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    Row,
    Column,
    Stack(StackData),
    Component(ComponentData),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub size: Option<SizeSpec>,
    pub min_width: Option<DimensionConstraint>,
    pub min_height: Option<DimensionConstraint>,
    pub kind: NodeKind,
}

impl LayoutNode {
    pub fn item_type(&self) -> ItemType {
        match &self.kind {
            NodeKind::Row => ItemType::Row,
            NodeKind::Column => ItemType::Column,
            NodeKind::Stack(_) => ItemType::Stack,
            NodeKind::Component(_) => ItemType::Component,
        }
    }

    pub fn is_minimized(&self) -> bool {
        match &self.kind {
            NodeKind::Stack(s) => s.is_minimized,
            _ => false,
        }
    }

    pub fn is_maximized(&self) -> bool {
        match &self.kind {
            NodeKind::Stack(s) => s.is_maximized,
            _ => false,
        }
    }

    pub fn min_width_px(&self, parent_px: f64) -> f64 {
        if self.is_minimized() {
            return 0.0;
        }
        self.min_width
            .map(|c| c.resolve_to_pixels(parent_px))
            .unwrap_or(0.0)
    }

    pub fn min_height_px(&self, parent_px: f64) -> f64 {
        if self.is_minimized() {
            return 0.0;
        }
        self.min_height
            .map(|c| c.resolve_to_pixels(parent_px))
            .unwrap_or(0.0)
    }

    pub fn as_stack(&self) -> Option<&StackData> {
        match &self.kind {
            NodeKind::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_stack_mut(&mut self) -> Option<&mut StackData> {
        match &mut self.kind {
            NodeKind::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_component(&self) -> Option<&ComponentData> {
        match &self.kind {
            NodeKind::Component(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_component_mut(&mut self) -> Option<&mut ComponentData> {
        match &mut self.kind {
            NodeKind::Component(c) => Some(c),
            _ => None,
        }
    }
}

