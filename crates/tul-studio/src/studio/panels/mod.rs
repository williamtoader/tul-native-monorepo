pub mod codegen;
pub mod console;
pub mod inspector;
pub mod launcher;
pub mod perf;
pub mod preview;
pub mod script_editor;
pub mod state_inspector;
pub mod trace;

pub use codegen::CodegenPanel;
pub use console::ConsolePanel;
pub use inspector::InspectorPanel;
pub use launcher::LauncherPanel;
pub use perf::PerfPanel;
pub use preview::PreviewPanel;
pub use script_editor::ScriptEditorPanel;
pub use state_inspector::StateInspectorPanel;
pub use trace::TracePanel;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable as _, Theme as KitTheme, ThemeMode};
use gpui_kit::{
    div, px, App, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled,
};
use tul_gpui::{Theme, ThemeId};

pub fn sync_kit_theme(theme_id: ThemeId, cx: &mut App) {
    let mode = if theme_id.is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    KitTheme::change(mode, None, cx);
}

pub fn section_heading(title: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.text_secondary)
        .child(title)
}

pub fn v_divider(theme: &Theme) -> Div {
    div().w(px(1.0)).h(px(16.0)).bg(theme.border).flex_none()
}

pub fn panel_toolbar(theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(10.0))
        .py(px(6.0))
        .bg(theme.bg_tab)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
}

pub fn segmented_track(theme: &Theme) -> Div {
    div()
        .p(px(2.0))
        .rounded(px(6.0))
        .bg(theme.bg_base)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
}

pub fn segmented_item(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    icon: Option<IconName>,
    active: bool,
) -> Button {
    let btn = Button::new(id.into()).xsmall().label(label.into());
    let btn = if let Some(ic) = icon {
        btn.icon(ic)
    } else {
        btn
    };
    if active {
        btn.secondary()
    } else {
        btn.ghost()
    }
}

pub fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    action: Option<Button>,
    theme: &Theme,
) -> Div {
    let mut container = div()
        .size_full()
        .p(px(14.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_none()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(18.0))
                .bg(theme.bg_tab)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).small().text_color(theme.text_secondary)),
        )
        .child(
            div()
                .max_w(px(360.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(Label::new(title.into()).text_sm())
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_secondary)
                        .text_center()
                        .child(subtitle.into()),
                ),
        );
    if let Some(btn) = action {
        container = container.child(btn);
    }
    container
}
