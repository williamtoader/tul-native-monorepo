//! Performance profiling, UI complexity analysis, and report export for sandboxed GPUI apps.

use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::protocol::UiSnapshot;
use crate::runner::SandboxSession;
use crate::trace::RunTrace;

/// Summary percentiles for a series of latency measurements (in milliseconds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LatencyStats {
    pub count: usize,
    pub min_ms: f64,
    pub avg_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

impl LatencyStats {
    pub fn from_samples(samples: &[f64]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut sorted: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
        if sorted.is_empty() {
            return Self::default();
        }
        sorted.sort_by(|a, b| a.total_cmp(b));
        let count = sorted.len();
        let sum: f64 = sorted.iter().sum();
        let pct = |p: f64| -> f64 {
            let idx = ((p / 100.0) * (count.saturating_sub(1) as f64)).round() as usize;
            sorted[idx.min(count - 1)]
        };
        Self {
            count,
            min_ms: sorted[0],
            avg_ms: sum / (count as f64),
            p50_ms: pct(50.0),
            p95_ms: pct(95.0),
            p99_ms: pct(99.0),
            max_ms: sorted[count - 1],
        }
    }
}

/// Process-level CPU and memory metrics sampled from the OS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessStats {
    pub cpu_percent: f32,
    pub rss_mb: f64,
    pub virtual_mb: f64,
}

/// Samples CPU% and RSS/VSZ memory for `pid` using `ps` on Unix platforms.
pub fn sample_process_stats(pid: u32) -> Option<ProcessStats> {
    #[cfg(unix)]
    {
        let output = std::process::Command::new("ps")
            .args(["-o", "pcpu=,rss=,vsz=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut parts = text.split_whitespace();
        let cpu = parts.next()?.replace(',', ".").parse::<f32>().ok()?;
        let rss_kb = parts.next()?.parse::<f64>().ok()?;
        let vsz_kb = parts.next()?.parse::<f64>().ok()?;
        Some(ProcessStats {
            cpu_percent: cpu,
            rss_mb: rss_kb / 1024.0,
            virtual_mb: vsz_kb / 1024.0,
        })
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        None
    }
}

/// UI tree complexity breakdown derived from a [`UiSnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiComplexityStats {
    pub element_count: usize,
    pub visible_count: usize,
    pub hidden_count: usize,
    pub text_count: usize,
    pub max_depth: usize,
    pub role_counts: Vec<(String, usize)>,
}

impl UiComplexityStats {
    pub fn from_snapshot(snap: &UiSnapshot) -> Self {
        let element_count = snap.elements.len();
        let visible_count = snap.elements.iter().filter(|e| e.visible).count();
        let hidden_count = element_count.saturating_sub(visible_count);
        let text_count = snap.texts.len();
        let max_depth = snap.elements.iter().map(|e| e.path.len()).max().unwrap_or(0);

        let mut counts: HashMap<String, usize> = HashMap::new();
        for el in &snap.elements {
            let role = el.role.as_deref().unwrap_or("Generic").to_string();
            *counts.entry(role).or_insert(0) += 1;
        }
        let mut role_counts: Vec<(String, usize)> = counts.into_iter().collect();
        role_counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        Self {
            element_count,
            visible_count,
            hidden_count,
            text_count,
            max_depth,
            role_counts,
        }
    }
}

/// A single point-in-time performance sample from the sandboxed app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerfSample {
    pub timestamp_ms: u64,
    pub elapsed_ms: u64,
    pub ping_ms: Option<f64>,
    pub snapshot_ms: Option<f64>,
    pub screenshot_ms: Option<f64>,
    pub cpu_percent: Option<f32>,
    pub rss_mb: Option<f64>,
    pub element_count: usize,
    pub visible_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsightSeverity {
    Info,
    Warning,
    Critical,
}

impl InsightSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Critical => "CRITICAL",
        }
    }
}

