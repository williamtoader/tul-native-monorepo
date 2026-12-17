use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::perf::InsightSeverity;
use crate::studio::panels::{empty_state, panel_toolbar, section_heading};
use crate::studio::state::StudioState;

pub struct PerfPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    last_copied_gen_ms: Option<u64>,
}

impl PerfPanel {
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
            last_copied_gen_ms: None,
        }
    }
}

fn kpi_card(
    title: &'static str,
    value: String,
    subtitle: String,
    theme: &tul_gpui::Theme,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(140.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .bg(theme.bg_tab)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_secondary)
                .child(title),
        )
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child(value),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(theme.text_secondary)
                .child(subtitle),
        )
}

impl Render for PerfPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (is_connected, is_profiling, is_benchmarking, samples, report) = {
            let s = self.studio.read(cx);
            (
                s.is_connected(),
                s.is_profiling,
                s.is_benchmarking,
                s.perf_samples.clone(),
                s.perf_report.clone(),
            )
        };

        let st_live = self.studio.clone();
        let st_bench = self.studio.clone();
        let st_empty_cta = self.studio.clone();
        let st_md = self.studio.clone();
        let st_json = self.studio.clone();
        let st_clear = self.studio.clone();

        let status_tag = if is_benchmarking {
            Tag::warning().outline().child("BENCHMARKING")
        } else if is_profiling {
            Tag::success().outline().child("LIVE")
        } else if report.is_some() {
            Tag::info().outline().child("REPORT READY")
        } else {
            Tag::secondary().outline().child("IDLE")
        };

        let mut right_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                if is_profiling {
                    Button::new("perf-live-btn")
                        .danger()
                        .xsmall()
                        .label("Stop Live")
                        .tooltip("Stop live performance profiling")
                } else {
                    Button::new("perf-live-btn")
                        .outline()
                        .xsmall()
                        .icon(IconName::Play)
                        .label("Start Live")
                        .tooltip("Start live CPU/FPS/memory profiling")
                }
                .on_click(move |_, _, cx| {
                    st_live.update(cx, |s, cx| {
                        if s.is_profiling {
                            s.stop_live_profiling(cx);
                        } else {
                            s.start_live_profiling(cx);
                        }
                    });
                }),
            )
            .child(
                Button::new("perf-bench-btn")
                    .secondary()
                    .xsmall()
                    .icon(IconName::Play)
                    .label(if is_benchmarking {
                        "Running…"
                    } else {
                        "Bench 12×"
                    })
                    .tooltip("Run 12× Burst Performance Benchmark")
                    .on_click(move |_, _, cx| {
                        st_bench.update(cx, |s, cx| s.run_perf_benchmark(12, cx));
                    }),
            )
            .child(
                Button::new("perf-export-md-btn")
                    .ghost()
                    .xsmall()
                    .label("MD")
                    .tooltip("Export Performance Report (Markdown)")
                    .on_click(move |_, _, cx| {
                        StudioState::export_perf_report_dialog(st_md.clone(), false, cx);
                    }),
            )
            .child(
                Button::new("perf-export-json-btn")
                    .ghost()
                    .xsmall()
                    .label("JSON")
                    .tooltip("Export Performance Report (JSON)")
                    .on_click(move |_, _, cx| {
                        StudioState::export_perf_report_dialog(st_json.clone(), true, cx);
                    }),
            );

        if let Some(ref rep) = report {
            let md = rep.to_markdown();
            let gen_ms = rep.generated_at_ms;
            let copied = self.last_copied_gen_ms == Some(gen_ms);
            right_actions = right_actions.child(
                Button::new("perf-copy-md-btn")
                    .outline()
                    .xsmall()
                    .icon(if copied {
                        IconName::Check
                    } else {
                        IconName::Copy
                    })
                    .label(if copied { "Copied" } else { "Copy MD" })
                    .tooltip("Copy Markdown performance report to clipboard")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(md.clone()));
                        this.last_copied_gen_ms = Some(gen_ms);
                        cx.notify();
                    })),
            );
        }

        right_actions = right_actions.child(
            Button::new("perf-clear-btn")
                .ghost()
                .xsmall()
                .label("Clear")
                .tooltip("Clear recorded performance samples and report")
                .on_click(move |_, _, cx| {
                    st_clear.update(cx, |s, cx| s.clear_perf_data(cx));
                }),
        );

        let mut body = div()
            .id("tul-studio-perf-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0));

        if let Some(ref rep) = report {
            let cpu_val = rep
                .avg_cpu_percent
                .map(|v| format!("{v:.1}%"))
                .unwrap_or_else(|| "—".to_string());
            let cpu_sub = rep
                .max_cpu_percent
                .map(|v| format!("Peak {v:.1}%"))
                .unwrap_or_else(|| "Unavailable".to_string());

            let rss_val = rep
                .avg_rss_mb
                .map(|v| format!("{v:.1} MB"))
                .unwrap_or_else(|| "—".to_string());
            let rss_sub = rep
                .max_rss_mb
                .map(|v| format!("Peak {v:.1} MB"))
                .unwrap_or_else(|| "Unavailable".to_string());

            let snap_val = format!("{:.1} ms", rep.snapshot_latency.p50_ms);
            let snap_sub = format!(
                "p95 {:.1}ms • max {:.1}ms ({} jank)",
                rep.snapshot_latency.p95_ms, rep.snapshot_latency.max_ms, rep.jank_frames
            );

            let shot_val = if rep.screenshot_latency.count > 0 {
                format!("{:.1} ms", rep.screenshot_latency.avg_ms)
            } else {
                "—".to_string()
            };
            let shot_sub = rep
                .estimated_capture_fps
                .map(|fps| format!("~{fps:.1} capture FPS"))
                .unwrap_or_else(|| "Run Benchmark for Metal FPS".to_string());

            let (ui_val, ui_sub) = rep
                .ui_complexity
                .as_ref()
                .map(|ui| {
                    (
                        format!("{} els", ui.element_count),
                        format!("{} visible • depth {}", ui.visible_count, ui.max_depth),
                    )
                })
                .unwrap_or_else(|| ("—".to_string(), "No snapshot".to_string()));

            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(kpi_card("SNAPSHOT p50", snap_val, snap_sub, &theme))
                    .child(kpi_card("METAL CAPTURE", shot_val, shot_sub, &theme))
                    .child(kpi_card("CPU", cpu_val, cpu_sub, &theme))
                    .child(kpi_card("MEMORY (RSS)", rss_val, rss_sub, &theme))
                    .child(kpi_card("UI TREE", ui_val, ui_sub, &theme)),
            );

            // Sparkline bar strip of recent snapshot latencies
            if !samples.is_empty() {
                let tail = &samples[samples.len().saturating_sub(48)..];
                let max_ms = tail
                    .iter()
                    .filter_map(|s| s.snapshot_ms)
                    .fold(10.0_f64, f64::max);
                let mut bars = div()
                    .h(px(36.0))
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap(px(2.0));
                for (i, s) in tail.iter().enumerate() {
                    let ms = s.snapshot_ms.unwrap_or(0.0);
                    let frac = (ms / max_ms).clamp(0.08, 1.0) as f32;
                    let bar_color = if ms > 50.0 {
                        rgb(0xef4444)
                    } else if ms > 33.3 {
                        rgb(0xf59e0b)
                    } else {
                        rgb(0x22c55e)
                    };
                    bars = bars.child(
                        div()
                            .id(SharedString::from(format!("perf-bar-{i}")))
                            .w(px(6.0))
                            .h(px(34.0 * frac))
                            .rounded(px(2.0))
                            .bg(bar_color),
                    );
                }
                body = body.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_tab)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_heading(
                            "SNAPSHOT LATENCY TIMELINE (GREEN <33ms, AMBER >33ms, RED >50ms)",
                            &theme,
                        ))
                        .child(bars),
                );
            }

            // Insights
            let mut insights_col = div().flex().flex_col().gap(px(6.0));
            for (idx, ins) in rep.insights.iter().enumerate() {
                let (tag, border_col) = match ins.severity {
                    InsightSeverity::Critical => (
                        Tag::danger().outline().child(ins.severity.label()),
                        rgb(0xef4444).into(),
                    ),
                    InsightSeverity::Warning => (
                        Tag::warning().outline().child(ins.severity.label()),
                        rgb(0xf59e0b).into(),
                    ),
                    InsightSeverity::Info => (
                        Tag::success().outline().child(ins.severity.label()),
                        theme.border,
                    ),
                };
                insights_col = insights_col.child(
                    div()
                        .id(SharedString::from(format!("perf-insight-{idx}")))
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_tab)
                        .border_1()
                        .border_color(border_col)
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(tag)
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format!("{}: {}", ins.category, ins.title)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(ins.detail.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.accent)
                                .child(format!("Recommendation: {}", ins.recommendation)),
                        ),
                );
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(section_heading("AUTOMATED INSIGHTS", &theme))
                    .child(insights_col),
            );

            // Slowest E2E steps if a RunTrace exists
            if let Some(ref tr) = rep.trace_summary
                && !tr.slowest_steps.is_empty()
            {
                let mut steps_col = div().flex().flex_col().gap(px(4.0));
                for st in &tr.slowest_steps {
                    steps_col = steps_col.child(
                        div()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(theme.bg_tab)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .child(format!("#{} {}", st.index + 1, st.summary))
                            .child(
                                div()
                                    .text_color(theme.text_secondary)
                                    .child(format!("{} ms", st.duration_ms)),
                            ),
                    );
                }
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_heading("SLOWEST E2E STEPS", &theme))
                        .child(steps_col),
                );
            }
        } else {
            let cta = if is_connected {
                Button::new("perf-empty-bench")
                    .secondary()
                    .small()
                    .icon(IconName::Play)
                    .label("Run Benchmark (12×)")
                    .tooltip("Run 12× burst RPC & frame latency benchmark")
                    .on_click(move |_, _, cx| {
                        st_empty_cta.update(cx, |s, cx| s.run_perf_benchmark(12, cx));
                    })
            } else {
                Button::new("perf-empty-launch")
                    .secondary()
                    .small()
                    .icon(IconName::Play)
                    .label("Launch Target App")
                    .tooltip("Launch the configured sandbox target app")
                    .on_click(move |_, _, cx| {
                        st_empty_cta.update(cx, |s, cx| s.launch(cx));
                    })
            };
            body = body.child(empty_state(
                IconName::Gauge,
                "No Performance Data",
                if is_connected {
                    "Run a 12× burst benchmark or start live profiling to inspect RPC latency, Metal capture FPS, CPU/RSS, and UI tree complexity."
                } else {
                    "Launch a target application in the Sandbox panel, then run a Benchmark or Live Profile to generate performance insights."
                },
                Some(cta),
                &theme,
            ));
        }

        div()
            .id("tul-studio-perf-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(status_tag)
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_secondary)
                                    .child(format!("{} samples", samples.len())),
                            ),
                    )
                    .child(right_actions),
            )
            .child(body)
    }
}
