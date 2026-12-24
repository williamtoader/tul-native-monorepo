use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, Context, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::ComponentContext;

#[derive(Clone)]
pub struct ConsoleEntry {
    pub text: String,
    pub color: Option<Hsla>,
}

pub struct ConsoleLogStore {
    pub entries: Vec<ConsoleEntry>,
}

impl Default for ConsoleLogStore {
    fn default() -> Self {
        Self {
            entries: vec![
                ConsoleEntry {
                    text: "TulNative (GPUI) v0.1.0 initialized.".into(),
                    color: None,
                },
                ConsoleEntry {
                    text: "Loading modules...".into(),
                    color: None,
                },
                ConsoleEntry {
                    text: "[OK] Layout Engine & Arena Tree".into(),
                    color: Some(rgb(0x50fa7b).into()),
                },
                ConsoleEntry {
                    text: "[OK] Drag & Drop System".into(),
                    color: Some(rgb(0x50fa7b).into()),
                },
                ConsoleEntry {
                    text: "System ready. Listening for lifecycle & resize events.".into(),
                    color: None,
                },
            ],
        }
    }
}

impl ConsoleLogStore {
    pub fn push(&mut self, msg: impl Into<String>, color: Option<Hsla>, cx: &mut Context<Self>) {
        self.entries.push(ConsoleEntry {
            text: msg.into(),
            color,
        });
        if self.entries.len() > 250 {
            let drain_count = self.entries.len() - 250;
            self.entries.drain(..drain_count);
        }
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        cx.notify();
    }
}

pub struct ConsoleView {
    ctx: ComponentContext,
    log: Entity<ConsoleLogStore>,
}

impl ConsoleView {
    pub fn new(ctx: ComponentContext, log: Entity<ConsoleLogStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&log, |_, _, cx| cx.notify()).detach();
        Self { ctx, log }
    }
}

impl Render for ConsoleView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let entries = self.log.read(cx).entries.clone();
        let entry_count = entries.len();
        let log_clear = self.log.clone();

        let mut list = div()
            .id("tul-console-scroll")
            .flex_1()
            .min_h_0()
            .size_full()
            .bg(theme.bg_console)
            .text_color(theme.text_console)
            .font_family(theme.mono_font_family)
            .text_size(px(12.5))
            .p(px(14.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        for entry in entries {
            let mut row = div().child(format!("> {}", entry.text));
            if let Some(col) = entry.color {
                row = row.text_color(col);
            }
            list = list.child(row);
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(theme.bg_tab)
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
                            .gap(px(8.0))
                            .child(Label::new("Lifecycle & Event Console").text_xs())
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .child(format!("{} events", entry_count)),
                            ),
                    )
                    .child(
                        Button::new("console-clear")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .label("Clear")
                            .on_click(move |_, _, cx| {
                                log_clear.update(cx, |l, cx| l.clear(cx));
                            }),
                    ),
            )
            .child(list)
    }
}