/// Automated performance observation and optimization recommendation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfInsight {
    pub severity: InsightSeverity,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub recommendation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlowStepEntry {
    pub index: usize,
    pub summary: String,
    pub duration_ms: u64,
    pub passed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TracePerfSummary {
    pub script_name: String,
    pub total_duration_ms: u64,
    pub step_count: usize,
    pub failed_count: usize,
    pub slowest_steps: Vec<SlowStepEntry>,
}

/// Complete performance profiling and insight report for a sandboxed app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerfReport {
    pub generated_at_ms: u64,
    pub app_name: String,
    pub pid: u32,
    pub binary_path: String,
    pub viewport: (f32, f32),
    pub sample_count: usize,
    pub ping_latency: LatencyStats,
    pub snapshot_latency: LatencyStats,
    pub screenshot_latency: LatencyStats,
    pub estimated_capture_fps: Option<f64>,
    pub jank_frames: usize,
    pub avg_cpu_percent: Option<f32>,
    pub max_cpu_percent: Option<f32>,
    pub avg_rss_mb: Option<f64>,
    pub max_rss_mb: Option<f64>,
    pub ui_complexity: Option<UiComplexityStats>,
    pub trace_summary: Option<TracePerfSummary>,
    pub insights: Vec<PerfInsight>,
    pub samples: Vec<PerfSample>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Captures one round-trip performance sample (Ping, Snapshot, optional Screenshot, OS CPU/RSS).
pub fn capture_perf_sample(
    session: &SandboxSession,
    window_index: usize,
    include_screenshot: bool,
    started: Instant,
) -> (PerfSample, Option<UiSnapshot>) {
    let page = session.page_at(window_index);

    let t_ping = Instant::now();
    let ping_ms = page
        .ping()
        .ok()
        .map(|_| t_ping.elapsed().as_secs_f64() * 1000.0);

    let t_snap = Instant::now();
    let snap_opt = page.snapshot().ok();
    let snapshot_ms = snap_opt
        .as_ref()
        .map(|_| t_snap.elapsed().as_secs_f64() * 1000.0);

    let screenshot_ms = if include_screenshot {
        let t_shot = Instant::now();
        page.screenshot_base64()
            .ok()
            .map(|_| t_shot.elapsed().as_secs_f64() * 1000.0)
    } else {
        None
    };

    let proc_stats = sample_process_stats(session.app_pid());
    let (element_count, visible_count) = snap_opt
        .as_ref()
        .map(|s| {
            (
                s.elements.len(),
                s.elements.iter().filter(|e| e.visible).count(),
            )
        })
        .unwrap_or((0, 0));

    let sample = PerfSample {
        timestamp_ms: now_ms(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        ping_ms,
        snapshot_ms,
        screenshot_ms,
        cpu_percent: proc_stats.map(|p| p.cpu_percent),
        rss_mb: proc_stats.map(|p| p.rss_mb),
        element_count,
        visible_count,
    };

    (sample, snap_opt)
}

/// Runs a burst benchmark of `sample_count` iterations against `session`.
pub fn run_perf_benchmark(
    session: &SandboxSession,
    window_index: usize,
    sample_count: usize,
    include_screenshot: bool,
    on_sample: Option<&dyn Fn(&PerfSample)>,
) -> (Vec<PerfSample>, Option<UiSnapshot>) {
    let started = Instant::now();
    let count = sample_count.max(1);
    let mut samples = Vec::with_capacity(count);
    let mut latest_snap = None;

    for _ in 0..count {
        if !session.is_connected() {
            break;
        }
        let (sample, snap) =
            capture_perf_sample(session, window_index, include_screenshot, started);
        if snap.is_some() {
            latest_snap = snap;
        }
        if let Some(cb) = on_sample {
            cb(&sample);
        }
        samples.push(sample);
    }

    (samples, latest_snap)
}

/// Aggregates collected samples, snapshot complexity, and trace timings into a [`PerfReport`].
pub fn build_perf_report(
    app_name: String,
    pid: u32,
    binary_path: String,
    viewport: (f32, f32),
    samples: Vec<PerfSample>,
    latest_snapshot: Option<&UiSnapshot>,
    latest_trace: Option<&RunTrace>,
) -> PerfReport {
    let ping_vals: Vec<f64> = samples.iter().filter_map(|s| s.ping_ms).collect();
    let snap_vals: Vec<f64> = samples.iter().filter_map(|s| s.snapshot_ms).collect();
    let shot_vals: Vec<f64> = samples.iter().filter_map(|s| s.screenshot_ms).collect();

    let ping_latency = LatencyStats::from_samples(&ping_vals);
    let snapshot_latency = LatencyStats::from_samples(&snap_vals);
    let screenshot_latency = LatencyStats::from_samples(&shot_vals);

    let estimated_capture_fps = if screenshot_latency.count > 0 && screenshot_latency.avg_ms > 0.0
    {
        Some(1000.0 / screenshot_latency.avg_ms)
    } else {
        None
    };

    let jank_frames = snap_vals.iter().filter(|&&ms| ms > 33.3).count();

    let cpu_vals: Vec<f32> = samples.iter().filter_map(|s| s.cpu_percent).collect();
    let avg_cpu_percent = (!cpu_vals.is_empty())
        .then(|| cpu_vals.iter().sum::<f32>() / (cpu_vals.len() as f32));
    let max_cpu_percent = cpu_vals.iter().copied().reduce(f32::max);

    let rss_vals: Vec<f64> = samples.iter().filter_map(|s| s.rss_mb).collect();
    let avg_rss_mb =
        (!rss_vals.is_empty()).then(|| rss_vals.iter().sum::<f64>() / (rss_vals.len() as f64));
    let max_rss_mb = rss_vals.iter().copied().reduce(f64::max);

    let ui_complexity = latest_snapshot.map(UiComplexityStats::from_snapshot);
    let trace_summary = latest_trace.map(build_trace_summary);

    let insights = generate_insights(
        &snapshot_latency,
        &screenshot_latency,
        jank_frames,
        max_rss_mb,
        max_cpu_percent,
        ui_complexity.as_ref(),
        trace_summary.as_ref(),
    );

    PerfReport {
        generated_at_ms: now_ms(),
        app_name,
        pid,
        binary_path,
        viewport,
        sample_count: samples.len(),
        ping_latency,
        snapshot_latency,
        screenshot_latency,
        estimated_capture_fps,
        jank_frames,
        avg_cpu_percent,
        max_cpu_percent,
        avg_rss_mb,
        max_rss_mb,
        ui_complexity,
        trace_summary,
        insights,
        samples,
    }
}

fn build_trace_summary(trace: &RunTrace) -> TracePerfSummary {
    let mut ranked: Vec<SlowStepEntry> = trace
        .steps
        .iter()
        .map(|s| SlowStepEntry {
            index: s.index,
            summary: s.summary.clone(),
            duration_ms: s.duration_ms,
            passed: s.status == crate::trace::StepStatus::Passed,
        })
        .collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
    ranked.truncate(5);

    TracePerfSummary {
        script_name: trace.script_name.clone(),
        total_duration_ms: trace.total_duration_ms,
        step_count: trace.steps.len(),
        failed_count: trace
            .steps
            .iter()
            .filter(|s| s.status == crate::trace::StepStatus::Failed)
            .count(),
        slowest_steps: ranked,
    }
}

fn generate_insights(
    snapshot: &LatencyStats,
    screenshot: &LatencyStats,
    jank_frames: usize,
    max_rss_mb: Option<f64>,
    max_cpu_percent: Option<f32>,
    ui: Option<&UiComplexityStats>,
    trace: Option<&TracePerfSummary>,
) -> Vec<PerfInsight> {
    let mut insights = Vec::new();

    if snapshot.count > 0 && snapshot.p95_ms > 50.0 {
        insights.push(PerfInsight {
            severity: if snapshot.p95_ms > 120.0 {
                InsightSeverity::Critical
            } else {
                InsightSeverity::Warning
            },
            category: "UI Thread / Snapshot".to_string(),
            title: format!("High UI snapshot p95 latency ({:.1} ms)", snapshot.p95_ms),
            detail: format!(
                "Snapshot RPC took p50={:.1}ms, p95={:.1}ms, max={:.1}ms ({} jank samples >33ms).",
                snapshot.p50_ms, snapshot.p95_ms, snapshot.max_ms, jank_frames
            ),
            recommendation: "Reduce per-frame layout work, virtualize long lists, or avoid expensive synchronous work on the GPUI main thread.".to_string(),
        });
    }

    if screenshot.count > 0 && screenshot.p95_ms > 120.0 {
        insights.push(PerfInsight {
            severity: InsightSeverity::Warning,
            category: "Render / Capture".to_string(),
            title: format!(
                "Slow Metal frame capture (p95 {:.1} ms)",
                screenshot.p95_ms
            ),
            detail: format!(
                "Average screenshot capture took {:.1} ms (max {:.1} ms).",
                screenshot.avg_ms, screenshot.max_ms
            ),
            recommendation: "High-resolution viewports or heavy overdraw slow GPU readback; test at smaller viewports or reduce redundant repaints.".to_string(),
        });
    }

    if let Some(ui) = ui
        && (ui.element_count > 350 || ui.max_depth > 18)
    {
        insights.push(PerfInsight {
            severity: if ui.element_count > 700 {
                InsightSeverity::Critical
            } else {
                InsightSeverity::Warning
            },
            category: "DOM / Widget Tree".to_string(),
            title: format!(
                "Dense UI tree ({} elements, depth {})",
                ui.element_count, ui.max_depth
            ),
            detail: format!(
                "{} visible and {} hidden instrumented elements across depth {}.",
                ui.visible_count, ui.hidden_count, ui.max_depth
            ),
            recommendation: "Virtualize off-screen rows/items and avoid rendering hidden subtrees that do not need to be mounted.".to_string(),
        });
    }

    if let Some(rss) = max_rss_mb
        && rss > 512.0
    {
        insights.push(PerfInsight {
            severity: if rss > 1024.0 {
                InsightSeverity::Critical
            } else {
                InsightSeverity::Warning
            },
            category: "Memory".to_string(),
            title: format!("Elevated process RSS ({rss:.1} MB)"),
            detail: format!("Peak resident memory reached {rss:.1} MB during profiling."),
            recommendation: "Check RenderImage/texture cleanup (`cx.drop_image`) and large cached buffers.".to_string(),
        });
    }

    if let Some(cpu) = max_cpu_percent
        && cpu > 85.0
    {
        insights.push(PerfInsight {
            severity: InsightSeverity::Warning,
            category: "CPU".to_string(),
            title: format!("High peak CPU usage ({cpu:.1}%)"),
            detail: format!("Target process peaked at {cpu:.1}% CPU."),
            recommendation: "Inspect continuous animations, timers, or polling loops causing idle CPU wakeups.".to_string(),
        });
    }

    if let Some(t) = trace
        && let Some(slowest) = t.slowest_steps.first()
        && slowest.duration_ms > 1500
    {
        insights.push(PerfInsight {
            severity: InsightSeverity::Warning,
            category: "E2E Step Timing".to_string(),
            title: format!("Slow E2E step ({} ms)", slowest.duration_ms),
            detail: format!(
                "Step #{} ({}) in '{}' took {} ms.",
                slowest.index + 1,
                slowest.summary,
                t.script_name,
                slowest.duration_ms
            ),
            recommendation: "Verify whether auto-wait polling waited on an animation or missing locator.".to_string(),
        });
    }

    if insights.is_empty() {
        insights.push(PerfInsight {
            severity: InsightSeverity::Info,
            category: "Overall Health".to_string(),
            title: "Responsive UI & healthy resource footprint".to_string(),
            detail: format!(
                "Snapshot p95={:.1}ms across {} samples with no latency, memory, or tree-density bottlenecks detected.",
                snapshot.p95_ms, snapshot.count
            ),
            recommendation: "Run a burst benchmark during heavy user interactions or resize stress tests to validate peak behavior.".to_string(),
        });
    }

    insights
}

impl PerfReport {
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# TulStudio Performance Report — {}\n\n", self.app_name));
        out.push_str(&format!(
            "- **Binary**: `{}`\n- **PID**: `{}`\n- **Viewport**: `{:.0}×{:.0}`\n- **Samples**: `{}`\n\n",
            self.binary_path, self.pid, self.viewport.0, self.viewport.1, self.sample_count
        ));

        out.push_str("## Latency Metrics (ms)\n\n");
        out.push_str("| Metric | Count | Min | Avg | p50 | p95 | p99 | Max |\n");
        out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for (name, st) in [
            ("Ping", &self.ping_latency),
            ("UI Snapshot", &self.snapshot_latency),
            ("Metal Screenshot", &self.screenshot_latency),
        ] {
            out.push_str(&format!(
                "| {name} | {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |\n",
                st.count, st.min_ms, st.avg_ms, st.p50_ms, st.p95_ms, st.p99_ms, st.max_ms
            ));
        }

        out.push_str("\n## Resource & Frame Summary\n\n");
        out.push_str(&format!(
            "- **Snapshot Jank (>33.3ms)**: `{}`\n",
            self.jank_frames
        ));
        if let Some(fps) = self.estimated_capture_fps {
            out.push_str(&format!("- **Estimated Capture Throughput**: `{fps:.1} FPS`\n"));
        }
        if let (Some(avg), Some(max)) = (self.avg_cpu_percent, self.max_cpu_percent) {
            out.push_str(&format!("- **CPU Usage**: avg `{avg:.1}%`, peak `{max:.1}%`\n"));
        }
        if let (Some(avg), Some(max)) = (self.avg_rss_mb, self.max_rss_mb) {
            out.push_str(&format!(
                "- **Memory (RSS)**: avg `{avg:.1} MB`, peak `{max:.1} MB`\n"
            ));
        }

        if let Some(ref ui) = self.ui_complexity {
            out.push_str("\n## UI Tree Complexity\n\n");
            out.push_str(&format!(
                "- **Elements**: `{}` (`{}` visible, `{}` hidden)\n- **Text Nodes**: `{}`\n- **Max Tree Depth**: `{}`\n",
                ui.element_count, ui.visible_count, ui.hidden_count, ui.text_count, ui.max_depth
            ));
            if !ui.role_counts.is_empty() {
                out.push_str("- **Top Roles**: ");
                let top: Vec<String> = ui
                    .role_counts
                    .iter()
                    .take(8)
                    .map(|(r, c)| format!("{r} ({c})"))
                    .collect();
                out.push_str(&top.join(", "));
                out.push('\n');
            }
        }

        if let Some(ref t) = self.trace_summary {
            out.push_str(&format!(
                "\n## Latest E2E Trace (`{}`)\n\n- **Total Duration**: `{} ms` across `{}` steps (`{}` failed)\n",
                t.script_name, t.total_duration_ms, t.step_count, t.failed_count
            ));
            if !t.slowest_steps.is_empty() {
                out.push_str("\n| Step | Summary | Duration | Status |\n| ---: | --- | ---: | --- |\n");
                for st in &t.slowest_steps {
                    out.push_str(&format!(
                        "| #{} | {} | {} ms | {} |\n",
                        st.index + 1,
                        st.summary,
                        st.duration_ms,
                        if st.passed { "PASS" } else { "FAIL" }
                    ));
                }
            }
        }

        out.push_str("\n## Insights & Recommendations\n\n");
        for insight in &self.insights {
            out.push_str(&format!(
                "- **[{}] {} — {}**: {} *Recommendation:* {}\n",
                insight.severity.label(),
                insight.category,
                insight.title,
                insight.detail,
                insight.recommendation
            ));
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ElementInfo, RectDto, WindowInfo};
    use crate::script::TestStep;
    use crate::trace::{StepStatus, StepTrace};

    #[test]
    fn latency_stats_percentiles_and_empty_handling() {
        let empty = LatencyStats::from_samples(&[]);
        assert_eq!(empty.count, 0);
        assert_eq!(empty.avg_ms, 0.0);

        let stats = LatencyStats::from_samples(&[10.0, 50.0, 20.0, 40.0, 30.0]);
        assert_eq!(stats.count, 5);
        assert_eq!(stats.min_ms, 10.0);
        assert_eq!(stats.max_ms, 50.0);
        assert_eq!(stats.p50_ms, 30.0);
        assert_eq!(stats.p95_ms, 50.0);
        assert!((stats.avg_ms - 30.0).abs() < 1e-6);
    }

    #[test]
    fn ui_complexity_stats_computes_counts_depth_and_roles() {
        let snap = UiSnapshot {
            window: WindowInfo {
                window_id: 1,
                index: 0,
                width: 800.0,
                height: 600.0,
                origin_x: 0.0,
                origin_y: 0.0,
                is_active: true,
            },
            elements: vec![
                ElementInfo {
                    path: vec!["root".into(), "btn-1".into()],
                    id: "btn-1".into(),
                    role: Some("Button".into()),
                    label: Some("Run".into()),
                    description: None,
                    placeholder: None,
                    value: None,
                    text: None,
                    bounds: RectDto::new(0.0, 0.0, 80.0, 24.0),
                    visible: true,
                    focused: None,
                    disabled: None,
                    checked: None,
                    indeterminate: None,
                    selected: None,
                    expanded: None,
                },
                ElementInfo {
                    path: vec!["root".into(), "panel".into(), "hidden-btn".into()],
                    id: "hidden-btn".into(),
                    role: Some("Button".into()),
                    label: None,
                    description: None,
                    placeholder: None,
                    value: None,
                    text: None,
                    bounds: RectDto::new(0.0, 0.0, 10.0, 10.0),
                    visible: false,
                    focused: None,
                    disabled: None,
                    checked: None,
                    indeterminate: None,
                    selected: None,
                    expanded: None,
                },
            ],
            texts: Vec::new(),
            timestamp_ms: 1,
        };

        let ui = UiComplexityStats::from_snapshot(&snap);
        assert_eq!(ui.element_count, 2);
        assert_eq!(ui.visible_count, 1);
        assert_eq!(ui.hidden_count, 1);
        assert_eq!(ui.max_depth, 3);
        assert_eq!(ui.role_counts, vec![("Button".to_string(), 2)]);
    }

    #[test]
    fn build_perf_report_generates_insights_markdown_and_json() {
        let samples = vec![
            PerfSample {
                timestamp_ms: 100,
                elapsed_ms: 10,
                ping_ms: Some(1.5),
                snapshot_ms: Some(65.0),
                screenshot_ms: Some(150.0),
                cpu_percent: Some(91.0),
                rss_mb: Some(620.0),
                element_count: 400,
                visible_count: 350,
            },
        ];
        let trace = RunTrace {
            script_name: "smoke.ts".to_string(),
            started_at_ms: 100,
            total_duration_ms: 1800,
            passed: true,
            steps: vec![StepTrace {
                index: 0,
                summary: "Click run".to_string(),
                step: TestStep::WaitMs { ms: 0 },
                status: StepStatus::Passed,
                duration_ms: 1600,
                error: None,
                matched_element: None,
                screenshot_png_base64: None,
            }],
        };

        let report = build_perf_report(
            "tul-studio".to_string(),
            1234,
            "/usr/local/bin/tul-studio".to_string(),
            (1440.0, 900.0),
            samples,
            None,
            Some(&trace),
        );

        assert!(report
            .insights
            .iter()
            .any(|i| i.severity == InsightSeverity::Warning && i.category.contains("Snapshot")));
        assert!(report
            .insights
            .iter()
            .any(|i| i.category == "Memory"));
        assert!(report.insights.iter().any(|i| i.category == "CPU"));

        let md = report.to_markdown();
        assert!(md.contains("# TulStudio Performance Report — tul-studio"));
        assert!(md.contains("## Latency Metrics (ms)"));
        assert!(md.contains("## Insights & Recommendations"));

        let json = report.to_json_pretty().expect("serialize report json");
        let parsed: PerfReport = serde_json::from_str(&json).expect("round-trip report json");
        assert_eq!(parsed.app_name, "tul-studio");
        assert_eq!(parsed.pid, 1234);
    }

    #[test]
    fn sample_process_stats_reads_current_process() {
        #[cfg(unix)]
        {
            let stats = sample_process_stats(std::process::id())
                .expect("expected ps to return process stats on unix");
            assert!(stats.rss_mb > 0.0);
        }
    }
}
