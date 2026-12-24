use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    point, px, size, AnyView, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, Pixels,
    Point, ScrollHandle, SharedString, Size, TitlebarOptions, Window, WindowBounds, WindowId,
    WindowOptions,
};
use tul_core::engine::{DragPayload, SplitterResizeParams};
use tul_core::{
    compute_drop_indicator_rect, compute_stack_body_drop_edge, compute_tab_insert_index,
    find_spatial_focus_target, DropEdge, DropTarget, FocusDirection, ItemConfig, LayoutConfig,
    LayoutEngine, LayoutEvent, LayoutSettings, NodeId, Rect, SizeSpec, ToastKind,
};

use crate::drag::TulDragPayload;
use crate::registry::{ComponentContext, ComponentRegistry};
use crate::theme::{Theme, ThemeId};
use crate::views::container::effective_header_is_vertical;
use crate::views::workspace::PopoutWorkspaceView;

#[derive(Default)]
pub struct BoundsCache {
    pub root_bounds: Option<Rect>,
    pub node_bounds: HashMap<NodeId, Rect>,
    pub header_bounds: HashMap<NodeId, Rect>,
    pub tabs_container_bounds: HashMap<NodeId, Rect>,
    pub tab_bounds: HashMap<NodeId, HashMap<NodeId, Rect>>,
}

impl BoundsCache {
    pub fn clear(&mut self) {
        self.root_bounds = None;
        self.node_bounds.clear();
        self.header_bounds.clear();
        self.tabs_container_bounds.clear();
        self.tab_bounds.clear();
    }

    pub fn retain_live(&mut self, engine: &LayoutEngine) {
        if engine.root().is_none() {
            self.root_bounds = None;
        }
        self.node_bounds
            .retain(|id, _| engine.get_item_by_id(id).is_some());
        self.header_bounds
            .retain(|id, _| engine.get_stack_by_id(id).is_some());
        self.tabs_container_bounds
            .retain(|id, _| engine.get_stack_by_id(id).is_some());
        self.tab_bounds.retain(|stack_id, tabs| {
            let Some(stack) = engine.get_stack_by_id(stack_id) else {
                return false;
            };
            tabs.retain(|comp_id, _| stack.children.contains(comp_id));
            !tabs.is_empty()
        });
    }
}

#[derive(Clone, Debug)]
pub struct ActiveToast {
    pub id: u64,
    pub message: String,
    pub kind: ToastKind,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub stack_id: NodeId,
    pub component_id: NodeId,
    pub position: Point<Pixels>,
    pub window_id: Option<WindowId>,
}

#[derive(Clone, Debug)]
pub struct OverflowMenuState {
    pub stack_id: NodeId,
    pub anchor_rect: Rect,
    pub window_id: Option<WindowId>,
}

#[derive(Clone, Debug)]
pub struct ActiveSplitterDrag {
    pub parent_id: NodeId,
    pub prev_id: NodeId,
    pub next_id: NodeId,
    pub is_row: bool,
    pub start_mouse_pos: f64,
    pub start_prev_size: SizeSpec,
    pub start_next_size: SizeSpec,
    pub container_px: f64,
    pub prev_actual_px: f64,
    pub next_actual_px: f64,
    pub sibling_fixed_px: f64,
    pub sibling_total_weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveDropPreview {
    pub target: DropTarget,
    pub indicator_rect: Rect,
    pub is_tab_insert: bool,
    pub window_id: Option<WindowId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveDragCursor {
    pub window_id: WindowId,
    pub position: Point<Pixels>,
    pub title: SharedString,
}

type EventListener = Box<dyn Fn(&LayoutEvent, &WorkspaceModel, &mut App)>;

#[derive(Clone)]
pub enum TabContextMenuItem {
    Action {
        id: SharedString,
        label: SharedString,
        disabled: bool,
        danger: bool,
        on_select: Rc<dyn Fn(&mut App)>,
    },
    Separator,
}

pub type TabContextMenuContributor =
    Rc<dyn Fn(&NodeId, &NodeId, &WorkspaceModel) -> Vec<TabContextMenuItem>>;

pub struct WorkspaceModel {
    pub engine: LayoutEngine,
    pub theme_id: ThemeId,
    custom_theme: Option<Theme>,
    pub registry: ComponentRegistry,
    pub mounted_views: HashMap<NodeId, AnyView>,
    pub bounds_cache: Rc<RefCell<BoundsCache>>,
    pub tab_scroll_handles: Rc<RefCell<HashMap<NodeId, ScrollHandle>>>,
    pub toasts: Vec<ActiveToast>,
    pub context_menu: Option<ContextMenuState>,
    pub overflow_menu: Option<OverflowMenuState>,
    pub active_splitter: Option<ActiveSplitterDrag>,
    pub active_drag_payload: Option<TulDragPayload>,
    pub active_drag_cursor: Option<ActiveDragCursor>,
    pub active_drop_preview: Option<ActiveDropPreview>,
    pub hovered_tab: Option<NodeId>,
    pub popout_windows: HashMap<String, AnyWindowHandle>,
    pub popout_window_stacks: HashMap<WindowId, NodeId>,
    pub tab_context_menu_contributor: Option<TabContextMenuContributor>,
    pub on_open_tab_context_menu: Option<Rc<dyn Fn(&mut App)>>,
    next_toast_id: u64,
    next_listener_id: u64,
    listeners: Vec<(u64, EventListener)>,
}

impl WorkspaceModel {
    pub fn new(settings: LayoutSettings) -> Self {
        Self {
            engine: LayoutEngine::new(settings),
            theme_id: ThemeId::Orbit,
            custom_theme: None,
            registry: ComponentRegistry::new(),
            mounted_views: HashMap::new(),
            bounds_cache: Rc::new(RefCell::new(BoundsCache::default())),
            tab_scroll_handles: Rc::new(RefCell::new(HashMap::new())),
            toasts: Vec::new(),
            context_menu: None,
            overflow_menu: None,
            active_splitter: None,
            active_drag_payload: None,
            active_drag_cursor: None,
            active_drop_preview: None,
            hovered_tab: None,
            popout_windows: HashMap::new(),
            popout_window_stacks: HashMap::new(),
            tab_context_menu_contributor: None,
            on_open_tab_context_menu: None,
            next_toast_id: 1,
            next_listener_id: 1,
            listeners: Vec::new(),
        }
    }

    pub fn popout_stack_for_window(&self, win_id: WindowId) -> Option<NodeId> {
        self.popout_window_stacks.get(&win_id).cloned()
    }

    pub fn tab_scroll_handle(&self, stack_id: &NodeId) -> ScrollHandle {
        self.tab_scroll_handles
            .borrow_mut()
            .entry(stack_id.clone())
            .or_default()
            .clone()
    }

    pub fn scroll_active_tab_into_view(&self, stack_id: &NodeId) {
        let Some(stack) = self.engine.get_stack_by_id(stack_id) else {
            return;
        };
        let Some(sdata) = stack.as_stack() else {
            return;
        };
        if stack.children.is_empty() {
            return;
        }
        if let Some(handle) = self.tab_scroll_handles.borrow().get(stack_id) {
            handle.scroll_to_item(sdata.active_child_index.min(stack.children.len() - 1));
        }
    }

    pub fn theme(&self) -> Theme {
        self.custom_theme
            .clone()
            .unwrap_or_else(|| Theme::from_id(self.theme_id))
    }

    pub fn register_component<F>(&mut self, name: impl Into<String>, factory: F)
    where
        F: Fn(ComponentContext, &mut Window, &mut App) -> AnyView + Send + Sync + 'static,
    {
        self.registry.register(name, factory);
    }

    pub fn add_event_listener<F>(&mut self, listener: F) -> u64
    where
        F: Fn(&LayoutEvent, &WorkspaceModel, &mut App) + 'static,
    {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.listeners.push((id, Box::new(listener)));
        id
    }

    pub fn remove_event_listener(&mut self, id: u64) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|(lid, _)| *lid != id);
        self.listeners.len() != before
    }

