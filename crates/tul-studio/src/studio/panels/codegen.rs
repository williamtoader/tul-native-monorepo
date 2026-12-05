use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::codegen::generate_rust_test;
use crate::studio::panels::panel_toolbar;
use crate::studio::state::StudioState;

pub struct CodegenPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    last_copied_rev: Option<u64>,
}

impl CodegenPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        Self {
            ctx,
            studio,
            last_copied_rev: None,
        }
    }
}

impl Render for CodegenPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (code, rev) = {
            let s = self.studio.read(cx);
            let bin_expr = s.selected_preset.binary_hint_expr(&s.custom_program);
            (generate_rust_test(&s.script, &bin_expr), s.script_revision)
        };
        let is_copied = self.last_copied_rev == Some(rev);
        let code_for_copy = code.clone();

        let mut lines_col = div()
            .id("tul-studio-codegen-scroll")
            .flex_1()
            .min_h_0()
            .size_full()
            .overflow_y_scroll()
            .p(px(14.0))
            .bg(theme.bg_editor)
            .text_color(theme.text_editor)
            .font_family(theme.mono_font_family.clone())
            .text_size(px(12.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for (idx, line) in code.lines().enumerate() {
            lines_col = lines_col.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(30.0))
                            .flex_none()
                            .text_color(theme.text_secondary)
                            .child(format!("{:>3}", idx + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .whitespace_nowrap()
                            .child(line.to_string()),
                    ),
            );
        }

        div()
            .id("tul-studio-codegen-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_editor)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Generated Rust Playwright Test"),
                            )
                            .child(Tag::info().outline().child("tul-studio API")),
                    )
                    .child(
                        Button::new("codegen-copy-btn")
                            .primary()
                            .xsmall()
                            .icon(if is_copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            })
                            .label(if is_copied {
                                "Copied!"
                            } else {
                                "Copy Rust Test"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    code_for_copy.clone(),
                                ));
                                this.last_copied_rev = Some(rev);
                                cx.notify();
                            })),
                    ),
            )
            .child(lines_col)
    }
}
