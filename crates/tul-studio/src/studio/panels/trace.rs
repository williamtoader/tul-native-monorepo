use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, rgba, ClipboardItem, Context, CursorStyle, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::studio::panels::{empty_state, panel_toolbar, segmented_item, segmented_track};
use crate::studio::state::StudioState;
use crate::trace::{RunTrace, StepStatus, StepTrace};

pub(crate) fn format_trace_for_clipboard(trace: &RunTrace) -> String {
    let status = if trace.passed { "PASS" } else { "FAIL" };
    let mut out = format!("Test: {} [{status}]", trace.script_name);

    let failed: Vec<(usize, &StepTrace)> = trace
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.status == StepStatus::Failed || s.error.is_some())
        .collect();

    if failed.is_empty() {
        let passed_count = trace
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Passed)
            .count();
        out.push_str(&format!(
            "\nPassed ({passed_count}/{} steps, {}ms)",
            trace.steps.len(),
            trace.total_duration_ms
        ));
    } else {
        for (idx, step) in failed {
            out.push_str(&format!("\nStep {}: {}", idx + 1, step.summary));
            if let Some(ref err) = step.error {
                out.push_str(&format!("\nError: {err}"));
            }
        }
    }

    out
}

pub(crate) fn format_step_error_for_clipboard(
    script_name: &str,
    idx: usize,
    step: &StepTrace,
) -> String {
    let err = step.error.as_deref().unwrap_or("Unknown error");
    format!(
        "Test: {script_name}\nStep {}: {}\nError: {err}",
        idx + 1,
        step.summary
    )
}

pub struct TracePanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    last_copied_trace_ms: Option<u64>,
    last_copied_step: Option<(u64, usize)>,
    failed_only: bool,
}

impl TracePanel {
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
        Self {
            ctx,
            studio,
            last_copied_trace_ms: None,
            last_copied_step: None,
            failed_only: false,
        }
    }
}

