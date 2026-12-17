use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Context;

use crate::locator::{suggest_for_element, LocatorQuery};
use crate::protocol::{ElementInfo, RectDto};
use crate::repl::{complete_static_candidates, JsReplSession};
use crate::runner::{LogEntry, LogSource};

use super::{capture_frame, PreviewOverlay, StudioState};

impl StudioState {
    pub fn find_parent_bounds(&self, el: &ElementInfo) -> Option<RectDto> {
        if el.path.len() <= 1 {
            return None;
        }
        let parent_path = &el.path[..el.path.len() - 1];
        self.snapshot.as_ref().and_then(|snap| {
            snap.elements
                .iter()
                .find(|cand| cand.path.as_slice() == parent_path)
                .map(|cand| cand.bounds)
        })
    }

    pub(super) fn record_selection(&mut self, el: ElementInfo, suggested: LocatorQuery, cx: &mut Context<Self>) {
        self.selected_element = Some(el.clone());
        self.selected_locator = Some(suggested);
        self.selected_history.retain(|prev| prev.path != el.path);
        self.selected_history.insert(0, el);
        self.selected_history.truncate(5);

        if let Some(repl) = self.repl.clone() {
            let hist = self.selected_history.clone();
            cx.spawn(async move |_weak, cx| {
                cx.background_executor()
                    .spawn(async move {
                        let _ = repl.set_selection(hist);
                    })
                    .await;
            })
            .detach();
        }
    }

