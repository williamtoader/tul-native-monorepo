use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use tul_core::{LayoutConfig, ToastKind};
use tul_gpui::ComponentContext;

use crate::components::console::ConsoleLogStore;

pub struct TextEditorView {
    ctx: ComponentContext,
    log: Entity<ConsoleLogStore>,
    is_layout_editor: bool,
    editor_state: Entity<EditorState>,
    focus_handle: FocusHandle,
}

impl TextEditorView {
    pub fn new(
        ctx: ComponentContext,
        log: Entity<ConsoleLogStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_layout_editor = ctx
            .initial_state
            .get("isLayoutEditor")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let initial_text = ctx
            .initial_state
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("// Write your code here...\nfunction hello() {\n  console.log('world')\n}")
            .to_string();

        let editor_state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .default_value(initial_text)
                .line_number(true);
            if is_layout_editor {
                state = state.language("json");
            }
            state
        });

        cx.subscribe(&editor_state, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                this.ctx.set_state(
                    serde_json::json!({
                        "text": text,
                        "isLayoutEditor": this.is_layout_editor,
                    }),
                    cx,
                );
            }
        })
        .detach();

        let focus_handle = editor_state.read(cx).focus_handle(cx);

        Self {
            ctx,
            log,
            is_layout_editor,
            editor_state,
            focus_handle,
        }
    }

    fn apply_layout_json(&mut self, cx: &mut Context<Self>) {
        let raw = self.editor_state.read(cx).value().to_string();
        match serde_json::from_str::<LayoutConfig>(&raw) {
            Ok(cfg) => {
                if let Err(err) = self.ctx.load_layout(cfg, cx) {
                    self.log.update(cx, |l, cx| {
                        l.push(format!("Layout error: {}", err), Some(rgb(0xff5555).into()), cx);
                    });
                    self.ctx
                        .show_toast(format!("Layout error: {}", err), ToastKind::Error, cx);
                } else {
                    self.log.update(cx, |l, cx| {
                        l.push("Layout applied from editor", Some(rgb(0x50fa7b).into()), cx);
                    });
                    self.ctx
                        .show_toast("Layout applied from editor", ToastKind::Success, cx);
                }
            }
            Err(err) => {
                self.log.update(cx, |l, cx| {
                    l.push(format!("Invalid JSON: {}", err), Some(rgb(0xff5555).into()), cx);
                });
                self.ctx
                    .show_toast(format!("Invalid JSON: {}", err), ToastKind::Error, cx);
            }
        }
    }
}

impl Focusable for TextEditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextEditorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);

        let mut root = div()
            .id(SharedString::from(format!("editor-{}", self.ctx.component_id)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_editor);

        if self.is_layout_editor {
            root = root.child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(8.0))
                    .bg(theme.bg_tab)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(Tag::info().outline().child("LIVE LAYOUT EDITOR"))
                            .child(Label::new("Edit JSON and apply live").text_xs()),
                    )
                    .child(
                        Button::new("apply-layout-changes")
                            .primary()
                            .small()
                            .icon(IconName::Play)
                            .label("Apply Changes")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.apply_layout_json(cx);
                            })),
                    ),
            );
        }

        root.child(
            div()
                .flex_1()
                .min_h_0()
                .size_full()
                .child(Editor::new(&self.editor_state).h_full().bordered(false)),
        )
    }
}
