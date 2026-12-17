use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;
use tul_ui::kbd_shortcut;

use crate::studio::state::StudioState;
use crate::studio::tooltip::tooltip_with_shortcut;

pub struct WelcomePanel {
    ctx: ComponentContext,
    studio: gpui_kit::Entity<StudioState>,
}

impl WelcomePanel {
    pub fn new(
        ctx: ComponentContext,
        studio: gpui_kit::Entity<StudioState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let chrome_domain = studio.read(cx).chrome_domain.clone();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        Self { ctx, studio }
    }
}

impl Render for WelcomePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let project_name = self
            .studio
            .read(cx)
            .project_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();

        let settings = self.studio.read(cx).settings.clone();
        let st_palette = self.studio.clone();
        let st_search = self.studio.clone();
        let st_settings = self.studio.clone();

        div()
            .id("tul-studio-welcome-panel")
            .test_support()
            .size_full()
            .bg(theme.bg_editor)
            .text_color(theme.text_primary)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(420.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(format!("TulStudio — {project_name}")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(theme.text_secondary)
                                    .child("Open a file from the Project tree or jump straight to a command."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        Button::new("welcome-open-palette")
                                            .primary()
                                            .small()
                                            .icon(IconName::Search)
                                            .label("Command Palette & Files")
                                            .tooltip(tooltip_with_shortcut(
                                                "Open Command Palette & Quick File Switcher",
                                                "studio.command_palette",
                                                &settings,
                                            ))
                                            .on_click(move |_, _, cx| {
                                                st_palette.update(cx, |s, cx| {
                                                    s.open_command_palette(cx);
                                                });
                                            }),
                                    )
                                    .child(kbd_shortcut("⌘⇧P", &theme)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        Button::new("welcome-open-search")
                                            .outline()
                                            .small()
                                            .icon(IconName::Search)
                                            .label("Search & Replace in Workspace")
                                            .tooltip(tooltip_with_shortcut(
                                                "Open Workspace Search & Replace",
                                                "edit.find_in_workspace",
                                                &settings,
                                            ))
                                            .on_click(move |_, _, cx| {
                                                st_search.update(cx, |s, cx| {
                                                    s.open_or_activate_panel(
                                                        "search_replace",
                                                        "Search",
                                                        cx,
                                                    );
                                                });
                                            }),
                                    )
                                    .child(kbd_shortcut("⌘⇧F", &theme)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        Button::new("welcome-open-settings")
                                            .outline()
                                            .small()
                                            .icon(IconName::Settings)
                                            .label("Settings & Keybindings")
                                            .tooltip(tooltip_with_shortcut(
                                                "Open Settings & Keybindings",
                                                "studio.open_settings",
                                                &settings,
                                            ))
                                            .on_click(move |_, _, cx| {
                                                st_settings.update(cx, |s, cx| {
                                                    s.open_settings(cx);
                                                });
                                            }),
                                    )
                                    .child(kbd_shortcut("⌘,", &theme)),
                            ),
                    ),
            )
    }
}
