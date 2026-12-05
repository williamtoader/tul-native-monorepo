use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{div, px, rgb, AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Window};
use tul_core::{ItemConfig, LayoutConfig, LayoutEvent, NodeId, ToastKind};

use crate::model::WorkspaceModel;
use crate::theme::ThemeId;

#[derive(Clone)]
pub struct ComponentContext {
    pub component_id: NodeId,
    pub workspace: Entity<WorkspaceModel>,
    pub initial_state: serde_json::Value,
}

impl ComponentContext {
    pub fn theme_id(&self, cx: &App) -> ThemeId {
        self.workspace.read(cx).theme_id
    }

    pub fn theme(&self, cx: &App) -> crate::theme::Theme {
        self.workspace.read(cx).theme()
    }

    pub fn component_bounds(&self, cx: &App) -> Option<tul_core::Rect> {
        self.workspace
            .read(cx)
            .bounds_cache
            .borrow()
            .node_bounds
            .get(&self.component_id)
            .copied()
    }

    pub fn set_state(&self, patch: serde_json::Value, cx: &mut App) {
        self.workspace.update(cx, |ws, cx| {
            ws.set_component_state(&self.component_id, patch, cx);
        });
    }

    pub fn set_title(&self, title: impl Into<String>, cx: &mut App) {
        let title = title.into();
        self.workspace.update(cx, |ws, cx| {
            ws.set_component_title(&self.component_id, title, cx);
        });
    }

    pub fn close(&self, cx: &mut App) {
        self.workspace.update(cx, |ws, cx| {
            ws.close_component(&self.component_id, cx);
        });
    }

    pub fn load_layout(&self, config: LayoutConfig, cx: &mut App) -> Result<(), String> {
        self.workspace
            .update(cx, |ws, cx| ws.load_layout(config, cx))
    }

    pub fn to_config(&self, cx: &App) -> LayoutConfig {
        self.workspace.read(cx).engine.to_config()
    }

    pub fn show_toast(&self, message: impl Into<String>, kind: ToastKind, cx: &mut App) {
        let msg = message.into();
        self.workspace.update(cx, |ws, cx| {
            ws.show_toast(msg, kind, cx);
        });
    }

    pub fn set_theme(&self, theme_id: ThemeId, cx: &mut App) {
        self.workspace.update(cx, |ws, cx| {
            ws.set_theme(theme_id, cx);
        });
    }

    pub fn add_component_to_active_stack(&self, config: ItemConfig, cx: &mut App) -> Option<NodeId> {
        self.workspace
            .update(cx, |ws, cx| ws.add_component(None, config, cx))
    }

    pub fn subscribe_events<F>(&self, listener: F, cx: &mut App)
    where
        F: Fn(&LayoutEvent, &WorkspaceModel, &mut App) + 'static,
    {
        self.workspace.update(cx, |ws, _| {
            ws.add_event_listener(listener);
        });
    }
}

pub type ComponentFactory =
    Arc<dyn Fn(ComponentContext, &mut Window, &mut App) -> AnyView + Send + Sync>;

#[derive(Clone, Default)]
pub struct ComponentRegistry {
    factories: HashMap<String, ComponentFactory>,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<F>(&mut self, name: impl Into<String>, factory: F)
    where
        F: Fn(ComponentContext, &mut Window, &mut App) -> AnyView + Send + Sync + 'static,
    {
        self.factories.insert(name.into(), Arc::new(factory));
    }

    pub fn instantiate(
        &self,
        name: &str,
        ctx: ComponentContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        if let Some(factory) = self.factories.get(name) {
            factory(ctx, window, cx)
        } else {
            let missing: SharedString = name.to_string().into();
            cx.new(|_| UnregisteredComponentView { name: missing }).into()
        }
    }
}

struct UnregisteredComponentView {
    name: SharedString,
}

impl Render for UnregisteredComponentView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(16.0))
            .text_color(rgb(0xff5555))
            .child(format!("Unregistered component: {}", self.name))
    }
}