    pub fn has_active_drag_or_splitter(&self) -> bool {
        self.active_splitter.is_some() || self.active_drag_payload.is_some()
    }

    pub fn cancel_overlays_and_drags(&mut self, cx: &mut Context<Self>) {
        let had_any = self.context_menu.take().is_some()
            || self.overflow_menu.take().is_some()
            || self.active_splitter.take().is_some()
            || self.active_drag_payload.take().is_some()
            || self.active_drag_cursor.take().is_some()
            || self.active_drop_preview.take().is_some()
            || self.hovered_tab.take().is_some();
        if had_any {
            cx.notify();
            cx.refresh_windows();
        }
    }

    fn flush_events(&mut self, cx: &mut Context<Self>) {
        let events = self.engine.drain_events();
        if events.is_empty() {
            return;
        }
        let mut toast_queue = Vec::new();
        for ev in &events {
            if let LayoutEvent::Destroy { component_id } = ev {
                self.mounted_views.remove(component_id);
                self.bounds_cache.borrow_mut().node_bounds.remove(component_id);
            }
            if let LayoutEvent::PopoutClosed { popout_id, stack_id } = ev {
                self.popout_windows.remove(popout_id);
                self.popout_window_stacks.retain(|_, sid| sid != stack_id);
            }
            if let LayoutEvent::Toast { message, kind } = ev {
                toast_queue.push((message.clone(), *kind));
            }
        }

        self.bounds_cache.borrow_mut().retain_live(&self.engine);
        self.tab_scroll_handles
            .borrow_mut()
            .retain(|sid, _| self.engine.get_stack_by_id(sid).is_some());
        if let Some(ref drag) = self.active_splitter {
            let valid = self.engine.node(&drag.parent_id).is_some_and(|p| {
                p.children
                    .windows(2)
                    .any(|w| w[0] == drag.prev_id && w[1] == drag.next_id)
            }) && self
                .engine
                .node(&drag.prev_id)
                .is_some_and(|n| !n.is_minimized())
                && self
                    .engine
                    .node(&drag.next_id)
                    .is_some_and(|n| !n.is_minimized());
            if !valid {
                self.active_splitter = None;
            }
        }

        // Dispatch to listeners safely without holding mutable borrow over App
        let listeners = std::mem::take(&mut self.listeners);
        for ev in &events {
            for (_, listener) in &listeners {
                listener(ev, self, cx);
            }
        }
        let mut newly_added = std::mem::take(&mut self.listeners);
        let mut combined = listeners;
        combined.append(&mut newly_added);
        self.listeners = combined;

        for (msg, kind) in toast_queue {
            self.push_toast_internal(msg, kind, cx);
        }
    }

    fn notify_all(&mut self, cx: &mut Context<Self>) {
        self.flush_events(cx);
        cx.notify();
        cx.refresh_windows();
    }

    pub fn set_theme(&mut self, theme_id: ThemeId, cx: &mut Context<Self>) {
        if self.theme_id != theme_id || self.custom_theme.is_some() {
            self.theme_id = theme_id;
            self.custom_theme = None;
            self.notify_all(cx);
        }
    }

