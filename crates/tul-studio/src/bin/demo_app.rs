use gpui_kit::base::{Disableable as _, TestTextExt as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, Theme, ThemeMode};
use gpui_kit::{
    div, px, rgb, rgba, size, App, AppContext, Bounds, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, Styled, TestSupportExt as _,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};

#[derive(Clone, Debug)]
struct TaskItem {
    id: usize,
    title: String,
    done: bool,
}

struct DemoAppView {
    name_input: Entity<InputState>,
    email_input: Entity<InputState>,
    terms_accepted: bool,
    notifications_enabled: bool,
    status_message: String,
    counter: i32,
    task_input: Entity<InputState>,
    tasks: Vec<TaskItem>,
    next_task_id: usize,
}

impl DemoAppView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Full name"));
        let email_input = cx.new(|cx| InputState::new(window, cx).placeholder("Email address"));
        let task_input = cx.new(|cx| InputState::new(window, cx).placeholder("New task title"));

        cx.subscribe_in(&task_input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.add_task(window, cx);
            }
        })
        .detach();

        Self {
            name_input,
            email_input,
            terms_accepted: false,
            notifications_enabled: true,
            status_message: "Ready".to_string(),
            counter: 0,
            task_input,
            tasks: vec![
                TaskItem {
                    id: 1,
                    title: "Inspect GPUI widget tree".to_string(),
                    done: false,
                },
                TaskItem {
                    id: 2,
                    title: "Run automated resize test".to_string(),
                    done: true,
                },
            ],
            next_task_id: 3,
        }
    }

    fn add_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.task_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            return;
        }
        let id = self.next_task_id;
        self.next_task_id += 1;
        self.tasks.push(TaskItem {
            id,
            title,
            done: false,
        });
        self.task_input.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn submit_profile(&mut self, cx: &mut Context<Self>) {
        if !self.terms_accepted {
            return;
        }
        let name = self.name_input.read(cx).value().trim().to_string();
        let email = self.email_input.read(cx).value().trim().to_string();
        self.status_message = format!("Saved {name} ({email})");
        cx.notify();
    }

    fn reset_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.email_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.terms_accepted = false;
        self.notifications_enabled = true;
        self.status_message = "Ready".to_string();
        cx.notify();
    }
}

