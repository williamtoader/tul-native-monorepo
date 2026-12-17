use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, Context, Entity, PathPromptOptions};

use crate::js_engine::{
    demo_form_ts, demo_tasks_and_resize_ts, generate_ts_test, load_suite_folder, run_js_test,
    run_suite_script, tul_paint_smoke_ts, JsRunOptions, SuiteScriptKind,
};
use crate::runner::{decode_png_base64, SandboxSession};
use crate::script::{
    demo_form_script, demo_tasks_and_resize_script, tul_demo_workspace_script, TestScript,
    TestStep,
};
use crate::trace::RunTrace;

use super::{capture_frame, decode_png_to_render_image, CapturedFrame, ScriptMode, StudioState};

impl StudioState {
    pub fn set_script_mode(&mut self, mode: ScriptMode, cx: &mut Context<Self>) {
        if self.script_mode != mode {
            self.script_mode = mode;
            self.notify_devtools(cx);
            self.notify_chrome(cx);
        }
    }

    pub fn set_ts_source(&mut self, source: String) {
        self.ts_source = source;
    }

    pub fn load_ts_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        self.ts_source = match index {
            0 => demo_form_ts(),
            1 => demo_tasks_and_resize_ts(),
            _ => tul_paint_smoke_ts(),
        };
        self.ts_revision += 1;
        self.script_mode = ScriptMode::TypeScript;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn sync_steps_to_ts(&mut self, cx: &mut Context<Self>) {
        self.ts_source = generate_ts_test(&self.script);
        self.ts_revision += 1;
        self.script_mode = ScriptMode::TypeScript;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn open_suite_folder_dialog(studio: Entity<Self>, cx: &mut App) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Test Suite Folder".into()),
        });

        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            cx.update(|cx| {
                studio.update(cx, |s, cx| s.load_suite_from_dir(dir, cx));
            });
        })
        .detach();
    }

    pub fn load_suite_from_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        match load_suite_folder(&dir) {
            Ok(scripts) => {
                let count = scripts.len();
                let folder_name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| dir.display().to_string());
                self.suite_dir = Some(dir);
                self.suite_scripts = scripts;
                self.suite_results.clear();
                self.active_suite_index = None;
                self.last_error = None;
                self.status_text = format!("Loaded {count} suite scripts from {folder_name}");
                if let Some(ref s) = self.session {
                    s.push_studio_log(format!("Loaded {count} suite scripts from {folder_name}"));
                }
                self.select_suite_script(0, cx);
            }
            Err(err) => {
                self.last_error = Some(err.clone());
                self.status_text = format!("Open folder failed: {err}");
                self.notify_devtools(cx);
                self.notify_chrome(cx);
            }
        }
    }

    pub fn reload_suite_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = self.suite_dir.clone() {
            self.load_suite_from_dir(dir, cx);
        }
    }

    pub fn close_suite_folder(&mut self, cx: &mut Context<Self>) {
        self.suite_dir = None;
        self.suite_scripts.clear();
        self.active_suite_index = None;
        self.suite_results.clear();
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn select_suite_script(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.suite_scripts.get(index).cloned() else {
            return;
        };
        self.active_suite_index = Some(index);
        match entry.kind {
            SuiteScriptKind::TypeScript | SuiteScriptKind::JavaScript => {
                self.ts_source = entry.content;
                self.ts_revision += 1;
                self.script_mode = ScriptMode::TypeScript;
                self.last_error = None;
            }
            SuiteScriptKind::Json => match serde_json::from_str::<TestScript>(&entry.content) {
                Ok(parsed) => {
                    if let Some((w, h)) = parsed.viewport {
                        self.viewport_w = w;
                        self.viewport_h = h;
                    }
                    self.script = parsed;
                    self.script_revision += 1;
                    self.script_mode = ScriptMode::Json;
                    self.last_error = None;
                }
                Err(err) => {
                    self.last_error = Some(format!(
                        "Invalid JSON in {}: {err}",
                        entry.relative_path
                    ));
                }
            },
        }
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn run_suite_all(&mut self, cx: &mut Context<Self>) {
        if self.suite_scripts.is_empty() {
            self.run_active_script(cx);
            return;
        }
        let Some(session) = self.prepare_script_run("Test Suite", cx) else {
            return;
        };
        self.suite_results.clear();

        let include_shot = self.live_preview_enabled;
        let scripts = self.suite_scripts.clone();
        let (progress_tx, progress_rx) =
            async_channel::unbounded::<(usize, RunTrace, Option<bool>)>();
        let session_bg = session.clone();
        let bg_task = cx.background_executor().spawn(async move {
            let total = scripts.len();
            let mut passed_count = 0usize;
            let mut last_trace: Option<RunTrace> = None;
            let mut results: Vec<(usize, bool)> = Vec::with_capacity(total);

            for (idx, item) in scripts.into_iter().enumerate() {
                let tx_cb = progress_tx.clone();
                let cb: crate::js_engine::TraceProgressCallback = Arc::new(move |trace| {
                    let _ = tx_cb.send_blocking((idx, trace.clone(), None));
                });
                let trace = run_suite_script(
                    &session_bg,
                    &item,
                    JsRunOptions::default(),
                    Some(cb),
                );
                let ok = trace.passed;
                if ok {
                    passed_count += 1;
                }
                results.push((idx, ok));
                let _ = progress_tx.send_blocking((idx, trace.clone(), Some(ok)));
                last_trace = Some(trace);
            }
            drop(progress_tx);
            let frame = capture_frame(&session_bg, 0, include_shot).ok();
            (last_trace, passed_count, total, results, frame)
        });

        cx.spawn(async move |weak, cx| {
            while let Ok((idx, trace, finished)) = progress_rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        this.active_suite_index = Some(idx);
                        if let Some(ok) = finished {
                            this.suite_results.insert(idx, ok);
                        }
                        this.run_trace = Some(trace);
                        this.notify_devtools(cx);
                        this.notify_chrome(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }

            let (last_trace, passed_count, total, results, frame) = bg_task.await;
            let _ = weak.update(cx, |this, cx| {
                for (idx, ok) in results {
                    this.suite_results.insert(idx, ok);
                }
                if let Some(trace) = last_trace {
                    this.finish_script_run(trace, frame, cx);
                } else {
                    this.is_running_script = false;
                }
                this.status_text = if passed_count == total {
                    format!("Suite PASS ({passed_count}/{total} scripts)")
                } else {
                    format!("Suite FAIL ({passed_count}/{total} scripts passed)")
                };
                this.notify_devtools(cx);
                this.notify_chrome(cx);
            });
        })
        .detach();
    }

    pub fn run_active_script(&mut self, cx: &mut Context<Self>) {
        match self.script_mode {
            ScriptMode::TypeScript => self.run_current_ts_script(cx),
            ScriptMode::Json => self.run_current_script(cx),
        }
    }

    pub fn run_current_ts_script(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.prepare_script_run("TypeScript E2E", cx) else {
            return;
        };
        let source = self.ts_source.clone();
        let include_shot = self.live_preview_enabled;
        let (progress_tx, progress_rx) = async_channel::unbounded::<RunTrace>();
        let session_bg = session.clone();
        let bg_task = cx.background_executor().spawn(async move {
            let tx_cb = progress_tx.clone();
            let cb: crate::js_engine::TraceProgressCallback = Arc::new(move |trace| {
                let _ = tx_cb.send_blocking(trace.clone());
            });
            let final_trace = run_js_test(
                &session_bg,
                &source,
                JsRunOptions {
                    script_name: "Studio TypeScript".to_string(),
                    ..Default::default()
                },
                Some(cb),
            );
            drop(progress_tx);
            let frame = capture_frame(&session_bg, 0, include_shot).ok();
            (final_trace, frame)
        });
        self.spawn_trace_watcher(progress_rx, bg_task, cx);
    }

    pub fn run_current_script(&mut self, cx: &mut Context<Self>) {
        let script = self.script.clone();
        self.run_script_internal(script, cx);
    }

    pub fn run_single_step(&mut self, step: TestStep, cx: &mut Context<Self>) {
        let script = TestScript {
            name: format!("Single Step: {}", step.summary()),
            description: String::new(),
            viewport: None,
            steps: vec![step],
        };
        self.run_script_internal(script, cx);
    }

    fn prepare_script_run(
        &mut self,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<SandboxSession>> {
        if self.is_running_script || self.is_busy {
            return None;
        }
        let Some(session) = self.session.clone() else {
            self.last_error = Some("Launch a sandbox app before running a script".to_string());
            self.notify_devtools(cx);
            self.notify_chrome(cx);
            return None;
        };
        if !session.is_connected() {
            self.last_error = Some("Sandbox session is disconnected".to_string());
            self.notify_devtools(cx);
            self.notify_chrome(cx);
            return None;
        }

        self.is_running_script = true;
        self.selected_trace_step = None;
        for (_, prev) in self.trace_screenshots.drain() {
            cx.drop_image(prev, None);
        }
        self.last_error = None;
        self.status_text = format!("Running: {label}");
        self.notify_devtools(cx);
        self.notify_chrome(cx);
        Some(session)
    }

    fn spawn_trace_watcher(
        &self,
        progress_rx: async_channel::Receiver<RunTrace>,
        bg_task: gpui_kit::Task<(RunTrace, Option<CapturedFrame>)>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |weak, cx| {
            while let Ok(trace) = progress_rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        this.run_trace = Some(trace);
                        this.notify_devtools(cx);
                        this.notify_chrome(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }

            let (final_trace, frame) = bg_task.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_script_run(final_trace, frame, cx);
            });
        })
        .detach();
    }

    fn finish_script_run(
        &mut self,
        final_trace: RunTrace,
        frame: Option<CapturedFrame>,
        cx: &mut Context<Self>,
    ) {
        self.is_running_script = false;
        for (i, st) in final_trace.steps.iter().enumerate() {
            if let Some(ref b64) = st.screenshot_png_base64
                && let Ok(bytes) = decode_png_base64(b64)
                && let Ok(render_img) = decode_png_to_render_image(&bytes)
            {
                self.trace_screenshots.insert(i, render_img);
            }
        }
        let passed = final_trace.passed;
        let total = final_trace.steps.len();
        let ms = final_trace.total_duration_ms;
        self.status_text = if passed {
            format!("PASS ({total} steps, {ms}ms)")
        } else {
            "FAIL — inspect Test Trace panel".to_string()
        };
        if let Some(err) = final_trace.steps.iter().find_map(|s| s.error.clone()) {
            self.last_error = Some(err);
        }
        self.run_trace = Some(final_trace);
        if let Some(f) = frame {
            self.apply_captured_frame(f, cx);
        }
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    fn run_script_internal(&mut self, script: TestScript, cx: &mut Context<Self>) {
        let Some(session) = self.prepare_script_run(&script.name.clone(), cx) else {
            return;
        };

        let include_shot = self.live_preview_enabled;
        let (progress_tx, progress_rx) = async_channel::unbounded::<RunTrace>();
        let session_bg = session.clone();
        let bg_task = cx.background_executor().spawn(async move {
            let tx_cb = progress_tx.clone();
            let final_trace = session_bg.run_script(
                &script,
                Some(&move |trace| {
                    let _ = tx_cb.send_blocking(trace.clone());
                }),
            );
            drop(progress_tx);
            let frame = capture_frame(&session_bg, 0, include_shot).ok();
            (final_trace, frame)
        });

        self.spawn_trace_watcher(progress_rx, bg_task, cx);
    }

    pub fn load_preset_script(&mut self, index: usize, cx: &mut Context<Self>) {
        self.script = match index {
            0 => demo_form_script(),
            1 => demo_tasks_and_resize_script(),
            _ => tul_demo_workspace_script(),
        };
        if let Some((w, h)) = self.script.viewport {
            self.viewport_w = w;
            self.viewport_h = h;
        }
        self.script_revision += 1;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn append_step(&mut self, step: TestStep, cx: &mut Context<Self>) {
        self.script.steps.push(step);
        self.script_revision += 1;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn remove_step(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.script.steps.len() {
            self.script.steps.remove(index);
            self.script_revision += 1;
            self.notify_devtools(cx);
            self.notify_chrome(cx);
        }
    }

    pub fn clear_steps(&mut self, cx: &mut Context<Self>) {
        self.script.steps.clear();
        self.script_revision += 1;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
    }

    pub fn apply_script_json(&mut self, raw: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let parsed: TestScript =
            serde_json::from_str(raw).map_err(|e| format!("Invalid script JSON: {e}"))?;
        if let Some((w, h)) = parsed.viewport {
            self.viewport_w = w;
            self.viewport_h = h;
        }
        self.script = parsed;
        self.script_revision += 1;
        self.last_error = None;
        self.notify_devtools(cx);
        self.notify_chrome(cx);
        Ok(())
    }

}