    pub fn set_custom_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme_id = theme.id;
        self.custom_theme = Some(theme);
        self.notify_all(cx);
    }

    pub fn load_layout(&mut self, config: LayoutConfig, cx: &mut Context<Self>) -> Result<(), String> {
        self.engine.load_layout(config)?;

        self.mounted_views.clear();
        self.context_menu = None;
        self.overflow_menu = None;
        self.active_splitter = None;
        self.active_drag_payload = None;
        self.active_drag_cursor = None;
        self.active_drop_preview = None;
        self.hovered_tab = None;
        self.bounds_cache.borrow_mut().clear();
        self.tab_scroll_handles.borrow_mut().clear();
        self.popout_window_stacks.clear();
        let old_popouts: Vec<AnyWindowHandle> =
            self.popout_windows.drain().map(|(_, h)| h).collect();
        if !old_popouts.is_empty() {
            cx.defer(move |cx| {
                for handle in old_popouts {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            });
        }
        self.notify_all(cx);
        Ok(())
    }

    pub fn get_or_mount_component(
        workspace: &Entity<Self>,
        component_id: &NodeId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyView> {
        let (registry, comp_name, comp_state) = {
            let ws = workspace.read(cx);
            if let Some(view) = ws.mounted_views.get(component_id) {
                return Some(view.clone());
            }
            let comp = ws.engine.get_component_by_id(component_id)?.as_component()?;
            (
                ws.registry.clone(),
                comp.component_name.clone(),
                comp.component_state.clone(),
            )
        };

        let ctx = ComponentContext {
            component_id: component_id.clone(),
            workspace: workspace.clone(),
            initial_state: comp_state,
        };
        let view = registry.instantiate(&comp_name, ctx, window, cx);
        workspace.update(cx, |ws, _| {
            ws.mounted_views.insert(component_id.clone(), view.clone());
        });
        Some(view)
    }

    pub fn set_hovered_tab(&mut self, comp_id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.hovered_tab != comp_id {
            self.hovered_tab = comp_id;
            cx.notify();
        }
    }

    pub fn set_active_stack(&mut self, stack_id: Option<NodeId>, cx: &mut Context<Self>) {
        self.engine.set_active_stack(stack_id);
        self.notify_all(cx);
    }

    pub fn set_active_tab(&mut self, stack_id: &NodeId, index: usize, cx: &mut Context<Self>) {
        self.overflow_menu = None;
        self.engine.set_active_tab(stack_id, index);
        self.scroll_active_tab_into_view(stack_id);
        self.notify_all(cx);
    }

    pub fn toggle_minimize(&mut self, stack_id: &NodeId, cx: &mut Context<Self>) {
        self.engine.toggle_minimize(stack_id);
        self.notify_all(cx);
    }

    pub fn toggle_maximize(&mut self, stack_id: &NodeId, cx: &mut Context<Self>) {
        self.engine.toggle_maximize(stack_id);
        self.notify_all(cx);
    }

    pub fn add_component(
        &mut self,
        stack_id: Option<&NodeId>,
        config: ItemConfig,
        cx: &mut Context<Self>,
    ) -> Option<NodeId> {
        let res = self.engine.add_component(stack_id, config);
        if let Some(active_sid) = self.engine.active_stack().cloned() {
            self.scroll_active_tab_into_view(&active_sid);
        }
        self.notify_all(cx);
        res
    }

    pub fn set_component_state(
        &mut self,
        comp_id: &NodeId,
        patch: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        if self.engine.set_component_state(comp_id, patch) {
            self.notify_all(cx);
        }
    }

    pub fn set_component_title(
        &mut self,
        comp_id: &NodeId,
        title: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.engine.set_component_title(comp_id, title) {
            self.notify_all(cx);
            true
        } else {
            false
        }
    }

    pub fn find_canvas_target_stack(
        &self,
        preferred_comp_id: Option<&NodeId>,
        component_type: &str,
    ) -> Option<NodeId> {
        preferred_comp_id
            .and_then(|cid| self.engine.find_stack_for_component(cid))
            .or_else(|| {
                self.engine
                    .find_first_stack_with_component_type(component_type)
            })
            .or_else(|| self.engine.active_stack().cloned())
    }

    pub fn close_component(&mut self, comp_id: &NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.engine.close_component(comp_id);
        self.notify_all(cx);
    }

    pub fn close_other_tabs(&mut self, stack_id: &NodeId, keep_comp_id: &NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.engine.close_other_tabs(stack_id, keep_comp_id);
        self.notify_all(cx);
    }

    pub fn close_all_tabs(&mut self, stack_id: &NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.engine.close_all_tabs(stack_id);
        self.notify_all(cx);
    }

    pub fn close_tabs_to_right(
        &mut self,
        stack_id: &NodeId,
        anchor_comp_id: &NodeId,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        let to_close: Vec<NodeId> = self
            .engine
            .node(stack_id)
            .and_then(|s| {
                let pos = s.children.iter().position(|c| c == anchor_comp_id)?;
                Some(
                    s.children[pos + 1..]
                        .iter()
                        .filter(|cid| {
                            self.engine
                                .get_component_by_id(cid)
                                .and_then(|n| n.as_component())
                                .is_some_and(|c| c.is_closeable)
                        })
                        .cloned()
                        .collect(),
                )
            })
            .unwrap_or_default();
        for cid in to_close {
            self.engine.close_component(&cid);
        }
        self.notify_all(cx);
    }

    pub fn split_tab(
        &mut self,
        stack_id: &NodeId,
        comp_id: &NodeId,
        edge: DropEdge,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        let split_allowed = self
            .engine
            .get_stack_by_id(stack_id)
            .and_then(|n| n.as_stack())
            .is_some_and(|s| s.is_edge_split_allowed(edge));
        if !split_allowed {
            self.notify_all(cx);
            return;
        }
        let child_count = self
            .engine
            .node(stack_id)
            .map(|n| n.children.len())
            .unwrap_or(0);
        if child_count > 1 {
            self.engine.execute_drop(
                DragPayload::ExistingTab {
                    component_id: comp_id.clone(),
                    source_stack_id: stack_id.clone(),
                },
                DropTarget::Stack {
                    stack_id: stack_id.clone(),
                    edge,
                },
            );
        } else if let Some(comp) = self
            .engine
            .get_component_by_id(comp_id)
            .and_then(|n| n.as_component())
            .cloned()
        {
            let mut cfg = ItemConfig::component(comp.component_name, comp.title)
                .with_closeable(comp.is_closeable);
            if !comp.component_state.is_null() {
                cfg = cfg.with_state(comp.component_state);
            }
            self.engine.execute_drop(
                DragPayload::ExternalConfig(cfg),
                DropTarget::Stack {
                    stack_id: stack_id.clone(),
                    edge,
                },
            );
        }
        self.notify_all(cx);
    }

    pub fn close_stack(&mut self, stack_id: &NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.engine.close_stack(stack_id);
        self.notify_all(cx);
    }

    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        let target_stack = self
            .engine
            .active_stack()
            .cloned()
            .filter(|sid| {
                self.engine
                    .get_stack_by_id(sid)
                    .is_some_and(|n| !n.children.is_empty())
            })
            .or_else(|| {
                self.engine
                    .get_all_stacks()
                    .into_iter()
                    .find(|sid| {
                        self.engine
                            .get_stack_by_id(sid)
                            .is_some_and(|n| !n.children.is_empty())
                    })
            });

        if let Some(sid) = target_stack
            && let Some(stack) = self.engine.get_stack_by_id(&sid)
            && let Some(sdata) = stack.as_stack()
            && let Some(comp_id) = stack.children.get(sdata.active_child_index).cloned()
        {
            self.close_component(&comp_id, cx);
        }
    }

    pub fn navigate_focus(&mut self, dir: FocusDirection, cx: &mut Context<Self>) {
        if self.engine.find_maximized_stack().is_some() {
            return;
        }
        let Some(current_id) = self.engine.active_stack().cloned() else {
            return;
        };
        let cache = self.bounds_cache.borrow();
        let Some(&current_rect) = cache.node_bounds.get(&current_id) else {
            return;
        };
        let candidates: Vec<(NodeId, Rect)> = self
            .engine
            .get_all_stacks()
            .into_iter()
            .filter_map(|sid| cache.node_bounds.get(&sid).map(|r| (sid, *r)))
            .collect();
        drop(cache);

        if let Some(next_id) =
            find_spatial_focus_target(&current_id, current_rect, &candidates, dir)
        {
            self.set_active_stack(Some(next_id), cx);
        }
    }

    pub fn request_save(&mut self, cx: &mut Context<Self>) {
        self.engine.request_save();
        self.notify_all(cx);
    }

    pub fn show_toast(&mut self, message: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        self.push_toast_internal(message.into(), kind, cx);
        cx.notify();
        cx.refresh_windows();
    }

    fn push_toast_internal(&mut self, message: String, kind: ToastKind, cx: &mut Context<Self>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(ActiveToast { id, message, kind });

        cx.spawn(async move |weak_entity, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = weak_entity.update(cx, |ws, cx| {
                ws.toasts.retain(|t| t.id != id);
                cx.notify();
                cx.refresh_windows();
            });
        })
        .detach();
    }

    pub fn open_context_menu(
        &mut self,
        stack_id: NodeId,
        component_id: NodeId,
        position: Point<Pixels>,
        window_id: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        self.overflow_menu = None;
        self.context_menu = Some(ContextMenuState {
            stack_id,
            component_id,
            position,
            window_id,
        });
        if let Some(cb) = self.on_open_tab_context_menu.clone() {
            cx.spawn(async move |_, cx| {
                let _ = cx.update(|cx| cb(cx));
            })
            .detach();
        }
        cx.notify();
        cx.refresh_windows();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
            cx.refresh_windows();
        }
    }

    pub fn toggle_overflow_menu(
        &mut self,
        stack_id: NodeId,
        anchor_rect: Rect,
        window_id: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        if self
            .overflow_menu
            .as_ref()
            .is_some_and(|m| m.stack_id == stack_id && m.window_id == window_id)
        {
            self.overflow_menu = None;
        } else {
            self.context_menu = None;
            self.overflow_menu = Some(OverflowMenuState {
                stack_id,
                anchor_rect,
                window_id,
            });
        }
        cx.notify();
        cx.refresh_windows();
    }

    pub fn start_splitter_drag(
        &mut self,
        parent_id: NodeId,
        prev_id: NodeId,
        next_id: NodeId,
        mouse_pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = self.engine.node(&parent_id) else {
            return;
        };
        let is_row = matches!(parent.kind, tul_core::NodeKind::Row);
        let prev_node = match self.engine.node(&prev_id) {
            Some(n) if !n.is_minimized() => n,
            _ => return,
        };
        let next_node = match self.engine.node(&next_id) {
            Some(n) if !n.is_minimized() => n,
            _ => return,
        };

        let start_prev_size = prev_node.size.unwrap_or(SizeSpec::Weight(50.0));
        let start_next_size = next_node.size.unwrap_or(SizeSpec::Weight(50.0));

        let splitter_size = self.theme().splitter_size as f64;
        let minimized_fallback = (self.theme().tab_height + 2.0) as f64;
        let cache = self.bounds_cache.borrow();
        let parent_rect = cache
            .node_bounds
            .get(&parent_id)
            .copied()
            .unwrap_or(Rect::new(0.0, 0.0, 1000.0, 600.0));
        let container_px = if is_row {
            parent_rect.width as f64
        } else {
            parent_rect.height as f64
        };
        let prev_actual_px = cache
            .node_bounds
            .get(&prev_id)
            .map(|r| if is_row { r.width as f64 } else { r.height as f64 })
            .unwrap_or(0.0);
        let next_actual_px = cache
            .node_bounds
            .get(&next_id)
            .map(|r| if is_row { r.width as f64 } else { r.height as f64 })
            .unwrap_or(0.0);

        let mut sibling_fixed_px = (parent.children.len().saturating_sub(1) as f64) * splitter_size;
        let mut sibling_total_weight = 0.0;
        for cid in &parent.children {
            if let Some(child) = self.engine.node(cid) {
                if child.is_minimized() {
                    if let Some(r) = cache.node_bounds.get(cid) {
                        sibling_fixed_px += if is_row {
                            r.width as f64
                        } else {
                            r.height as f64
                        };
                    } else {
                        sibling_fixed_px += minimized_fallback;
                    }
                    continue;
                }
                match child.size {
                    Some(SizeSpec::Weight(w)) => sibling_total_weight += w,
                    None => sibling_total_weight += 50.0,
                    Some(_) => {
                        if let Some(r) = cache.node_bounds.get(cid) {
                            sibling_fixed_px += if is_row {
                                r.width as f64
                            } else {
                                r.height as f64
                            };
                        }
                    }
                }
            }
        }
        drop(cache);

        let start_mouse_pos = if is_row {
            f32::from(mouse_pos.x) as f64
        } else {
            f32::from(mouse_pos.y) as f64
        };

        self.active_splitter = Some(ActiveSplitterDrag {
            parent_id,
            prev_id,
            next_id,
            is_row,
            start_mouse_pos,
            start_prev_size,
            start_next_size,
            container_px,
            prev_actual_px,
            next_actual_px,
            sibling_fixed_px,
            sibling_total_weight,
        });
        cx.notify();
    }

    pub fn update_splitter_drag(&mut self, mouse_pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.active_splitter.clone() else {
            return;
        };
        let cur_pos = if drag.is_row {
            f32::from(mouse_pos.x) as f64
        } else {
            f32::from(mouse_pos.y) as f64
        };
        let diff_px = cur_pos - drag.start_mouse_pos;
        if self.engine.apply_splitter_drag(&SplitterResizeParams {
            parent_id: drag.parent_id,
            prev_id: drag.prev_id,
            next_id: drag.next_id,
            start_prev_size: drag.start_prev_size,
            start_next_size: drag.start_next_size,
            diff_px,
            container_px: drag.container_px,
            prev_actual_px: drag.prev_actual_px,
            next_actual_px: drag.next_actual_px,
            sibling_fixed_px: drag.sibling_fixed_px,
            sibling_total_weight: drag.sibling_total_weight,
        }) {
            self.notify_all(cx);
        }
    }

    pub fn end_splitter_drag(&mut self, cx: &mut Context<Self>) {
        if self.active_splitter.take().is_some() {
            cx.notify();
        }
    }

    pub fn reset_splitter(
        &mut self,
        parent_id: &NodeId,
        prev_id: &NodeId,
        next_id: &NodeId,
        cx: &mut Context<Self>,
    ) {
        if self.engine.reset_splitter(parent_id, prev_id, next_id) {
            self.notify_all(cx);
        }
    }

    pub fn compute_drop_preview_for_window(
        &self,
        pos: Point<Pixels>,
        payload: &TulDragPayload,
        scoped_popout_stack: Option<&NodeId>,
        window_id: Option<WindowId>,
    ) -> Option<ActiveDropPreview> {
        let pt = tul_core::Point::new(f32::from(pos.x), f32::from(pos.y));
        let cache = self.bounds_cache.borrow();

        // Empty workspace root check
        if scoped_popout_stack.is_none() && self.engine.root().is_none() {
            if let Some(root_rect) = cache.root_bounds
                && root_rect.contains(pt)
            {
                return Some(ActiveDropPreview {
                    target: DropTarget::EmptyRoot,
                    indicator_rect: root_rect,
                    is_tab_insert: false,
                    window_id,
                });
            }
            return None;
        }

        let candidate_stacks: Vec<NodeId> = match scoped_popout_stack {
            Some(sid) => vec![sid.clone()],
            None => match self.engine.find_maximized_stack() {
                Some(max_id) => vec![max_id],
                None => self.engine.get_all_stacks(),
            },
        };

        for stack_id in candidate_stacks {
            let Some(&stack_rect) = cache.node_bounds.get(&stack_id) else {
                continue;
            };
            if !stack_rect.contains(pt) {
                continue;
            }
            let Some(stack_node) = self.engine.get_stack_by_id(&stack_id) else {
                continue;
            };
            let Some(stack_data) = stack_node.as_stack() else {
                continue;
            };

            let is_same_stack = matches!(
                payload,
                TulDragPayload::ExistingTab { source_stack_id, .. } if source_stack_id == &stack_id
            );
            if is_same_stack && stack_node.children.len() <= 1 {
                return None;
            }

            // Check header hit for tab insertion
            if let Some(&header_rect) = cache.header_bounds.get(&stack_id)
                && header_rect.contains(pt)
            {
                if !stack_data.allows_tab_drop(is_same_stack) {
                    return None;
                }
                let tabs_container_rect = cache
                    .tabs_container_bounds
                    .get(&stack_id)
                    .copied()
                    .unwrap_or(header_rect);
                let tab_rects: Vec<Rect> = cache
                    .tab_bounds
                    .get(&stack_id)
                    .map(|map| {
                        stack_node
                            .children
                            .iter()
                            .filter_map(|cid| map.get(cid).copied())
                            .collect()
                    })
                    .unwrap_or_default();
                let parent_is_row = stack_node
                    .parent
                    .as_ref()
                    .and_then(|pid| self.engine.node(pid))
                    .is_some_and(|p| matches!(p.kind, tul_core::NodeKind::Row));
                let header_is_vertical = effective_header_is_vertical(
                    stack_data.tab_position,
                    stack_data.is_minimized && !stack_data.is_popout_child,
                    parent_is_row,
                );
                let (idx, bar_rect) = compute_tab_insert_index(
                    pt,
                    &tab_rects,
                    tabs_container_rect,
                    header_is_vertical,
                );
                return Some(ActiveDropPreview {
                    target: DropTarget::Stack {
                        stack_id,
                        edge: DropEdge::TabInsert { index: idx },
                    },
                    indicator_rect: bar_rect,
                    is_tab_insert: true,
                    window_id,
                });
            }

            if stack_data.is_maximized && !stack_data.is_popout_child {
                return None;
            }

            if stack_data.is_popout_child {
                let can_stack_into_popout = match payload {
                    TulDragPayload::External { .. } => true,
                    TulDragPayload::ExistingTab {
                        source_stack_id, ..
                    } => source_stack_id != &stack_id,
                };
                if !can_stack_into_popout {
                    return None;
                }
                let indicator_rect = compute_drop_indicator_rect(stack_rect, DropEdge::Center);
                return Some(ActiveDropPreview {
                    target: DropTarget::Stack {
                        stack_id,
                        edge: DropEdge::Center,
                    },
                    indicator_rect,
                    is_tab_insert: false,
                    window_id,
                });
            }

            let raw_edge = compute_stack_body_drop_edge(pt, stack_rect);
            let edge = match raw_edge {
                DropEdge::Center => {
                    if !stack_data.allows_tab_drop(is_same_stack) || is_same_stack {
                        return None;
                    }
                    DropEdge::Center
                }
                split_edge => {
                    if !stack_data.is_edge_split_allowed(split_edge) {
                        if stack_data.disable_split
                            && stack_data.allows_tab_drop(is_same_stack)
                            && !is_same_stack
                        {
                            DropEdge::Center
                        } else {
                            return None;
                        }
                    } else {
                        split_edge
                    }
                }
            };
            let indicator_rect = compute_drop_indicator_rect(stack_rect, edge);
            return Some(ActiveDropPreview {
                target: DropTarget::Stack { stack_id, edge },
                indicator_rect,
                is_tab_insert: false,
                window_id,
            });
        }

        None
    }

    fn content_origin(bounds: Bounds<Pixels>, viewport: Size<Pixels>) -> Point<Pixels> {
        let titlebar_h = (bounds.size.height - viewport.height).max(px(0.0));
        point(bounds.origin.x, bounds.origin.y + titlebar_h)
    }

    pub fn resolve_target_window(
        source_window: &Window,
        source_local_pos: Point<Pixels>,
        cx: &mut App,
    ) -> Option<(WindowId, Point<Pixels>)> {
        let source_id = source_window.window_handle().window_id();
        let source_origin =
            Self::content_origin(source_window.bounds(), source_window.viewport_size());
        let global_pos = point(
            source_origin.x + source_local_pos.x,
            source_origin.y + source_local_pos.y,
        );

        let handles = cx.window_stack().unwrap_or_else(|| cx.windows());
        for handle in handles {
            let wid = handle.window_id();
            let (win_bounds, win_viewport) = if wid == source_id {
                (source_window.bounds(), source_window.viewport_size())
            } else {
                let Ok(pair) = handle.update(cx, |_, win, _| (win.bounds(), win.viewport_size()))
                else {
                    continue;
                };
                pair
            };

            let origin = Self::content_origin(win_bounds, win_viewport);
            let local_x = global_pos.x - origin.x;
            let local_y = global_pos.y - origin.y;
            if local_x >= px(0.0)
                && local_x <= win_viewport.width
                && local_y >= px(0.0)
                && local_y <= win_viewport.height
            {
                return Some((wid, point(local_x, local_y)));
            }
        }
        None
    }

    pub fn handle_drag_move(
        workspace: &Entity<Self>,
        payload: &TulDragPayload,
        source_local_pos: Point<Pixels>,
        source_window: &Window,
        cx: &mut App,
    ) {
        let resolved = Self::resolve_target_window(source_window, source_local_pos, cx);
        workspace.update(cx, |ws, cx| {
            ws.active_drag_payload = Some(payload.clone());
            let next_cursor = resolved.map(|(target_wid, target_pos)| ActiveDragCursor {
                window_id: target_wid,
                position: target_pos,
                title: payload.title().clone(),
            });
            let next_preview = resolved.and_then(|(target_wid, target_pos)| {
                let scoped_popout = ws.popout_stack_for_window(target_wid);
                ws.compute_drop_preview_for_window(
                    target_pos,
                    payload,
                    scoped_popout.as_ref(),
                    Some(target_wid),
                )
            });
            if ws.active_drop_preview != next_preview || ws.active_drag_cursor != next_cursor {
                ws.active_drop_preview = next_preview;
                ws.active_drag_cursor = next_cursor;
                cx.notify();
                cx.refresh_windows();
            }
        });
    }

    pub fn finish_cross_window_drop(
        workspace: &Entity<Self>,
        source_window: &Window,
        source_local_pos: Point<Pixels>,
        explicit_payload: Option<&TulDragPayload>,
        cx: &mut App,
    ) {
        let resolved = Self::resolve_target_window(source_window, source_local_pos, cx);
        workspace.update(cx, |ws, cx| {
            let tracked = ws.active_drag_payload.take();
            let saved_cursor = ws.active_drag_cursor.take();
            let saved_preview = ws.active_drop_preview.take();
            let Some(payload) = explicit_payload.cloned().or(tracked) else {
                if saved_preview.is_some() || saved_cursor.is_some() {
                    cx.notify();
                    cx.refresh_windows();
                }
                return;
            };

            let preview = resolved.and_then(|(target_wid, target_pos)| {
                let scoped_popout = ws.popout_stack_for_window(target_wid);
                ws.compute_drop_preview_for_window(
                    target_pos,
                    &payload,
                    scoped_popout.as_ref(),
                    Some(target_wid),
                )
                .or_else(|| saved_preview.filter(|p| p.window_id == Some(target_wid)))
            });

            let Some(preview) = preview else {
                cx.notify();
                cx.refresh_windows();
                return;
            };

            let core_payload = match payload {
                TulDragPayload::ExistingTab {
                    component_id,
                    source_stack_id,
                    ..
                } => DragPayload::ExistingTab {
                    component_id,
                    source_stack_id,
                },
                TulDragPayload::External { config, .. } => DragPayload::ExternalConfig(config),
            };

            ws.engine.execute_drop(core_payload, preview.target);
            if let Some(active_sid) = ws.engine.active_stack().cloned() {
                ws.scroll_active_tab_into_view(&active_sid);
            }
            ws.notify_all(cx);
        });
    }

    fn prepare_popout(
        &mut self,
        stack_id: &NodeId,
        cx: &mut Context<Self>,
    ) -> Option<(tul_core::PopoutRecord, String, f32, f32)> {
        if !self.engine.settings.enable_popout {
            self.show_toast(
                "Popout is disabled. Set enablePopout: true in settings.",
                ToastKind::Warning,
                cx,
            );
            return None;
        }

        let rect_opt = self.bounds_cache.borrow().node_bounds.get(stack_id).copied();
        let record = self.engine.popout_stack(stack_id)?;

        let title = self
            .engine
            .get_stack_by_id(stack_id)
            .and_then(|s| s.children.first())
            .and_then(|cid| self.engine.get_component_by_id(cid))
            .and_then(|c| c.as_component())
            .map(|c| format!("{} — TulNative Popout", c.title))
            .unwrap_or_else(|| "TulNative Popout".to_string());

        let (w, h) = match rect_opt {
            Some(r) => (
                r.width.max(420.0),
                if record.pre_popout_minimized {
                    500.0
                } else {
                    r.height.max(320.0)
                },
            ),
            None => (640.0, 480.0),
        };

        self.notify_all(cx);
        Some((record, title, w, h))
    }

    pub fn open_popout(workspace: &Entity<Self>, stack_id: &NodeId, cx: &mut App) {
        let Some((record, title, w, h)) = workspace.update(cx, |ws, cx| ws.prepare_popout(stack_id, cx)) else {
            return;
        };

        let popout_id = record.popout_id.clone();
        let popped_stack_id = record.stack_id.clone();
        let ws_for_window = workspace.clone();

        let window_bounds =
            WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx));

        let ws_for_result = workspace.clone();
        let pid_for_result = record.popout_id.clone();
        let stack_for_result = record.stack_id.clone();
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                focus: true,
                show: true,
                ..Default::default()
            },
            move |window, cx| {
                let ws_close = ws_for_window.clone();
                let pid_close = popout_id.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    let wid = window.window_handle().window_id();
                    ws_close.update(cx, |ws, cx| {
                        ws.popout_windows.remove(&pid_close);
                        ws.popout_window_stacks.remove(&wid);
                        if ws.engine.restore_popout(&pid_close, false) {
                            ws.engine
                                .show_toast("Popout returned to workspace", ToastKind::Info);
                            ws.notify_all(cx);
                        }
                    });
                    true
                });

                let popout_view = cx.new(|cx| {
                    PopoutWorkspaceView::new(
                        ws_for_window.clone(),
                        popout_id.clone(),
                        popped_stack_id.clone(),
                        cx,
                    )
                });
                cx.new(|cx| gpui_kit::base::Root::new(popout_view, window, cx))
            },
        );

        cx.spawn(async move |cx| match open_task.await {
            Ok(win_handle) => {
                let wid = win_handle.window_id();
                let _ = ws_for_result.update(cx, |ws, cx| {
                    ws.popout_windows.insert(pid_for_result, win_handle.into());
                    ws.popout_window_stacks.insert(wid, stack_for_result);
                    ws.notify_all(cx);
                });
            }
            Err(_) => {
                let _ = ws_for_result.update(cx, |ws, cx| {
                    ws.engine.restore_popout(&pid_for_result, false);
                    ws.show_toast("Failed to open popout window", ToastKind::Error, cx);
                    ws.notify_all(cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tul_core::engine::DragPayload;

    #[test]
    fn bounds_cache_clear_and_retain_live_prune_stale_entries() {
        let mut engine = LayoutEngine::default();
        engine
            .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("generic", "A"),
                    ItemConfig::component("generic", "B"),
                ]),
                ItemConfig::stack(vec![ItemConfig::component("generic", "C")]),
            ])))
            .unwrap();

        let root_id = engine.root().unwrap().clone();
        let stacks = engine.get_all_stacks();
        let (s1, s2) = (stacks[0].clone(), stacks[1].clone());
        let comp_a = engine.node(&s1).unwrap().children[0].clone();
        let comp_b = engine.node(&s1).unwrap().children[1].clone();
        let comp_c = engine.node(&s2).unwrap().children[0].clone();
        let dead_stack = NodeId::from("dead-stack");
        let dead_comp = NodeId::from("dead-comp");

        let mut cache = BoundsCache::default();
        let sample = Rect::new(0.0, 0.0, 100.0, 50.0);
        cache.root_bounds = Some(sample);
        for id in [&root_id, &s1, &s2, &comp_a, &comp_b, &comp_c, &dead_stack, &dead_comp] {
            cache.node_bounds.insert(id.clone(), sample);
        }
        cache.header_bounds.insert(s1.clone(), sample);
        cache.header_bounds.insert(dead_stack.clone(), sample);
        cache.tabs_container_bounds.insert(s1.clone(), sample);
        cache.tabs_container_bounds.insert(dead_stack.clone(), sample);

        let mut s1_tabs = HashMap::new();
        s1_tabs.insert(comp_a.clone(), sample);
        s1_tabs.insert(comp_b.clone(), sample);
        s1_tabs.insert(dead_comp.clone(), sample);
        cache.tab_bounds.insert(s1.clone(), s1_tabs);

        let mut dead_tabs = HashMap::new();
        dead_tabs.insert(dead_comp.clone(), sample);
        cache.tab_bounds.insert(dead_stack.clone(), dead_tabs);

        // Move comp_b from s1 to s2 so s1's tab_bounds entry for comp_b becomes stale
        engine
            .execute_drop(
                DragPayload::ExistingTab {
                    component_id: comp_b.clone(),
                    source_stack_id: s1.clone(),
                },
                DropTarget::Stack {
                    stack_id: s2.clone(),
                    edge: DropEdge::Center,
                },
            )
            .unwrap();

        cache.retain_live(&engine);

        assert!(cache.root_bounds.is_some());
        assert!(cache.node_bounds.contains_key(&s1));
        assert!(cache.node_bounds.contains_key(&comp_b));
        assert!(!cache.node_bounds.contains_key(&dead_stack));
        assert!(!cache.node_bounds.contains_key(&dead_comp));
        assert!(cache.header_bounds.contains_key(&s1));
        assert!(!cache.header_bounds.contains_key(&dead_stack));
        assert!(!cache.tabs_container_bounds.contains_key(&dead_stack));
        assert!(!cache.tab_bounds.contains_key(&dead_stack));
        let retained_s1_tabs = cache.tab_bounds.get(&s1).unwrap();
        assert!(retained_s1_tabs.contains_key(&comp_a));
        assert!(!retained_s1_tabs.contains_key(&comp_b));
        assert!(!retained_s1_tabs.contains_key(&dead_comp));

        // When root becomes None, retain_live clears root_bounds
        engine.load_layout(LayoutConfig::default()).unwrap();
        cache.retain_live(&engine);
        assert!(cache.root_bounds.is_none());
        assert!(cache.node_bounds.is_empty());
        assert!(cache.tab_bounds.is_empty());

        // clear() wipes everything unconditionally
        cache.root_bounds = Some(sample);
        cache.node_bounds.insert(s1, sample);
        cache.clear();
        assert!(cache.root_bounds.is_none());
        assert!(cache.node_bounds.is_empty());
    }

    #[test]
    fn maximized_stack_drop_preview_blocks_background_stacks_and_body() {
        let mut ws = WorkspaceModel::new(LayoutSettings {
            enable_popout: true,
            ..Default::default()
        });
        ws.engine
            .load_layout(LayoutConfig::from_root(ItemConfig::row(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("generic", "A"),
                    ItemConfig::component("generic", "B"),
                ]),
                ItemConfig::stack(vec![ItemConfig::component("generic", "C")]),
                ItemConfig::stack(vec![ItemConfig::component("generic", "D")]),
            ])))
            .unwrap();

        let stacks = ws.engine.get_all_stacks();
        let (s1, s2, s3) = (stacks[0].clone(), stacks[1].clone(), stacks[2].clone());
        let comp_a = ws.engine.node(&s1).unwrap().children[0].clone();

        // Pop out s3 into a separate window and maximize s1
        ws.engine.popout_stack(&s3).unwrap();
        assert!(ws.engine.toggle_maximize(&s1));

        // Populate bounds cache:
        // - s2 still has stale cached bounds behind the maximized s1
        // - s1 has full-window bounds + header bounds at the top
        // - s3 has popout window bounds
        {
            let mut cache = ws.bounds_cache.borrow_mut();
            cache.node_bounds.insert(s2.clone(), Rect::new(500.0, 0.0, 400.0, 600.0));
            cache.header_bounds.insert(s2.clone(), Rect::new(500.0, 0.0, 400.0, 36.0));

            cache.node_bounds.insert(s1.clone(), Rect::new(0.0, 0.0, 1000.0, 700.0));
            cache.header_bounds.insert(s1.clone(), Rect::new(0.0, 0.0, 1000.0, 36.0));
            cache
                .tabs_container_bounds
                .insert(s1.clone(), Rect::new(0.0, 0.0, 800.0, 36.0));

            cache.node_bounds.insert(s3.clone(), Rect::new(0.0, 0.0, 500.0, 400.0));
        }

        let payload = TulDragPayload::ExistingTab {
            component_id: comp_a,
            source_stack_id: s1.clone(),
            title: SharedString::from("A"),
        };

        // 1. Hovering over s2's stale bounds in main window must yield None (no ghost highlight)
        let over_hidden_stack =
            ws.compute_drop_preview_for_window(point(px(600.0), px(200.0)), &payload, None, None);
        assert!(over_hidden_stack.is_none());

        // 2. Hovering over s1's body in main window must yield None (no body split ghost)
        let over_maximized_body =
            ws.compute_drop_preview_for_window(point(px(100.0), px(300.0)), &payload, None, None);
        assert!(over_maximized_body.is_none());

        // 3. Hovering over s1's header in main window must allow TabInsert
        let over_maximized_header =
            ws.compute_drop_preview_for_window(point(px(100.0), px(18.0)), &payload, None, None)
                .expect("expected header tab insert preview on maximized stack");
        assert!(over_maximized_header.is_tab_insert);
        assert!(matches!(
            over_maximized_header.target,
            DropTarget::Stack {
                ref stack_id,
                edge: DropEdge::TabInsert { .. },
            } if stack_id == &s1
        ));

        // 4. Hovering over popout window s3 must still allow dropping into another window
        let over_popout = ws
            .compute_drop_preview_for_window(
                point(px(200.0), px(200.0)),
                &payload,
                Some(&s3),
                None,
            )
            .expect("expected popout window drop preview");
        assert!(matches!(
            over_popout.target,
            DropTarget::Stack {
                ref stack_id,
                edge: DropEdge::Center,
            } if stack_id == &s3
        ));
    }

    #[test]
    fn event_listener_add_and_remove_works() {
        let mut ws = WorkspaceModel::new(LayoutSettings::default());
        let id1 = ws.add_event_listener(|_, _, _| {});
        let id2 = ws.add_event_listener(|_, _, _| {});
        assert_ne!(id1, id2);
        assert!(ws.remove_event_listener(id1));
        assert!(!ws.remove_event_listener(id1));
        assert!(ws.remove_event_listener(id2));
    }

    #[test]
    fn custom_theme_overrides_active_theme() {
        let mut ws = WorkspaceModel::new(LayoutSettings::default());
        assert_eq!(ws.theme().tab_height, Theme::from_id(ThemeId::Orbit).tab_height);
        let custom = Theme::from_id(ThemeId::Executive).override_tokens(|t| t.tab_height = 50.0);
        ws.custom_theme = Some(custom);
        assert_eq!(ws.theme().tab_height, 50.0);
    }

    #[test]
    fn drop_preview_enforces_split_and_tab_drop_policies() {
        let mut ws = WorkspaceModel::new(LayoutSettings::default());
        let config = LayoutConfig::from_root(ItemConfig::row(vec![
            ItemConfig::stack(vec![ItemConfig::component("left", "Left")])
                .with_disable_split(true),
            ItemConfig::stack(vec![ItemConfig::component("locked", "Locked")])
                .with_disable_tab_drop(true)
                .with_disabled_split_directions([tul_core::SplitDirection::Left]),
            ItemConfig::stack(vec![ItemConfig::component("src", "Src")]),
        ]));
        ws.engine.load_layout(config).unwrap();
        let stacks = ws.engine.get_all_stacks();
        let s_no_split = stacks[0].clone();
        let s_locked = stacks[1].clone();
        let s_src = stacks[2].clone();
        let src_comp = ws.engine.node(&s_src).unwrap().children[0].clone();

        {
            let mut cache = ws.bounds_cache.borrow_mut();
            cache.node_bounds.insert(
                s_no_split.clone(),
                Rect { x: 0.0, y: 0.0, width: 200.0, height: 400.0 },
            );
            cache.node_bounds.insert(
                s_locked.clone(),
                Rect { x: 200.0, y: 0.0, width: 200.0, height: 400.0 },
            );
            cache.header_bounds.insert(
                s_locked.clone(),
                Rect { x: 200.0, y: 0.0, width: 200.0, height: 32.0 },
            );
        }

        let payload = TulDragPayload::ExistingTab {
            component_id: src_comp,
            source_stack_id: s_src,
            title: SharedString::from("Src"),
        };

        // Left edge of disable_split stack falls back to Center dock when tab drops are allowed
        let preview_no_split = ws
            .compute_drop_preview_for_window(point(px(10.0), px(200.0)), &payload, None, None)
            .expect("expected Center fallback on disable_split stack");
        assert!(matches!(
            preview_no_split.target,
            DropTarget::Stack { ref stack_id, edge: DropEdge::Center } if stack_id == &s_no_split
        ));

        // Locked stack rejects header TabInsert, Center body drop, and disabled Left split
        assert!(ws
            .compute_drop_preview_for_window(point(px(250.0), px(16.0)), &payload, None, None)
            .is_none());
        assert!(ws
            .compute_drop_preview_for_window(point(px(300.0), px(200.0)), &payload, None, None)
            .is_none());
        assert!(ws
            .compute_drop_preview_for_window(point(px(210.0), px(200.0)), &payload, None, None)
            .is_none());

        // Locked stack still allows unlisted Right split
        let preview_right = ws
            .compute_drop_preview_for_window(point(px(390.0), px(200.0)), &payload, None, None)
            .expect("expected Right split preview");
        assert!(matches!(
            preview_right.target,
            DropTarget::Stack { ref stack_id, edge: DropEdge::Right } if stack_id == &s_locked
        ));
    }
}