impl Render for DemoAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let vp_text = format!("{:.0}x{:.0}", f32::from(vp.width), f32::from(vp.height));
        let counter_text = format!("Count: {}", self.counter);
        let task_count_text = format!("{} tasks", self.tasks.len());

        let bg_root = rgb(0x111318);
        let bg_card = rgb(0x181b22);
        let bg_surface = rgb(0x20242e);
        let border_col = rgb(0x2d3340);
        let text_primary = rgb(0xf1f5f9);
        let text_muted = rgb(0x94a3b8);

        let mut task_rows = div()
            .id("task-list")
            .test_support()
            .flex()
            .flex_col()
            .gap(px(8.0));

        for task in &self.tasks {
            let tid = task.id;
            let row_id = SharedString::from(format!("task-item-{tid}"));
            let toggle_id = SharedString::from(format!("task-toggle-{tid}"));
            let del_id = SharedString::from(format!("task-delete-{tid}"));
            let title = task.title.clone();
            let done = task.done;

            task_rows = task_rows.child(
                div()
                    .id(row_id)
                    .test_support()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(bg_surface)
                    .border_1()
                    .border_color(border_col)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        Checkbox::new(toggle_id)
                            .checked(done)
                            .label(title)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if let Some(item) = this.tasks.iter_mut().find(|t| t.id == tid) {
                                    item.done = *checked;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new(del_id)
                            .outline()
                            .xsmall()
                            .label("Delete")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.tasks.retain(|t| t.id != tid);
                                cx.notify();
                            })),
                    ),
            );
        }

        div()
            .id("demo-app-root")
            .test_support()
            .size_full()
            .bg(bg_root)
            .text_color(text_primary)
            .flex()
            .flex_col()
            .p(px(20.0))
            .gap(px(16.0))
            .child(
                div()
                    .flex_none()
                    .px(px(16.0))
                    .py(px(12.0))
                    .rounded(px(10.0))
                    .bg(bg_card)
                    .border_1()
                    .border_color(border_col)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("TulStudio Sandbox Demo App"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(text_muted)
                                    .child("Interactive GPUI test target for Playwright-style automation"),
                            ),
                    )
                    .child(
                        div()
                            .id("viewport-readout")
                            .test_support()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(rgba(0x3b82f626))
                            .border_1()
                            .border_color(rgb(0x3b82f6))
                            .text_size(px(12.0))
                            .text_color(rgb(0x93c5fd))
                            .child(div().test_text(vp_text.clone()).child(vp_text)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .gap(px(16.0))
                    .child(
                        // Left card: Profile Form
                        div()
                            .flex_1()
                            .min_w_0()
                            .p(px(18.0))
                            .rounded(px(10.0))
                            .bg(bg_card)
                            .border_1()
                            .border_color(border_col)
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Profile Form"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(Label::new("Full Name").text_xs())
                                    .child(
                                        div()
                                            .id("name-input")
                                            .test_support()
                                            .child(Input::new(&self.name_input).small()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(Label::new("Email Address").text_xs())
                                    .child(
                                        div()
                                            .id("email-input")
                                            .test_support()
                                            .child(Input::new(&self.email_input).small()),
                                    ),
                            )
                            .child(
                                Checkbox::new("terms-checkbox")
                                    .label("I accept the sandbox terms")
                                    .checked(self.terms_accepted)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.terms_accepted = *checked;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("notify-switch")
                                    .label("Email notifications")
                                    .checked(self.notifications_enabled)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.notifications_enabled = *checked;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(
                                        Button::new("submit-btn")
                                            .primary()
                                            .small()
                                            .label("Submit Profile")
                                            .disabled(!self.terms_accepted)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.submit_profile(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("reset-btn")
                                            .outline()
                                            .small()
                                            .label("Reset")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.reset_form(window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .id("status-banner")
                                    .test_support()
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .rounded(px(6.0))
                                    .bg(bg_surface)
                                    .border_1()
                                    .border_color(border_col)
                                    .text_size(px(12.5))
                                    .child(
                                        div()
                                            .test_text(self.status_message.clone())
                                            .child(self.status_message.clone()),
                                    ),
                            ),
                    )
                    .child(
                        // Right card: Counter & Tasks
                        div()
                            .flex_1()
                            .min_w_0()
                            .p(px(18.0))
                            .rounded(px(10.0))
                            .bg(bg_card)
                            .border_1()
                            .border_color(border_col)
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Counter & Tasks"),
                            )
                            .child(
                                div()
                                    .p(px(10.0))
                                    .rounded(px(6.0))
                                    .bg(bg_surface)
                                    .border_1()
                                    .border_color(border_col)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .id("counter-value")
                                            .test_support()
                                            .text_size(px(14.0))
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(
                                                div()
                                                    .test_text(counter_text.clone())
                                                    .child(counter_text),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(6.0))
                                            .child(
                                                Button::new("dec-btn")
                                                    .outline()
                                                    .small()
                                                    .label("-1")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.counter -= 1;
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new("inc-btn")
                                                    .primary()
                                                    .small()
                                                    .label("+1")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.counter += 1;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("task-input")
                                            .test_support()
                                            .flex_1()
                                            .child(Input::new(&self.task_input).small()),
                                    )
                                    .child(
                                        Button::new("add-task-btn")
                                            .primary()
                                            .small()
                                            .label("Add Task")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.add_task(window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(Label::new("Task Queue").text_xs())
                                    .child(
                                        div()
                                            .id("task-count")
                                            .test_support()
                                            .text_size(px(12.0))
                                            .text_color(text_muted)
                                            .child(
                                                div()
                                                    .test_text(task_count_text.clone())
                                                    .child(task_count_text),
                                            ),
                                    ),
                            )
                            .child(task_rows),
                    ),
            )
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            tul_studio::agent::attach_if_env(cx);
            Theme::change(ThemeMode::Dark, None, cx);

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1100.0), px(760.0)),
                cx,
            ));
            let win_task = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TulStudio Sandbox Demo App".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    show: true,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| DemoAppView::new(window, cx)),
            );
            cx.spawn(async move |_| {
                win_task.await.expect("Failed to open DemoApp window");
            })
            .detach();

            cx.activate(true);
        });
}
