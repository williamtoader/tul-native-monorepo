use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::{
    div, px, Context, CursorStyle, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_core::NodeId;
use tul_gpui::{ComponentContext, WorkspaceModel};

use crate::dialogs::open_new_canvas_dialog;
use crate::model::{HistoryKind, PaintAppState};
use crate::ui::{empty_state, icon_button, GAP_S, PAD};

pub struct HistoryPanelView {
    ctx: ComponentContext,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    scroll_handle: ScrollHandle,
    last_scroll_key: Option<(NodeId, usize, usize)>,
}

impl HistoryPanelView {
    pub fn new(
        ctx: ComponentContext,
        app_state: Entity<PaintAppState>,
        workspace: Entity<WorkspaceModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&app_state, |_, _, cx| cx.notify()).detach();
        Self {
            ctx,
            app_state,
            workspace,
            scroll_handle: ScrollHandle::new(),
            last_scroll_key: None,
        }
    }
}

const fn history_kind_icon(kind: HistoryKind) -> IconName {
    match kind {
        HistoryKind::Stroke => IconName::Brush,
        HistoryKind::Shape => IconName::Square,
        HistoryKind::Fill => IconName::PaintBucket,
        HistoryKind::Layer => IconName::Layers,
        HistoryKind::Paper => IconName::Palette,
        HistoryKind::Document => IconName::FileImage,
    }
}

impl Render for HistoryPanelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let Some((doc_id, doc)) = self.app_state.read(cx).active_doc() else {
            let as_new = self.app_state.clone();
            let ws_new = self.workspace.clone();
            return empty_state(
                IconName::Clock,
                "No canvas open",
                "Edit history appears here once a canvas is active.",
                Some(
                    Button::new("history-empty-new")
                        .primary()
                        .xsmall()
                        .icon(IconName::Plus)
                        .label("New Canvas…")
                        .on_click(move |_, window, cx| {
                            open_new_canvas_dialog(as_new.clone(), ws_new.clone(), window, cx);
                        }),
                ),
                &theme,
            )
            .into_any_element();
        };

        let doc_read = doc.read(cx);
        let total_len = doc_read.history.len();
        let cursor = doc_read.history_cursor;
        let saved_id = doc_read.saved_history_id;
        let can_undo = doc_read.can_undo();
        let can_redo = doc_read.can_redo();

        let entries: Vec<(usize, u64, HistoryKind, String)> = doc_read
            .history
            .iter()
            .enumerate()
            .rev()
            .map(|(idx, e)| (idx, e.id, e.kind, e.label.clone()))
            .collect();

        let scroll_key = (doc_id, cursor, total_len);
        if self.last_scroll_key.as_ref() != Some(&scroll_key) {
            self.last_scroll_key = Some(scroll_key);
            let visual_idx = total_len.saturating_sub(1 + cursor);
            self.scroll_handle.scroll_to_item(visual_idx);
        }

        let doc_undo = doc.clone();
        let doc_redo = doc.clone();
        let hover_bg = theme.bg_tab_active;

        let header = div()
            .flex_none()
            .px(px(PAD))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S))
                    .child(Label::new("History").text_xs())
                    .child(
                        div()
                            .id("history-count")
                            .test_support()
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .child(
                                        div()
                                            .test_text(format!("{}", total_len))
                                            .child(format!("{}", total_len)),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        icon_button("history-undo-btn", IconName::Undo2, "Undo (⌘Z)", false)
                            .disabled(!can_undo)
                            .on_click(move |_, _, cx| {
                                doc_undo.update(cx, |d, cx| {
                                    d.undo_and_notify(cx);
                                });
                            }),
                    )
                    .child(
                        icon_button("history-redo-btn", IconName::Redo2, "Redo (⇧⌘Z)", false)
                            .disabled(!can_redo)
                            .on_click(move |_, _, cx| {
                                doc_redo.update(cx, |d, cx| {
                                    d.redo_and_notify(cx);
                                });
                            }),
                    ),
            );

        let mut timeline = div()
            .id("tul-paint-history-scroll")
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(3.0));

        for (idx, entry_id, kind, label) in entries {
            let is_current = idx == cursor;
            let is_future = idx > cursor;
            let is_saved = Some(entry_id) == saved_id;
            let doc_jump = doc.clone();

            let mut row = div()
                .id(SharedString::from(format!("history-step-{}", idx)))
                .test_support()
                .relative()
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .bg(if is_current {
                    theme.bg_tab_active
                } else {
                    theme.bg_tab
                })
                .border_1()
                .border_color(if is_current {
                    theme.accent
                } else {
                    theme.border
                })
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, cx| {
                    doc_jump.update(cx, |d, cx| {
                        if d.jump_to_history(idx) {
                            cx.notify();
                        }
                    });
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    Icon::new(history_kind_icon(kind))
                        .xsmall()
                        .text_color(if is_future {
                            theme.text_secondary
                        } else if is_current {
                            theme.accent
                        } else {
                            theme.text_primary
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(if is_future {
                            theme.text_secondary
                        } else {
                            theme.text_primary
                        })
                        .test_text(label.clone())
                        .child(label),
                );

            if is_saved {
                row = row.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(theme.bg_panel)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .child("Saved"),
                );
            }

            row = row.child(
                div()
                    .flex_none()
                    .text_size(px(10.0))
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.text_secondary)
                    .child(format!("#{}", idx + 1)),
            );

            timeline = timeline.child(row);
        }

        div()
            .size_full()
            .bg(theme.bg_panel)
            .flex()
            .flex_col()
            .child(header)
            .child(timeline)
            .into_any_element()
    }
}
