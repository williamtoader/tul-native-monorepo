use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Entity};

use crate::perf::{build_perf_report, capture_perf_sample, run_perf_benchmark, PerfSample};
use crate::protocol::UiSnapshot;

use super::StudioState;

impl StudioState {
    pub fn clear_perf_data(&mut self, cx: &mut Context<Self>) {
        self.perf_samples.clear();
        self.perf_report = None;
        self.notify_devtools(cx);
    }

    pub fn rebuild_perf_report(&mut self) {
        let (app_name, pid) = self
            .session
            .as_ref()
            .map(|s| (s.app_name().to_string(), s.app_pid()))
            .unwrap_or_else(|| ("target-app".to_string(), 0));
        self.perf_report = Some(build_perf_report(
            app_name,
            pid,
            self.custom_program.clone(),
            (self.viewport_w, self.viewport_h),
            self.perf_samples.clone(),
            self.snapshot.as_ref(),
            self.run_trace.as_ref(),
        ));
    }

    pub fn stop_live_profiling(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.perf_stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if self.is_profiling {
            self.is_profiling = false;
            self.notify_devtools(cx);
        }
    }

    pub fn start_live_profiling(&mut self, cx: &mut Context<Self>) {
        if self.is_profiling || self.is_benchmarking || self.is_busy {
            return;
        }
        let Some(session) = self.session.clone() else {
            self.last_error = Some("Launch a target app before starting profiling".to_string());
            self.notify_devtools(cx);
            return;
        };
        if !session.is_connected() {
            self.last_error = Some("Sandbox session is disconnected".to_string());
            self.notify_devtools(cx);
            return;
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        self.perf_stop_flag = Some(stop_flag.clone());
        self.is_profiling = true;
        self.last_error = None;
        self.status_text = "Live profiling active".to_string();
        self.notify_devtools(cx);

        let (tx, rx) = async_channel::unbounded::<(PerfSample, Option<UiSnapshot>)>();
        let win_idx = self.active_window_index;
        let session_bg = session.clone();

        let bg = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                let started = Instant::now();
                while !stop_flag.load(Ordering::SeqCst) && session_bg.is_connected() {
                    let (sample, snap) = capture_perf_sample(&session_bg, win_idx, false, started);
                    if tx.send_blocking((sample, snap)).is_err() {
                        break;
                    }
                    for _ in 0..10 {
                        if stop_flag.load(Ordering::SeqCst) {
                            break;
                        }
                        bg.timer(Duration::from_millis(50)).await;
                    }
                }
            })
            .detach();

        cx.spawn(async move |weak, cx| {
            while let Ok((sample, snap)) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        this.perf_samples.push(sample);
                        if this.perf_samples.len() > 240 {
                            let excess = this.perf_samples.len() - 240;
                            this.perf_samples.drain(..excess);
                        }
                        if let Some(s) = snap {
                            this.snapshot = Some(s);
                        }
                        this.rebuild_perf_report();
                        this.notify_devtools(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
            let _ = weak.update(cx, |this, cx| {
                this.is_profiling = false;
                this.perf_stop_flag = None;
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub fn run_perf_benchmark(&mut self, sample_count: usize, cx: &mut Context<Self>) {
        if self.is_benchmarking || self.is_busy {
            return;
        }
        self.stop_live_profiling(cx);
        let Some(session) = self.session.clone() else {
            self.last_error = Some("Launch a target app before running benchmark".to_string());
            self.notify_devtools(cx);
            return;
        };
        if !session.is_connected() {
            self.last_error = Some("Sandbox session is disconnected".to_string());
            self.notify_devtools(cx);
            return;
        }

        self.is_benchmarking = true;
        self.perf_samples.clear();
        self.perf_report = None;
        self.last_error = None;
        self.status_text = format!("Running {sample_count}× perf benchmark...");
        self.notify_devtools(cx);

        let (tx, rx) = async_channel::unbounded::<PerfSample>();
        let win_idx = self.active_window_index;
        let session_bg = session.clone();
        let bg = cx.background_executor().spawn(async move {
            let tx_cb = tx.clone();
            let (samples, latest_snap) = run_perf_benchmark(
                &session_bg,
                win_idx,
                sample_count,
                true,
                Some(&move |sample| {
                    let _ = tx_cb.send_blocking(sample.clone());
                }),
            );
            drop(tx);
            (samples, latest_snap)
        });

        cx.spawn(async move |weak, cx| {
            while let Ok(sample) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        this.perf_samples.push(sample);
                        this.rebuild_perf_report();
                        this.notify_devtools(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
            let (samples, latest_snap) = bg.await;
            let _ = weak.update(cx, |this, cx| {
                this.is_benchmarking = false;
                this.perf_samples = samples;
                if let Some(s) = latest_snap {
                    this.snapshot = Some(s);
                }
                this.rebuild_perf_report();
                if let Some(ref r) = this.perf_report {
                    this.status_text = format!(
                        "Perf benchmark done: snap p95={:.1}ms, {} insights",
                        r.snapshot_latency.p95_ms,
                        r.insights.len()
                    );
                    if let Some(ref sess) = this.session {
                        sess.push_studio_log(format!(
                            "Perf report ready ({} samples, snap p95={:.1}ms)",
                            r.sample_count, r.snapshot_latency.p95_ms
                        ));
                    }
                }
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub fn export_perf_report_dialog(studio: Entity<Self>, as_json: bool, cx: &mut App) {
        let report_opt = studio.update(cx, |s, _| {
            if s.perf_report.is_none() && (!s.perf_samples.is_empty() || s.snapshot.is_some()) {
                s.rebuild_perf_report();
            }
            s.perf_report.clone()
        });
        let Some(report) = report_opt else {
            studio.update(cx, |s, cx| {
                s.last_error = Some("No performance data yet — run a benchmark or live profile first".to_string());
                s.notify_devtools(cx);
            });
            return;
        };

        let ext = if as_json { "json" } else { "md" };
        let suggested = format!("{}-perf-report.{ext}", report.app_name);
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));

        cx.spawn(async move |cx| {
            let Ok(Ok(Some(mut path))) = rx.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            let content = if as_json {
                report.to_json_pretty()
            } else {
                Ok(report.to_markdown())
            };
            let res = content.and_then(|txt| {
                fs::write(&path, txt).map_err(|e| format!("Failed to write {}: {e}", path.display()))
            });
            cx.update(|cx| {
                studio.update(cx, |s, cx| {
                    match res {
                        Ok(()) => {
                            s.last_error = None;
                            s.status_text = format!("Exported perf report: {}", path.display());
                            if let Some(ref sess) = s.session {
                                sess.push_studio_log(format!(
                                    "Exported perf report to {}",
                                    path.display()
                                ));
                            }
                        }
                        Err(err) => {
                            s.last_error = Some(err.clone());
                            s.status_text = format!("Export failed: {err}");
                        }
                    }
                    s.notify_devtools(cx);
                });
            });
        })
        .detach();
    }

}
