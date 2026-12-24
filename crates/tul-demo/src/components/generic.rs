use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::Button;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::ComponentContext;

pub struct GenericPanelView {
    ctx: ComponentContext,
    name: String,
    kind: String,
    explanation: Option<String>,
}

impl GenericPanelView {
    pub fn new(ctx: ComponentContext) -> Self {
        let name = ctx
            .initial_state
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Panel")
            .to_string();
        let kind = ctx
            .initial_state
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let explanation = ctx
            .initial_state
            .get("explanation")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        Self {
            ctx,
            name,
            kind,
            explanation,
        }
    }
}

impl Render for GenericPanelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let dims = self
            .ctx
            .component_bounds(cx)
            .map(|r| format!("Dimensions: {:.0}w × {:.0}h", r.width, r.height))
            .unwrap_or_else(|| "Dimensions: measuring...".to_string());

        let mut root = div()
            .id("tul-generic-scroll")
            .size_full()
            .p(px(20.0))
            .overflow_y_scroll()
            .text_color(theme.text_secondary)
            .flex()
            .flex_col()
            .gap(px(14.0));

        if self.kind == "howto" {
            root = root
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child(self.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(theme.text_primary)
                        .child("Welcome to the TulNative (GPUI) interactive demo. Create complex, responsive tiling and stacking layouts natively."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(12.0))
                        .child(info_group(
                            "group-layout-control",
                            "Layout Control",
                            &[
                                "Drag Tabs: Move tabs between stacks or create new rows/columns.",
                                "Resize: Drag splitters or double-click to reset 50/50.",
                                "Maximize: Use □ or double-click a tab to focus one stack.",
                            ],
                        ))
                        .child(info_group(
                            "group-components",
                            "Components",
                            &[
                                "Toolkit: Drag items from the left sidebar into the workspace.",
                                "Presets: Switch between IDE, Dash, and Grid layouts.",
                                "Themes: Switch instantly across all 6 TulWEB themes.",
                            ],
                        )),
                )
                .child(
                    Alert::info(
                        "howto-live-editing",
                        "Open the layout.json tab in this stack, edit the JSON, and click Apply Changes to rebuild the layout tree live.",
                    )
                    .title("Live Editing"),
                );
        } else if self.kind == "readme" {
            root = root
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child(self.name.clone()),
                )
                .child(
                    GroupBox::new()
                        .id("readme-capabilities")
                        .title("Pure Rust + GPUI Reimplementation of TulWEB")
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .text_size(px(13.0))
                                .child("• Recursive row/column nesting & single-child collapse")
                                .child("• Mixed sizing units (weights, px, %) & minWidth/minHeight")
                                .child("• Full drag-and-drop quadrant + tab-insert lifecycle")
                                .child("• Multi-window popouts with automatic re-integration")
                                .child("• JSON schema round-trip serialization"),
                        ),
                );
        } else {
            let mut body = div().flex().flex_col().gap(px(6.0));
            if let Some(exp) = &self.explanation {
                body = body.child(Label::new(exp.clone()));
            } else {
                body = body.child(Label::new(
                    "Use the sidebar to drag new components into the layout.",
                ));
            }
            root = root.child(
                GroupBox::new()
                    .id("generic-panel-card")
                    .title(self.name.clone())
                    .child(body),
            );
        }

        let ctx_close = self.ctx.clone();
        root.child(
            div()
                .mt(px(4.0))
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(Tag::secondary().outline().child(dims))
                .child(
                    Button::new("generic-programmatic-close")
                        .outline()
                        .small()
                        .label("Programmatic Close")
                        .on_click(move |_, _, cx| ctx_close.close(cx)),
                ),
        )
    }
}

fn info_group(id: &'static str, title: &'static str, bullets: &[&'static str]) -> impl IntoElement {
    let mut list = div().flex().flex_col().gap(px(6.0));
    for b in bullets {
        list = list.child(div().text_size(px(12.0)).child(format!("• {}", b)));
    }
    GroupBox::new().id(id).title(title).flex_1().child(list)
}