impl Render for TracePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (trace, selected_step, is_running) = {
            let s = self.studio.read(cx);
            (s.run_trace.clone(), s.selected_trace_step, s.is_running_script)
        };

        let st_run = self.studio.clone();
        let st_run_empty = self.studio.clone();
        let st_live = self.studio.clone();

        let summary_tag = match (&trace, is_running) {
            (_, true) => Tag::warning().outline().child("RUNNING"),
            (Some(t), false) if t.passed => Tag::success().outline().child("PASS"),
            (Some(_), false) => Tag::danger().outline().child("FAIL"),
            (None, false) => Tag::secondary().outline().child("NO RUN"),
        };

        let failed_count = trace.as_ref().map_or(0, |t| {
            t.steps
                .iter()
                .filter(|s| s.status == StepStatus::Failed || s.error.is_some())
                .count()
        });
        let show_failed_only = self.failed_only && failed_count > 0;

        let summary_text = match &trace {
            Some(t) => {
                let passed_count = t
                    .steps
                    .iter()
                    .filter(|s| s.status == StepStatus::Passed)
                    .count();
                format!(
                    "{} — {passed_count}/{} steps • {}ms",
                    t.script_name,
                    t.steps.len(),
                    t.total_duration_ms
                )
            }
            None => "No active trace".to_string(),
        };

        let mut list = div()
            .id("tul-studio-trace-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(4.0));

        if let Some(ref t) = trace {
            for (idx, step) in t.steps.iter().enumerate() {
                let is_failed = step.status == StepStatus::Failed || step.error.is_some();
                if show_failed_only && !is_failed {
                    continue;
                }
                let is_selected = selected_step == Some(idx);
                let has_shot = step.screenshot_png_base64.is_some();
                let st_badge = match step.status {
                    StepStatus::Pending => Tag::secondary().outline().child("PENDING"),
                    StepStatus::Running => Tag::info().outline().child("RUNNING"),
                    StepStatus::Passed => Tag::success().outline().child("PASS"),
                    StepStatus::Failed => Tag::danger().outline().child("FAIL"),
                };
                let hover_bg = theme.bg_tab_active;
                let border_col = if is_failed {
                    rgb(0xef4444).into()
                } else if is_selected {
                    theme.accent
                } else {
                    theme.border
                };
                let row_bg = if is_failed {
                    rgba(0xef444410).into()
                } else {
                    theme.bg_tab
                };

                let mut row = div()
                    .id(SharedString::from(format!("trace-step-{idx}")))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(row_bg)
                    .border_1()
                    .when(is_failed, |d| d.border_l_2())
                    .border_color(border_col)
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(st_badge)
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(format!("{}. {}", idx + 1, step.summary)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.text_secondary)
                                            .child(format!("{}ms", step.duration_ms)),
                                    )
                                    .when(step.error.is_some(), |d| {
                                        let step_copy_text = format_step_error_for_clipboard(
                                            &t.script_name,
                                            idx,
                                            step,
                                        );
                                        let started_ms = t.started_at_ms;
                                        let step_copied =
                                            self.last_copied_step == Some((started_ms, idx));
                                        d.child(
                                            Button::new(SharedString::from(format!(
                                                "trace-copy-step-{idx}"
                                            )))
                                            .outline()
                                            .xsmall()
                                            .icon(if step_copied {
                                                IconName::Check
                                            } else {
                                                IconName::Copy
                                            })
                                            .label(if step_copied { "Copied" } else { "Copy Error" })
                                            .tooltip("Copy formatted step failure details to clipboard")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    step_copy_text.clone(),
                                                ));
                                                this.last_copied_step = Some((started_ms, idx));
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .when(has_shot, |d| {
                                        let st_view = self.studio.clone();
                                        d.child(
                                            Button::new(SharedString::from(format!(
                                                "trace-shot-{idx}"
                                            )))
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::Image)
                                            .label(if is_selected { "Viewing" } else { "Screenshot" })
                                            .tooltip("Inspect screenshot captured at this trace step")
                                            .on_click(move |_, _, cx| {
                                                st_view.update(cx, |s, cx| {
                                                    s.select_trace_step(Some(idx), cx);
                                                });
                                            }),
                                        )
                                    }),
                            ),
                    );

                if has_shot {
                    let st_click = self.studio.clone();
                    row = row
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, _, cx| {
                            st_click.update(cx, |s, cx| s.select_trace_step(Some(idx), cx));
                        });
                }

                if let Some(ref matched) = step.matched_element {
                    row = row.child(
                        div()
                            .text_size(px(11.0))
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.text_secondary)
                            .child(format!(
                                "Matched #{} ({}) at ({:.0},{:.0} {:.0}×{:.0})",
                                matched.id,
                                matched.role.as_deref().unwrap_or("-"),
                                matched.bounds.x,
                                matched.bounds.y,
                                matched.bounds.width,
                                matched.bounds.height,
                            )),
                    );
                }

                if let Some(ref err) = step.error {
                    row = row.child(
                        div()
                            .p(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgba(0xef44441a))
                            .text_color(theme.danger)
                            .text_size(px(11.0))
                            .child(err.clone()),
                    );
                }

                list = list.child(row);
            }
        } else {
            let run_cta = Button::new("trace-empty-run-btn")
                .secondary()
                .small()
                .icon(IconName::Play)
                .label("Run Active Script")
                .tooltip("Execute the active test script (⌘R)")
                .on_click(move |_, _, cx| {
                    st_run_empty.update(cx, |s, cx| s.run_active_script(cx));
                });
            list = list.child(empty_state(
                IconName::Play,
                "No Test Trace Yet",
                "Run a TypeScript or JSON script (⌘R) to inspect step timings, matched locators, and failure screenshots.",
                Some(run_cta),
                &theme,
            ));
        }

        let mut left_header = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(summary_tag)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(summary_text),
            );

        if failed_count > 0 {
            left_header = left_header.child(
                segmented_track(&theme)
                    .child(
                        segmented_item("trace-filter-all", "All", None, !show_failed_only).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.failed_only = false;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        segmented_item(
                            "trace-filter-failed",
                            format!("Failed ({failed_count})"),
                            None,
                            show_failed_only,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.failed_only = true;
                            cx.notify();
                        })),
                    ),
            );
        }

        div()
            .id("tul-studio-trace-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(left_header)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .when_some(trace.clone(), |d, t| {
                                let trace_copy_text = format_trace_for_clipboard(&t);
                                let started_ms = t.started_at_ms;
                                let trace_copied = self.last_copied_trace_ms == Some(started_ms);
                                d.child(
                                    Button::new("trace-copy-btn")
                                        .outline()
                                        .xsmall()
                                        .icon(if trace_copied {
                                            IconName::Check
                                        } else {
                                            IconName::Copy
                                        })
                                        .label(if trace_copied {
                                            "Copied"
                                        } else {
                                            "Copy Trace"
                                        })
                                        .tooltip("Copy full trace summary to clipboard")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                trace_copy_text.clone(),
                                            ));
                                            this.last_copied_trace_ms = Some(started_ms);
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(selected_step.is_some(), |d| {
                                d.child(
                                    Button::new("trace-live-btn")
                                        .outline()
                                        .xsmall()
                                        .label("Back to Live")
                                        .on_click(move |_, _, cx| {
                                            st_live.update(cx, |s, cx| s.select_trace_step(None, cx));
                                        }),
                                )
                            })
                            .child(
                                Button::new("trace-run-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Play)
                                    .label(if is_running { "Running…" } else { "Re-run" })
                                    .tooltip("Re-run Active Script (⌘R)")
                                    .on_click(move |_, _, cx| {
                                        st_run.update(cx, |s, cx| s.run_active_script(cx));
                                    }),
                            ),
                    ),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::TestStep;

    #[test]
    fn format_trace_for_clipboard_includes_name_and_error() {
        let trace = RunTrace {
            script_name: "01_profile_form.ts".to_string(),
            started_at_ms: 1000,
            total_duration_ms: 420,
            passed: false,
            steps: vec![
                StepTrace {
                    index: 0,
                    summary: "Click submit-btn".to_string(),
                    step: TestStep::WaitMs { ms: 0 },
                    status: StepStatus::Passed,
                    duration_ms: 20,
                    error: None,
                    matched_element: None,
                    screenshot_png_base64: None,
                },
                StepTrace {
                    index: 1,
                    summary: "Expect status-banner ToHaveText".to_string(),
                    step: TestStep::WaitMs { ms: 0 },
                    status: StepStatus::Failed,
                    duration_ms: 400,
                    error: Some("Expected \"Saved\" got \"\"".to_string()),
                    matched_element: None,
                    screenshot_png_base64: None,
                },
            ],
        };

        let formatted = format_trace_for_clipboard(&trace);
        assert!(formatted.contains("Test: 01_profile_form.ts [FAIL]"));
        assert!(formatted.contains("Step 2: Expect status-banner ToHaveText"));
        assert!(formatted.contains("Error: Expected \"Saved\" got \"\""));

        let step_formatted =
            format_step_error_for_clipboard(&trace.script_name, 1, &trace.steps[1]);
        assert_eq!(
            step_formatted,
            "Test: 01_profile_form.ts\nStep 2: Expect status-banner ToHaveText\nError: Expected \"Saved\" got \"\""
        );
    }

    #[test]
    fn format_trace_for_clipboard_formats_passing_trace() {
        let trace = RunTrace {
            script_name: "02_tasks_and_resize.ts".to_string(),
            started_at_ms: 2000,
            total_duration_ms: 150,
            passed: true,
            steps: vec![StepTrace {
                index: 0,
                summary: "Resize viewport 820×620".to_string(),
                step: TestStep::WaitMs { ms: 0 },
                status: StepStatus::Passed,
                duration_ms: 150,
                error: None,
                matched_element: None,
                screenshot_png_base64: None,
            }],
        };

        let formatted = format_trace_for_clipboard(&trace);
        assert_eq!(
            formatted,
            "Test: 02_tasks_and_resize.ts [PASS]\nPassed (1/1 steps, 150ms)"
        );
    }
}
