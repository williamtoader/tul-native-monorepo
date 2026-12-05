use gpui_kit::{
    div, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, Styled, Window,
};
use tul_gpui::{WorkspaceModel, WorkspaceView};

use crate::dialogs::request_quit_with_dirty_check;
use crate::file_ops::sync_tab_dirty_title;
use crate::model::PaintAppState;

pub struct PaintShell {
    workspace_view: Entity<WorkspaceView>,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    focus_handle: FocusHandle,
    close_hook_installed: bool,
    last_window_title: Option<String>,
}

impl PaintShell {
    pub fn new(
        workspace: Entity<WorkspaceModel>,
        app_state: Entity<PaintAppState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace_view = cx.new(|cx| WorkspaceView::new(workspace.clone(), cx));
        let ws_for_sync = workspace.clone();

        cx.observe(&app_state, move |_, state, cx| {
            let docs: Vec<_> = state
                .read(cx)
                .documents
                .iter()
                .map(|(id, doc)| (id.clone(), doc.clone()))
                .collect();
            for (comp_id, doc_entity) in docs {
                sync_tab_dirty_title(&comp_id, &doc_entity, &ws_for_sync, cx);
            }
            cx.notify();
        })
        .detach();

        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();

        Self {
            workspace_view,
            app_state,
            workspace,
            focus_handle: cx.focus_handle(),
            close_hook_installed: false,
            last_window_title: None,
        }
    }

    fn desired_window_title(&self, cx: &App) -> String {
        let state = self.app_state.read(cx);
        if let Some((_, doc)) = state.active_doc() {
            let d = doc.read(cx);
            let dot = if d.is_dirty() { " •" } else { "" };
            format!("{}{} — TulPaint", d.title, dot)
        } else {
            "TulPaint — GPUI Paint Studio".to_string()
        }
    }
}

impl Focusable for PaintShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PaintShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.close_hook_installed {
            self.close_hook_installed = true;
            let app_state = self.app_state.clone();
            let workspace = self.workspace.clone();
            window.on_window_should_close(cx, move |window, cx| {
                let any_dirty = app_state
                    .read(cx)
                    .documents
                    .values()
                    .any(|doc| doc.read(cx).is_dirty());
                if !any_dirty {
                    return true;
                }
                request_quit_with_dirty_check(
                    app_state.clone(),
                    workspace.clone(),
                    window,
                    cx,
                );
                false
            });
        }

        let desired_title = self.desired_window_title(cx);
        if self.last_window_title.as_deref() != Some(desired_title.as_str()) {
            window.set_window_title(&desired_title);
            self.last_window_title = Some(desired_title);
        }

        div()
            .id("tul-paint-shell")
            .key_context("TulPaint")
            .track_focus(&self.focus_handle)
            .size_full()
            .child(self.workspace_view.clone())
    }
}
