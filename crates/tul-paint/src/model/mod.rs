mod color;
mod document;
mod tool;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use gpui_kit::{AnyWindowHandle, AppContext, Context, Entity, Hsla};
use tul_core::NodeId;

pub use color::{push_recent_color_to_deque, RgbaColor};
pub use document::{HistoryKind, PaintDocument};
pub use tool::{DrawCommand, ToolKind, ToolSettings};

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
pub const ZOOM_STEPS: &[f32] = &[
    0.1, 0.125, 0.167, 0.25, 0.333, 0.5, 0.667, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0,
];


pub struct PaintAppState {
    pub tools: ToolSettings,
    pub documents: HashMap<NodeId, Entity<PaintDocument>>,
    pub active_doc_id: Option<NodeId>,
    pub recent_colors: VecDeque<Hsla>,
    pub previous_tool: Option<ToolKind>,
    pub main_window: Option<AnyWindowHandle>,
    pub dirty_docs: Arc<Mutex<HashSet<NodeId>>>,
    pub force_close_docs: Arc<Mutex<HashSet<NodeId>>>,
    next_untitled_num: usize,
    pending_doc: Option<PaintDocument>,
}

impl Default for PaintAppState {
    fn default() -> Self {
        Self {
            tools: ToolSettings::default(),
            documents: HashMap::new(),
            active_doc_id: None,
            recent_colors: VecDeque::new(),
            previous_tool: None,
            main_window: None,
            dirty_docs: Arc::new(Mutex::new(HashSet::new())),
            force_close_docs: Arc::new(Mutex::new(HashSet::new())),
            next_untitled_num: 1,
            pending_doc: None,
        }
    }
}



impl PaintAppState {
    pub fn allocate_untitled_title(&mut self) -> String {
        let title = format!("Untitled {}", self.next_untitled_num);
        self.next_untitled_num += 1;
        title
    }

    pub fn stage_pending_doc(&mut self, doc: PaintDocument) {
        self.pending_doc = Some(doc);
    }

    pub fn sync_dirty_flag(&self, comp_id: &NodeId, is_dirty: bool) {
        if let Ok(mut set) = self.dirty_docs.lock() {
            if is_dirty {
                set.insert(comp_id.clone());
            } else {
                set.remove(comp_id);
            }
        }
    }

    pub fn push_recent_color(&mut self, color: Hsla) {
        push_recent_color_to_deque(&mut self.recent_colors, color);
    }

    pub fn register_or_create_doc(
        &mut self,
        comp_id: NodeId,
        fallback_title: String,
        cx: &mut Context<Self>,
    ) -> Entity<PaintDocument> {
        if let Some(existing) = self.documents.get(&comp_id) {
            self.active_doc_id = Some(comp_id);
            cx.notify();
            return existing.clone();
        }

        let initial_doc = if let Some(pending) = self.pending_doc.take() {
            pending
        } else {
            let title = if fallback_title.trim().is_empty() {
                self.allocate_untitled_title()
            } else {
                if fallback_title == format!("Untitled {}", self.next_untitled_num) {
                    self.next_untitled_num += 1;
                }
                fallback_title
            };
            PaintDocument::new_with_size(title, 960.0, 640.0)
        };

        let is_dirty = initial_doc.is_dirty();
        self.sync_dirty_flag(&comp_id, is_dirty);

        let entity = cx.new(|_| initial_doc);
        let dirty_set = self.dirty_docs.clone();
        let observed_id = comp_id.clone();
        cx.observe(&entity, move |_, doc_entity, cx| {
            let dirty = doc_entity.read(cx).is_dirty();
            if let Ok(mut set) = dirty_set.lock() {
                if dirty {
                    set.insert(observed_id.clone());
                } else {
                    set.remove(&observed_id);
                }
            }
            cx.notify();
        })
        .detach();
        self.documents.insert(comp_id.clone(), entity.clone());
        self.active_doc_id = Some(comp_id);
        cx.notify();
        entity
    }

    pub fn set_active_doc(&mut self, comp_id: &NodeId, cx: &mut Context<Self>) {
        if self.documents.contains_key(comp_id) && self.active_doc_id.as_ref() != Some(comp_id) {
            self.active_doc_id = Some(comp_id.clone());
            cx.notify();
        }
    }

    pub fn remove_doc(&mut self, comp_id: &NodeId, cx: &mut Context<Self>) {
        if let Ok(mut set) = self.dirty_docs.lock() {
            set.remove(comp_id);
        }
        if let Ok(mut set) = self.force_close_docs.lock() {
            set.remove(comp_id);
        }
        if self.documents.remove(comp_id).is_none() {
            return;
        }
        if self.active_doc_id.as_ref() == Some(comp_id) {
            self.active_doc_id = self.documents.keys().next().cloned();
        }
        cx.notify();
    }

    pub fn active_doc(&self) -> Option<(NodeId, Entity<PaintDocument>)> {
        let id = self.active_doc_id.as_ref()?;
        self.documents.get(id).cloned().map(|doc| (id.clone(), doc))
    }

    pub fn set_tool(&mut self, tool: ToolKind, cx: &mut Context<Self>) {
        if tool == ToolKind::Eyedropper && self.tools.tool != ToolKind::Eyedropper {
            self.previous_tool = Some(self.tools.tool);
        }
        self.tools.tool = tool;
        if let Some((_, doc)) = self.active_doc() {
            doc.update(cx, |d, cx| {
                d.draft = None;
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn return_from_eyedropper(&mut self, cx: &mut Context<Self>) {
        if !self.tools.eyedropper_auto_return {
            return;
        }
        if let Some(prev) = self.previous_tool.take()
            && prev != ToolKind::Eyedropper
        {
            self.set_tool(prev, cx);
        }
    }
}

