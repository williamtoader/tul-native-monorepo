use gpui_kit::assets::IconName;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Icon;
use gpui_kit::{div, px, Context, IntoElement, ParentElement, Render, Styled, Window};
use tul_gpui::ComponentContext;

pub struct ImageViewerView {
    ctx: ComponentContext,
    url: String,
}

impl ImageViewerView {
    pub fn new(ctx: ComponentContext) -> Self {
        let url = ctx
            .initial_state
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("https://images.unsplash.com/photo-1542831371-29b0f74f9713?q=80&w=1200")
            .to_string();
        Self { ctx, url }
    }
}

impl Render for ImageViewerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);

        div()
            .size_full()
            .bg(theme.bg_panel)
            .p(px(20.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(
                div().w_full().max_w(px(460.0)).child(
                    GroupBox::new()
                        .id("image-preview-box")
                        .title("Image / Topology Asset Preview")
                        .child(
                            div()
                                .py(px(24.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .w(px(56.0))
                                        .h(px(56.0))
                                        .rounded(px(12.0))
                                        .bg(theme.drop_zone)
                                        .border_1()
                                        .border_color(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::new(IconName::Image)
                                                .size(px(26.0))
                                                .text_color(theme.accent),
                                        ),
                                )
                                .child(Tag::info().outline().child("Remote Asset URI"))
                                .child(Label::new(self.url.clone()).text_xs()),
                        ),
                ),
            )
    }
}
