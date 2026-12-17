use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::studio::panels::{empty_state, panel_toolbar, section_heading};
use crate::studio::state::StudioState;

pub struct StateInspectorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
}

impl StateInspectorPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (devtools_domain, chrome_domain) = {
            let st = studio.read(cx);
            (st.devtools_domain.clone(), st.chrome_domain.clone())
        };
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        Self { ctx, studio }
    }
}

impl Render for StateInspectorPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (is_connected, focus_info, registered_states, selected_state_name, selected_state_json) = {
            let s = self.studio.read(cx);
            (
                s.is_connected(),
                s.focus_info.clone(),
                s.registered_states.clone(),
                s.selected_state_name.clone(),
                s.selected_state_json.clone(),
            )
        };

        let st_refresh = self.studio.clone();
        let st_launch = self.studio.clone();

        let mut root = div()
            .id("tul-studio-state-inspector-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(section_heading("FOCUS & APP STATE", &theme))
                    .child(
                        Button::new("state-inspector-refresh-btn")
                            .outline()
                            .xsmall()
                            .icon(IconName::RotateCcw)
                            .label("Refresh")
                            .tooltip("Refresh focus chain, key contexts, actions, and state slices")
                            .on_click(move |_, _, cx| {
                                st_refresh.update(cx, |s, cx| s.refresh_focus_and_states(cx));
                            }),
                    ),
            );

        if !is_connected {
            return root.child(
                div().flex_1().min_h_0().p(px(12.0)).child(empty_state(
                    IconName::Scan,
                    "No Sandbox Running",
                    "Launch a target app to inspect its GPUI focus chain, KeyContext stack, available actions, and registered state slices.",
                    Some(
                        Button::new("state-inspector-launch-btn")
                            .secondary()
                            .small()
                            .icon(IconName::Play)
                            .label("Launch Target App")
                            .tooltip("Launch the configured sandbox target app")
                            .on_click(move |_, _, cx| {
                                st_launch.update(cx, |s, cx| s.launch(cx));
                            }),
                    ),
                    &theme,
                )),
            );
        }

        if let Some(ref fi) = focus_info {
            let focused_label = fi
                .focused_element
                .as_ref()
                .map(|e| {
                    if e.id.is_empty() {
                        "(anon)".to_string()
                    } else {
                        format!("#{}", e.id)
                    }
                })
                .unwrap_or_else(|| "(none)".to_string());

            let mut ctx_tags = div().flex().flex_row().flex_wrap().gap(px(4.0));
            if fi.context_stack.is_empty() {
                ctx_tags = ctx_tags.child(Tag::secondary().outline().child("(empty)"));
            } else {
                for ctx_name in &fi.context_stack {
                    ctx_tags = ctx_tags.child(Tag::secondary().outline().child(ctx_name.clone()));
                }
            }

            let mut actions_box = div()
                .id("state-inspector-actions-list")
                .max_h(px(120.0))
                .overflow_y_scroll()
                .p(px(6.0))
                .rounded(px(4.0))
                .bg(theme.bg_console)
                .font_family(theme.mono_font_family.clone())
                .text_size(px(10.5))
                .text_color(theme.text_secondary)
                .flex()
                .flex_col()
                .gap(px(2.0));
            for action in &fi.available_actions {
                actions_box = actions_box.child(action.clone());
            }

            root = root.child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .child(format!("Focused: {focused_label}")),
                            )
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .child(format!("{} actions", fi.available_actions.len())),
                            ),
                    )
                    .child(ctx_tags)
                    .child(actions_box),
            );
        } else {
            root = root.child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child("Click Refresh to capture Focus, KeyContexts, Actions, and registered State slices."),
            );
        }

        root = root.child(Separator::horizontal());

        let mut state_section = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("REGISTERED STATE SLICES", &theme));

        if registered_states.is_empty() {
            state_section = state_section.child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child("No registered state slices found. Call `libdevtuls::agent::register_state(name, reader)` in the target app."),
            );
        } else {
            let mut pills = div().flex_none().flex().flex_row().flex_wrap().gap(px(5.0));
            for st_name in registered_states {
                let st_pick = self.studio.clone();
                let name_clone = st_name.clone();
                let active = selected_state_name.as_deref() == Some(st_name.as_str());
                let tip = format!("Inspect registered state slice `{name_clone}`");
                let b = Button::new(SharedString::from(format!("state-inspector-slice-{st_name}")))
                    .xsmall()
                    .label(st_name)
                    .tooltip(tip);
                let b = if active { b.secondary() } else { b.outline() };
                pills = pills.child(b.on_click(move |_, _, cx| {
                    st_pick.update(cx, |s, cx| s.select_state_name(name_clone.clone(), cx));
                }));
            }
            state_section = state_section.child(pills);

            if let Some(ref json) = selected_state_json {
                state_section = state_section.child(
                    div()
                        .id("state-inspector-json")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(10.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_console)
                        .border_1()
                        .border_color(theme.border)
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.5))
                        .text_color(theme.text_console)
                        .child(json.clone()),
                );
            }
        }

        root.child(
            div()
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(state_section),
        )
    }
}
