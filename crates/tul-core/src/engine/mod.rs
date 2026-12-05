mod layout;
mod mutation;
mod serde_io;

use std::collections::HashMap;

use crate::events::{LayoutEvent, ToastKind};
use crate::node::{LayoutNode, NodeKind};
use crate::types::{ItemConfig, LayoutSettings, NodeId, SizeSpec};

#[derive(Clone, Debug, PartialEq)]
pub enum DragPayload {
    ExistingTab {
        component_id: NodeId,
        source_stack_id: NodeId,
    },
    ExternalConfig(ItemConfig),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PopoutRecord {
    pub popout_id: String,
    pub stack_id: NodeId,
    pub original_parent_id: Option<NodeId>,
    pub original_parent_kind: Option<NodeKind>,
    pub original_index: usize,
    pub original_sibling_id: Option<NodeId>,
    pub original_sibling_sizes: Vec<(NodeId, Option<SizeSpec>)>,
    pub pre_popout_minimized: bool,
    pub pre_popout_maximized: bool,
}

/// Input for [`LayoutEngine::apply_splitter_drag`].
///
/// All pixel values are measured along the parent container's main axis.
#[derive(Clone, Debug)]
pub struct SplitterResizeParams {
    pub parent_id: NodeId,
    pub prev_id: NodeId,
    pub next_id: NodeId,
    /// Sizes captured when the drag started (the drag is applied relative to these).
    pub start_prev_size: SizeSpec,
    pub start_next_size: SizeSpec,
    /// Cursor offset from the drag start position.
    pub diff_px: f64,
    pub container_px: f64,
    /// Rendered sizes at drag start. These are the ground truth for px↔weight conversion.
    /// Pass `0.0` when unknown; the engine then resolves the start sizes against `container_px`.
    pub prev_actual_px: f64,
    pub next_actual_px: f64,
    /// Fallback only: used when both neighbours have zero weight.
    pub sibling_fixed_px: f64,
    /// Fallback only: used when both neighbours have zero weight.
    pub sibling_total_weight: f64,
}

/// Default minimum extent of a splitter neighbour without an explicit min constraint.
pub const DEFAULT_MIN_ITEM_PX: f64 = 40.0;

pub type BeforeCloseHook = Box<dyn Fn(&NodeId) -> bool + Send + Sync>;

pub struct LayoutEngine {
    nodes: HashMap<NodeId, LayoutNode>,
    root: Option<NodeId>,
    active_stack: Option<NodeId>,
    pub settings: LayoutSettings,
    popouts: HashMap<String, PopoutRecord>,
    pending_events: Vec<LayoutEvent>,
    before_close_hook: Option<BeforeCloseHook>,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new(LayoutSettings::default())
    }
}

impl LayoutEngine {
    pub fn new(settings: LayoutSettings) -> Self {
        Self {
            nodes: HashMap::new(),
            root: None,
            active_stack: None,
            settings,
            popouts: HashMap::new(),
            pending_events: Vec::new(),
            before_close_hook: None,
        }
    }

    pub fn set_before_close_hook<F>(&mut self, hook: F)
    where
        F: Fn(&NodeId) -> bool + Send + Sync + 'static,
    {
        self.before_close_hook = Some(Box::new(hook));
    }

    pub fn drain_events(&mut self) -> Vec<LayoutEvent> {
        std::mem::take(&mut self.pending_events)
    }

    pub fn root(&self) -> Option<&NodeId> {
        self.root.as_ref()
    }

    pub fn active_stack(&self) -> Option<&NodeId> {
        self.active_stack.as_ref()
    }

    pub fn node(&self, id: &NodeId) -> Option<&LayoutNode> {
        self.nodes.get(id)
    }

    pub fn node_mut(&mut self, id: &NodeId) -> Option<&mut LayoutNode> {
        self.nodes.get_mut(id)
    }

    pub fn popouts(&self) -> &HashMap<String, PopoutRecord> {
        &self.popouts
    }

    pub fn show_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        self.pending_events.push(LayoutEvent::Toast {
            message: message.into(),
            kind,
        });
    }

    pub fn request_save(&mut self) {
        self.pending_events.push(LayoutEvent::SaveRequested);
    }


    // --- Search & Inspection Helpers ---

    pub fn get_item_by_id(&self, id: &NodeId) -> Option<&LayoutNode> {
        self.nodes.get(id)
    }

    pub fn get_stack_by_id(&self, id: &NodeId) -> Option<&LayoutNode> {
        self.nodes
            .get(id)
            .filter(|n| matches!(n.kind, NodeKind::Stack(_)))
    }

    pub fn get_component_by_id(&self, id: &NodeId) -> Option<&LayoutNode> {
        self.nodes
            .get(id)
            .filter(|n| matches!(n.kind, NodeKind::Component(_)))
    }

    pub fn get_all_stacks(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        if let Some(root_id) = &self.root {
            self.collect_stacks(root_id, &mut out);
        }
        out
    }

    fn collect_stacks(&self, id: &NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if matches!(node.kind, NodeKind::Stack(_)) {
            out.push(id.clone());
        }
        for cid in &node.children {
            self.collect_stacks(cid, out);
        }
    }

    pub fn find_maximized_stack(&self) -> Option<NodeId> {
        self.get_all_stacks()
            .into_iter()
            .find(|sid| self.nodes.get(sid).is_some_and(|n| n.is_maximized()))
    }

}