    pub fn select_and_highlight_element(&mut self, el: ElementInfo, cx: &mut Context<Self>) {
        let suggested = self
            .snapshot
            .as_ref()
            .map(|snap| suggest_for_element(&el, snap))
            .unwrap_or_else(|| LocatorQuery::by_path(el.path.clone()));
        let bounds = el.bounds;
        let parent_bounds = self.find_parent_bounds(&el);
        let label = format!("#{} ({:.0}×{:.0})", el.id, bounds.width, bounds.height);
        self.selected_preview_overlay = Some(PreviewOverlay {
            bounds,
            parent_bounds,
            label: Some(label),
        });
        self.record_selection(el, suggested, cx);
        self.notify_devtools(cx);

        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    session.page_at(win_idx).highlight_box_model(
                        bounds,
                        parent_bounds,
                        Some("$0"),
                        1600,
                    )
                })
                .await;
        })
        .detach();
    }

    pub fn highlight_bounds_only(&mut self, bounds: RectDto, label: String, cx: &mut Context<Self>) {
        self.selected_preview_overlay = Some(PreviewOverlay {
            bounds,
            parent_bounds: None,
            label: Some(label.clone()),
        });
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    session.page_at(win_idx).highlight_box_model(
                        bounds,
                        None,
                        Some(&label),
                        1600,
                    )
                })
                .await;
        })
        .detach();
    }

    pub fn hover_highlight_node(
        &mut self,
        key: String,
        bounds: RectDto,
        parent_bounds: Option<RectDto>,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if self.last_inspector_hover_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.last_inspector_hover_key = Some(key);
        self.hovered_preview_overlay = Some(PreviewOverlay {
            bounds,
            parent_bounds,
            label: Some(label.clone()),
        });
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    session.page_at(win_idx).highlight_box_model(
                        bounds,
                        parent_bounds,
                        Some(&label),
                        10_000,
                    )
                })
                .await;
        })
        .detach();
    }

    pub fn clear_hover_highlight_if(&mut self, key: Option<&str>, cx: &mut Context<Self>) {
        if let Some(k) = key
            && self.last_inspector_hover_key.as_deref() != Some(k)
        {
            return;
        }
        if self.last_inspector_hover_key.take().is_none() {
            return;
        }
        self.hovered_preview_overlay = None;
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { session.page_at(win_idx).highlight(None, None, 0) })
                .await;
        })
        .detach();
    }

    pub fn toggle_paint_flashing(&mut self, cx: &mut Context<Self>) {
        let next = !self.paint_flashing;
        self.paint_flashing = next;
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { session.page_at(win_idx).set_paint_flashing(next) })
                .await;
        })
        .detach();
    }

    pub fn toggle_event_monitor(&mut self, cx: &mut Context<Self>) {
        let next = !self.event_monitor;
        self.event_monitor = next;
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |_weak, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { session.page_at(win_idx).set_event_monitor(next) })
                .await;
        })
        .detach();
    }

    pub fn refresh_focus_and_states(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        let selected_state = self.selected_state_name.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let page = session.page_at(win_idx);
                    let focus = page.focus_info().ok();
                    let states = page.list_states().unwrap_or_default();
                    let target_state = selected_state.filter(|n| states.contains(n)).or_else(|| states.first().cloned());
                    let state_json = target_state.as_ref().and_then(|name| {
                        page.get_state(name)
                            .ok()
                            .and_then(|v| serde_json::to_string_pretty(&v).ok())
                    });
                    (focus, states, target_state, state_json)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.focus_info = res.0;
                this.registered_states = res.1;
                this.selected_state_name = res.2;
                this.selected_state_json = res.3;
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub fn select_state_name(&mut self, name: String, cx: &mut Context<Self>) {
        self.selected_state_name = Some(name.clone());
        self.notify_devtools(cx);
        let Some(session) = self.session.clone() else {
            return;
        };
        let win_idx = self.active_window_index;
        cx.spawn(async move |weak, cx| {
            let json = cx
                .background_executor()
                .spawn(async move {
                    session
                        .page_at(win_idx)
                        .get_state(&name)
                        .ok()
                        .and_then(|v| serde_json::to_string_pretty(&v).ok())
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.selected_state_json = json;
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub fn forward_preview_click(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() || self.is_busy {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |weak, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    session.page_at(win_idx).click_point(x, y)?;
                    capture_frame(&session, win_idx, true)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Ok(frame) = outcome {
                    this.apply_captured_frame(frame, cx);
                }
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub fn repl_complete(&self, prefix: &str) -> Vec<String> {
        let ids: Vec<String> = self
            .snapshot
            .as_ref()
            .map(|snap| {
                let mut uniq = Vec::new();
                for el in &snap.elements {
                    if el.visible && !el.id.is_empty() && !uniq.contains(&el.id) {
                        uniq.push(el.id.clone());
                    }
                }
                uniq
            })
            .unwrap_or_default();
        if let Some(ref repl) = self.repl
            && let Ok(cands) = repl.complete(prefix)
            && !cands.is_empty()
        {
            return cands;
        }
        complete_static_candidates(prefix, &ids)
    }


    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        if let Some(ref s) = self.session {
            s.clear_logs();
        }
        self.logs.clear();
        self.last_polled_log_count = 0;
        self.last_polled_log_tail_ms = None;
        self.notify_devtools(cx);
    }

    pub fn reset_repl(&mut self, cx: &mut Context<Self>) {
        if let Some(ref repl) = self.repl
            && let Err(err) = repl.reset()
        {
            self.push_studio_console_line(format!("✗ REPL reset failed: {err}"));
        } else {
            self.push_studio_console_line("REPL context reset.".to_string());
        }
        self.notify_devtools(cx);
    }

    pub fn eval_repl(&mut self, raw_code: String, cx: &mut Context<Self>) {
        let code = raw_code.trim().to_string();
        if code.is_empty() || self.repl_busy {
            return;
        }
        self.repl_history.push(&code);
        self.push_studio_console_line(format!("> {code}"));

        let Some(session) = self.session.clone() else {
            self.push_studio_console_line(
                "✗ No connected sandbox. Launch a target app first to evaluate DevTools JS."
                    .to_string(),
            );
            self.notify_devtools(cx);
            return;
        };

        let existing_repl = self.repl.clone();
        let hist_seed = if existing_repl.is_none() {
            Some(self.selected_history.clone())
        } else {
            None
        };
        self.repl_busy = true;
        self.notify_devtools(cx);

        cx.spawn(async move |weak, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let repl = match existing_repl {
                        Some(r) => r,
                        None => {
                            let created = Arc::new(JsReplSession::new(session.clone())?);
                            if let Some(hist) = hist_seed
                                && !hist.is_empty()
                            {
                                let _ = created.set_selection(hist);
                            }
                            created
                        }
                    };
                    let res = repl.eval(&code, Duration::from_secs(15));
                    Ok::<_, String>((repl, session, res))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                this.repl_busy = false;
                match outcome {
                    Ok((repl, session, res)) => {
                        this.repl = Some(repl);
                        if res.ok {
                            for line in res.formatted.lines() {
                                session.push_studio_log(format!("← {line}"));
                            }
                        } else if let Some(err) = res.error {
                            for line in err.lines() {
                                session.push_studio_log(format!("✗ {line}"));
                            }
                        }
                        this.logs = session.logs();
                        this.last_polled_log_count = this.logs.len();
                        this.last_polled_log_tail_ms = this.logs.last().map(|e| e.timestamp_ms);
                    }
                    Err(err) => {
                        this.push_studio_console_line(format!("✗ {err}"));
                    }
                }
                this.notify_devtools(cx);
            });
        })
        .detach();
    }

    pub(super) fn push_studio_console_line(&mut self, text: String) {
        if let Some(ref session) = self.session {
            session.push_studio_log(text);
            self.logs = session.logs();
            self.last_polled_log_count = self.logs.len();
            self.last_polled_log_tail_ms = self.logs.last().map(|e| e.timestamp_ms);
        } else {
            self.logs.push(LogEntry {
                source: LogSource::Studio,
                text,
                timestamp_ms: 0,
            });
        }
    }

}
