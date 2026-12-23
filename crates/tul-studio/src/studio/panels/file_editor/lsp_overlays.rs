use super::*;
use super::code_view::apply_edit_and_reload_with_history;

pub(super) enum EditorLspOverlay {
    Loading(String),
    CodeActions(Vec<(String, lsp_types::WorkspaceEdit)>),
    Rename {
        input: Entity<gpui_kit::component::input::InputState>,
    },
    GoToLine {
        input: Entity<gpui_kit::component::input::InputState>,
    },
}

impl FileEditorPanel {
    pub(super) fn render_lsp_overlay(
        &self,
        overlay: &EditorLspOverlay,
        theme: &tul_gpui::Theme,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mut ov = div()
            .flex_none()
            .w_full()
            .bg(theme.bg_panel)
            .border_t_1()
            .border_color(theme.border_active_stack)
            .px(px(10.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(4.0));
        let close_btn = Button::new("editor-lsp-overlay-close")
            .ghost()
            .xsmall()
            .label("×")
            .tooltip("Dismiss LSP Overlay (Esc)")
            .on_click(cx.listener(|this, _, _, cx| {
                this.lsp_overlay = None;
                cx.notify();
            }));
        match overlay {
            EditorLspOverlay::Loading(msg) => {
                ov = ov.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(msg.clone()),
                        )
                        .child(close_btn),
                );
            }
            EditorLspOverlay::Rename { input, .. } => {
                ov = ov.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child("Rename:"),
                        )
                        .child(
                            div().flex_1().child(
                                gpui_kit::component::input::Input::new(input).xsmall(),
                            ),
                        )
                        .child(close_btn),
                );
            }
            EditorLspOverlay::GoToLine { input } => {
                ov = ov.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child("Go to Line:"),
                        )
                        .child(
                            div().flex_1().child(
                                gpui_kit::component::input::Input::new(input).xsmall(),
                            ),
                        )
                        .child(close_btn),
                );
            }
            EditorLspOverlay::CodeActions(actions) => {
                ov = ov.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(if actions.is_empty() {
                                    "No code actions available"
                                } else {
                                    "Code Actions"
                                }),
                        )
                        .child(close_btn),
                );
                for (i, (title, edit)) in actions.iter().take(6).enumerate() {
                    let ed_c = edit.clone();
                    ov = ov.child(
                        Button::new(SharedString::from(format!("lsp-ca-{i}")))
                            .ghost()
                            .xsmall()
                            .label(title.clone())
                            .tooltip(format!("Apply code action: {title}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let path_c = this.path.clone();
                                let win_handle = window.window_handle();
                                let ed_bg = ed_c.clone();
                                let hist_bg = this.studio.read(cx).local_history.clone();
                                this.lsp_overlay = None;
                                cx.notify();
                                cx.spawn(async move |weak, cx| {
                                    let updated = cx
                                        .background_executor()
                                        .spawn(async move {
                                            apply_edit_and_reload_with_history(
                                                &ed_bg, &path_c, &hist_bg,
                                            )
                                        })
                                        .await;
                                    if let Some(txt) = updated {
                                        let _ = cx.update_window(win_handle, |_, window, cx| {
                                            let _ = weak.update(cx, |this, cx| {
                                                this.saved_content = txt.clone();
                                                this.dirty = false;
                                                this.editor_state.update(cx, |ed, cx| {
                                                    ed.set_value(txt, window, cx);
                                                });
                                                cx.notify();
                                            });
                                        });
                                    }
                                })
                                .detach();
                            })),
                    );
                }
            }
        }
        ov.into_any_element()
    }
}
