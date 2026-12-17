use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, RopeExt as _, TabSize};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::codegen::generate_rust_test;
use crate::studio::panels::panel_toolbar;
use crate::studio::state::StudioState;

pub struct CodegenPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    editor_state: Entity<EditorState>,
    synced_code: String,
    synced_rev: u64,
    last_copied_rev: Option<u64>,
    soft_wrap: bool,
}

impl CodegenPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (devtools_domain, editor_domain, chrome_domain) = {
            let st = studio.read(cx);
            (
                st.devtools_domain.clone(),
                st.editor_domain.clone(),
                st.chrome_domain.clone(),
            )
        };
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&editor_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        let (initial_code, initial_rev) = {
            let s = studio.read(cx);
            let bin_expr = s.selected_preset.binary_hint_expr(&s.custom_program);
            (generate_rust_test(&s.script, &bin_expr), s.script_revision)
        };
        let editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .default_value(initial_code.clone())
                .language("rust")
                .line_number(true)
                .folding(true)
                .indent_guides(true)
                .searchable(true)
                .soft_wrap(false)
                .tab_size(TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
        });
        Self {
            ctx,
            studio,
            editor_state,
            synced_code: initial_code,
            synced_rev: initial_rev,
            last_copied_rev: None,
            soft_wrap: false,
        }
    }
}

impl Render for CodegenPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let rev = self.studio.read(cx).script_revision;
        if rev != self.synced_rev {
            let code = {
                let s = self.studio.read(cx);
                let bin_expr = s.selected_preset.binary_hint_expr(&s.custom_program);
                generate_rust_test(&s.script, &bin_expr)
            };
            self.synced_rev = rev;
            if code != self.synced_code {
                self.synced_code = code.clone();
                self.editor_state
                    .update(cx, |ed, cx| ed.set_value(code, window, cx));
            }
        }
        let code = self.synced_code.clone();

        let is_copied = self.last_copied_rev == Some(rev);
        let code_for_copy = code;
        let line_count = self.editor_state.read(cx).text().lines_len();

        let wrap_btn = if self.soft_wrap {
            Button::new("codegen-wrap-btn").secondary()
        } else {
            Button::new("codegen-wrap-btn").ghost()
        }
        .xsmall()
        .label("Wrap")
        .tooltip("Toggle Soft Wrap")
        .on_click(cx.listener(|this, _, window, cx| {
            this.soft_wrap = !this.soft_wrap;
            let wrap = this.soft_wrap;
            this.editor_state
                .update(cx, |ed, cx| ed.set_soft_wrap(wrap, window, cx));
            cx.notify();
        }));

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
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new("codegen-find-btn")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Search)
                                    .label("Find")
                                    .tooltip("Find (⌘F)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.editor_state.update(cx, |ed, cx| {
                                            ed.focus(window, cx);
                                            ed.open_search(false, cx);
                                        });
                                    })),
                            )
                            .child(wrap_btn)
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
                                    .tooltip("Copy generated Rust test code to clipboard")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            code_for_copy.clone(),
                                        ));
                                        this.last_copied_rev = Some(rev);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("tul-studio-codegen-scroll")
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(
                        Editor::new(&self.editor_state)
                            .readonly(true)
                            .h_full()
                            .bordered(false),
                    ),
            )
            .child(
                div()
                    .id("tul-studio-codegen-statusbar")
                    .flex_none()
                    .px(px(10.0))
                    .py(px(3.0))
                    .bg(theme.bg_panel)
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(10.5))
                    .text_color(theme.text_secondary)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(Tag::secondary().outline().child("Rust (Read-only)"))
                            .child(format!("{line_count} lines")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child("Spaces: 4")
                            .child(if self.soft_wrap {
                                "Wrap: On"
                            } else {
                                "Wrap: Off"
                            }),
                    ),
            )
    }
}
