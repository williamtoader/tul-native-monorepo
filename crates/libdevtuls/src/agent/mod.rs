mod input;
mod overlay;
mod registry;
mod transport;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::base::Root;
use gpui_kit::{
    point, px, App, Global, InputEvent as _, Keystroke, KeystrokeEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent, Subscription,
};

use crate::locator::evaluate_query;
use crate::protocol::{
    ActionAck, AgentEvent, AgentMode, AgentRequest, AgentResponse, FocusInfoDto, RectDto, RpcError,
    WireMessage, ENV_DEVTOOLS_LISTEN, ENV_STUDIO_ADDR, ENV_STUDIO_SESSION, ENV_STUDIO_VIEWPORT,
};
use crate::script::TestStep;

pub use input::{capture_active_window_png, capture_current_frame_snapshot};
pub use overlay::element_id_to_string;
pub use registry::{
    apply_style_override, invoke_registered_command, list_registered_commands,
    list_registered_states, list_style_overrides, read_registered_state, register_command,
    register_state, set_style_override, style_override_for,
};

use input::{
    capture_window_snapshot, dispatch_click_sequence, dispatch_key_string, dispatch_text_chars,
    handle_resize_async, handle_screenshot_async, render_window_frame, resolve_target,
    resolve_window, snapshot_from_current_frame, to_gpui_button, to_gpui_modifiers,
    window_info_of,
};
use overlay::{apply_highlight_request, ActiveHighlight, StudioOverlayPlugin};
use registry::{list_style_overrides as reg_list_styles, set_style_override as reg_set_style};
use transport::{emit_wire_to, run_devtools_listener, run_tcp_loop, WriterSlot};

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub struct AgentGlobal {
    pub(in crate::agent) mode: AgentMode,
    pub(in crate::agent) highlight: Option<ActiveHighlight>,
    pub(in crate::agent) pick_hover: Option<(u64, RectDto, String)>,
    pub(in crate::agent) paint_flashing: bool,
    pub(in crate::agent) render_count: Arc<AtomicU64>,
    pub(in crate::agent) event_monitor: bool,
    pub(in crate::agent) is_dispatching: bool,
    pub(in crate::agent) viewport_override: Option<(f32, f32)>,
    pub(in crate::agent) active_writer: WriterSlot,
    pub(in crate::agent) started_at: Instant,
    _keystroke_sub: Subscription,
}

impl Global for AgentGlobal {}

struct DispatchGuard<'a>(&'a mut App);

impl<'a> DispatchGuard<'a> {
    fn enter(cx: &'a mut App) -> Self {
        if cx.has_global::<AgentGlobal>() {
            cx.global_mut::<AgentGlobal>().is_dispatching = true;
        }
        Self(cx)
    }
}

impl Drop for DispatchGuard<'_> {
    fn drop(&mut self) {
        if self.0.has_global::<AgentGlobal>() {
            self.0.global_mut::<AgentGlobal>().is_dispatching = false;
        }
    }
}


pub fn attach_if_env(cx: &mut App) -> bool {
    if let (Ok(addr), Ok(token)) = (
        std::env::var(ENV_STUDIO_ADDR),
        std::env::var(ENV_STUDIO_SESSION),
    ) && !addr.trim().is_empty()
        && !token.trim().is_empty()
    {
        attach(addr, token, cx);
        return true;
    }

    if let Ok(raw) = std::env::var(ENV_DEVTOOLS_LISTEN) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && trimmed != "0" && !trimmed.eq_ignore_ascii_case("false") {
            listen_for_devtools(cx);
            return true;
        }
    }

    false
}

fn parse_viewport_env() -> Option<(f32, f32)> {
    let raw = std::env::var(ENV_STUDIO_VIEWPORT).ok()?;
    let (w_str, h_str) = raw.split_once('x').or_else(|| raw.split_once(','))?;
    let w: f32 = w_str.trim().parse().ok()?;
    let h: f32 = h_str.trim().parse().ok()?;
    if w > 0.0 && h > 0.0 {
        Some((w, h))
    } else {
        None
    }
}

fn current_app_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "gpui-app".to_string())
}

fn init_agent_runtime(cx: &mut App) -> (WriterSlot, async_channel::Sender<(u64, AgentRequest)>) {
    let viewport_override = parse_viewport_env();
    let active_writer: WriterSlot = Arc::new(Mutex::new(None));
    let (req_tx, req_rx) = async_channel::unbounded::<(u64, AgentRequest)>();

    let keystroke_sub = cx.observe_keystrokes(|event, _window, cx| {
        handle_recorded_keystroke(event, cx);
    });

    cx.set_global(AgentGlobal {
        mode: AgentMode::Idle,
        highlight: None,
        pick_hover: None,
        paint_flashing: false,
        render_count: Arc::new(AtomicU64::new(0)),
        event_monitor: false,
        is_dispatching: false,
        viewport_override,
        active_writer: Arc::clone(&active_writer),
        started_at: Instant::now(),
        _keystroke_sub: keystroke_sub,
    });

    Root::register_plugin::<StudioOverlayPlugin>(cx, StudioOverlayPlugin::new);

    let writer_for_task = Arc::clone(&active_writer);
    cx.spawn(async move |cx| {
        while let Ok((id, req)) = req_rx.recv().await {
            if matches!(req, AgentRequest::Shutdown) {
                emit_wire_to(
                    &writer_for_task,
                    WireMessage::Response {
                        id,
                        result: Ok(AgentResponse::Ok),
                    },
                );
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                cx.update(|cx| cx.quit());
                break;
            }

            if let AgentRequest::ResizeWindow {
                window_index,
                width,
                height,
            } = req
            {
                let res = handle_resize_async(window_index, width, height, cx).await;
                emit_wire_to(&writer_for_task, WireMessage::Response { id, result: res });
                continue;
            }

            if let AgentRequest::Screenshot { window_index } = req {
                let res = handle_screenshot_async(window_index, cx).await;
                emit_wire_to(&writer_for_task, WireMessage::Response { id, result: res });
                continue;
            }

            let res = cx.update(|cx| handle_request(req, cx));
            emit_wire_to(&writer_for_task, WireMessage::Response { id, result: res });
        }
    })
    .detach();

    (active_writer, req_tx)
}

pub fn attach(addr: String, session_token: String, cx: &mut App) {
    if cx.has_global::<AgentGlobal>() {
        return;
    }

    let (active_writer, req_tx) = init_agent_runtime(cx);
    let app_name = current_app_name();

    std::thread::Builder::new()
        .name("tul-studio-agent-tcp".to_string())
        .spawn(move || run_tcp_loop(addr, session_token, app_name, active_writer, req_tx))
        .ok();
}

/// Starts a loopback DevTools listener (`TUL_DEVTOOLS=1`) so `tul-ctl` / `tul-studio` can attach on demand.
pub fn listen_for_devtools(cx: &mut App) {
    if cx.has_global::<AgentGlobal>() {
        return;
    }

    let (active_writer, req_tx) = init_agent_runtime(cx);
    let app_name = current_app_name();

    std::thread::Builder::new()
        .name("tul-studio-devtools-listener".to_string())
        .spawn(move || run_devtools_listener(app_name, active_writer, req_tx))
        .ok();
}


fn format_recorded_key(keystroke: &Keystroke) -> String {
    let mut parts = Vec::new();
    if keystroke.modifiers.control {
        parts.push("ctrl");
    }
    if keystroke.modifiers.alt {
        parts.push("alt");
    }
    if keystroke.modifiers.shift {
        parts.push("shift");
    }
    if keystroke.modifiers.platform {
        parts.push("cmd");
    }
    parts.push(keystroke.key.as_str());
    parts.join("-")
}

fn handle_recorded_keystroke(event: &KeystrokeEvent, cx: &mut App) {
    let Some(g) = cx.try_global::<AgentGlobal>() else {
        return;
    };
    let active_writer = Arc::clone(&g.active_writer);
    let key_str = format_recorded_key(&event.keystroke);
    if g.event_monitor {
        emit_wire_to(
            &active_writer,
            WireMessage::Event {
                event: AgentEvent::ObservedEvent {
                    kind: "keystroke".to_string(),
                    detail: key_str.clone(),
                    timestamp_ms: now_epoch_ms(),
                },
            },
        );
    }
    if g.mode != AgentMode::Record || g.is_dispatching {
        return;
    }
    let ks = &event.keystroke;
    let has_shortcut_mod = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
    let step = if !has_shortcut_mod
        && !matches!(
            ks.key.as_str(),
            "enter" | "tab" | "backspace" | "escape" | "delete" | "left" | "right" | "up" | "down"
        )
        && let Some(ch) = &ks.key_char
        && !ch.is_empty()
        && !ch.chars().all(|c| c.is_control())
    {
        TestStep::TypeText {
            locator: None,
            text: ch.clone(),
        }
    } else {
        TestStep::Press { key: key_str }
    };
    emit_wire_to(
        &active_writer,
        WireMessage::Event {
            event: AgentEvent::RecordedStep { step },
        },
    );
}


fn handle_request(req: AgentRequest, cx: &mut App) -> Result<AgentResponse, RpcError> {
    match req {
        AgentRequest::Ping => {
            let uptime_ms = cx
                .try_global::<AgentGlobal>()
                .map_or(0, |g| g.started_at.elapsed().as_millis() as u64);
            Ok(AgentResponse::Pong { uptime_ms })
        }
        AgentRequest::ListWindows => {
            let active_id = cx.active_window().map(|w| w.window_id());
            let handles = cx.windows();
            let mut out = Vec::with_capacity(handles.len());
            for (idx, handle) in handles.into_iter().enumerate() {
                let is_active = active_id == Some(handle.window_id());
                if let Ok(info) = handle.update(cx, |_, window, _| {
                    window_info_of(window, idx, is_active)
                }) {
                    out.push(info);
                }
            }
            Ok(AgentResponse::Windows(out))
        }
        AgentRequest::Snapshot { window_index } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            Ok(AgentResponse::Snapshot(snap))
        }
        AgentRequest::Query {
            window_index,
            query,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let matches = evaluate_query(&snap, &query);
            Ok(AgentResponse::Matches(matches))
        }
        AgentRequest::Click {
            window_index,
            query,
            point: explicit_pt,
            button,
            click_count,
            modifiers,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let (target, (x, y)) = resolve_target(&snap, query.as_ref(), explicit_pt)?;
            if target.as_ref().is_some_and(|el| el.disabled == Some(true)) {
                return Err(RpcError::new(
                    "disabled",
                    format!(
                        "Target element {:?} is disabled",
                        target.as_ref().map(|e| &e.id)
                    ),
                ));
            }
            let _guard = DispatchGuard::enter(cx);
            let gpui_btn = to_gpui_button(button);
            let gpui_mods = to_gpui_modifiers(modifiers);
            handle
                .update(_guard.0, |_, window, cx| {
                    dispatch_click_sequence(window, x, y, gpui_btn, click_count, gpui_mods, cx);
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::Action(ActionAck {
                target,
                point: (x, y),
            }))
        }
        AgentRequest::Hover {
            window_index,
            query,
            point: explicit_pt,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let (target, (x, y)) = resolve_target(&snap, query.as_ref(), explicit_pt)?;
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    let mods = window.modifiers();
                    window.dispatch_event(
                        MouseMoveEvent {
                            position: point(px(x), px(y)),
                            pressed_button: None,
                            modifiers: mods,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    window.refresh();
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::Action(ActionAck {
                target,
                point: (x, y),
            }))
        }
        AgentRequest::Scroll {
            window_index,
            query,
            point: explicit_pt,
            delta_x,
            delta_y,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let (target, (x, y)) = resolve_target(&snap, query.as_ref(), explicit_pt)?;
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    let pos = point(px(x), px(y));
                    let mods = window.modifiers();
                    window.dispatch_event(
                        MouseMoveEvent {
                            position: pos,
                            pressed_button: None,
                            modifiers: mods,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    window.dispatch_event(
                        ScrollEvent {
                            position: pos,
                            delta: ScrollDelta::Pixels(point(px(delta_x), px(delta_y))),
                            modifiers: mods,
                            ..Default::default()
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    window.refresh();
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::Action(ActionAck {
                target,
                point: (x, y),
            }))
        }
        AgentRequest::Drag {
            window_index,
            from_query,
            from_point,
            to_query,
            to_point,
            steps,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let (_, (fx, fy)) = resolve_target(&snap, from_query.as_ref(), from_point)?;
            let (to_el, (tx, ty)) = resolve_target(&snap, to_query.as_ref(), to_point)?;
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    let mods = window.modifiers();
                    let from_pt = point(px(fx), px(fy));
                    let to_pt = point(px(tx), px(ty));
                    window.dispatch_event(
                        MouseMoveEvent {
                            position: from_pt,
                            pressed_button: None,
                            modifiers: mods,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    window.dispatch_event(
                        MouseDownEvent {
                            button: MouseButton::Left,
                            position: from_pt,
                            modifiers: mods,
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    let total_steps = steps.max(1);
                    for step in 1..=total_steps {
                        let frac = step as f32 / (total_steps as f32);
                        let p = point(
                            from_pt.x + (to_pt.x - from_pt.x) * frac,
                            from_pt.y + (to_pt.y - from_pt.y) * frac,
                        );
                        window.dispatch_event(
                            MouseMoveEvent {
                                position: p,
                                pressed_button: Some(MouseButton::Left),
                                modifiers: mods,
                            }
                            .to_platform_input(),
                            cx,
                        );
                        render_window_frame(window, cx);
                    }
                    window.dispatch_event(
                        MouseUpEvent {
                            button: MouseButton::Left,
                            position: to_pt,
                            modifiers: mods,
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    render_window_frame(window, cx);
                    window.refresh();
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::Action(ActionAck {
                target: to_el,
                point: (tx, ty),
            }))
        }
        AgentRequest::Fill {
            window_index,
            query,
            value,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
            let (target, (x, y)) = resolve_target(&snap, Some(&query), None)?;
            if target.as_ref().is_some_and(|el| el.disabled == Some(true)) {
                return Err(RpcError::new(
                    "disabled",
                    format!(
                        "Input element {:?} is disabled",
                        target.as_ref().map(|e| &e.id)
                    ),
                ));
            }
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    dispatch_click_sequence(
                        window,
                        x,
                        y,
                        MouseButton::Left,
                        1,
                        Modifiers::default(),
                        cx,
                    );
                    dispatch_key_string(window, "secondary-a", cx)?;
                    dispatch_key_string(window, "backspace", cx)?;
                    dispatch_text_chars(window, &value, cx);
                    window.refresh();
                    Ok::<_, RpcError>(())
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))??;
            Ok(AgentResponse::Action(ActionAck {
                target,
                point: (x, y),
            }))
        }
        AgentRequest::TypeText {
            window_index,
            query,
            text,
        } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let (target, pt) = if let Some(ref q) = query {
                let snap = capture_window_snapshot(handle, idx, is_active, cx)?;
                resolve_target(&snap, Some(q), None)?
            } else {
                (None, (0.0, 0.0))
            };
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    if query.is_some() {
                        dispatch_click_sequence(
                            window,
                            pt.0,
                            pt.1,
                            MouseButton::Left,
                            1,
                            Modifiers::default(),
                            cx,
                        );
                    }
                    dispatch_text_chars(window, &text, cx);
                    window.refresh();
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::Action(ActionAck { target, point: pt }))
        }
        AgentRequest::Press { window_index, key } => {
            let (_idx, handle, _) = resolve_window(window_index, cx)?;
            let _guard = DispatchGuard::enter(cx);
            handle
                .update(_guard.0, |_, window, cx| {
                    dispatch_key_string(window, &key, cx)?;
                    window.refresh();
                    Ok::<_, RpcError>(())
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))??;
            Ok(AgentResponse::Action(ActionAck {
                target: None,
                point: (0.0, 0.0),
            }))
        }
        AgentRequest::ResizeWindow { .. } => unreachable!("handled asynchronously"),
        AgentRequest::Screenshot { .. } => unreachable!("handled asynchronously"),
        AgentRequest::Highlight {
            window_index,
            bounds,
            label,
            duration_ms,
        } => {
            apply_highlight_request(window_index, bounds, None, label, duration_ms, cx);
            Ok(AgentResponse::Ok)
        }
        AgentRequest::HighlightBoxModel {
            window_index,
            bounds,
            parent_bounds,
            label,
            duration_ms,
        } => {
            apply_highlight_request(
                window_index,
                Some(bounds),
                parent_bounds,
                label,
                duration_ms,
                cx,
            );
            Ok(AgentResponse::Ok)
        }
        AgentRequest::SetPaintFlashing { enabled } => {
            if cx.has_global::<AgentGlobal>() {
                let g = cx.global_mut::<AgentGlobal>();
                g.paint_flashing = enabled;
                if !enabled {
                    g.render_count.store(0, Ordering::Relaxed);
                }
            }
            cx.refresh_windows();
            Ok(AgentResponse::Ok)
        }
        AgentRequest::SetEventMonitor { enabled } => {
            if cx.has_global::<AgentGlobal>() {
                cx.global_mut::<AgentGlobal>().event_monitor = enabled;
            }
            cx.refresh_windows();
            Ok(AgentResponse::Ok)
        }
        AgentRequest::GetFocusInfo { window_index } => {
            let (idx, handle, is_active) = resolve_window(window_index, cx)?;
            let info = handle
                .update(cx, |_, window, cx| {
                    render_window_frame(window, cx);
                    let snap = snapshot_from_current_frame(window, idx, is_active);
                    let focused_element = snap.elements.into_iter().find(|e| e.focused == Some(true));
                    let context_stack = window
                        .context_stack()
                        .into_iter()
                        .map(|c| format!("{c:?}"))
                        .collect();
                    let mut available_actions = Vec::new();
                    for action in window.available_actions(cx) {
                        let name = action.name().to_string();
                        if !available_actions.contains(&name) {
                            available_actions.push(name);
                        }
                    }
                    FocusInfoDto {
                        window_index: idx,
                        focused_element,
                        context_stack,
                        available_actions,
                    }
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))?;
            Ok(AgentResponse::FocusInfo(info))
        }
        AgentRequest::ListStates => Ok(AgentResponse::StateList(list_registered_states())),
        AgentRequest::GetState { name } => {
            let val = read_registered_state(&name, cx)?;
            Ok(AgentResponse::StateValue(val))
        }
        AgentRequest::ListCommands => Ok(AgentResponse::CommandList(list_registered_commands())),
        AgentRequest::InvokeCommand { name, args } => {
            let val = invoke_registered_command(&name, args, cx)?;
            cx.refresh_windows();
            Ok(AgentResponse::CommandResult(val))
        }
        AgentRequest::SetStyleOverride { id, style } => {
            reg_set_style(id, style);
            cx.refresh_windows();
            Ok(AgentResponse::Ok)
        }
        AgentRequest::ListStyleOverrides => {
            Ok(AgentResponse::StyleOverrides(reg_list_styles()))
        }
        AgentRequest::SetMode { mode } => {
            if cx.has_global::<AgentGlobal>() {
                let g = cx.global_mut::<AgentGlobal>();
                g.mode = mode;
                if mode != AgentMode::PickLocator {
                    g.pick_hover = None;
                }
            }
            cx.refresh_windows();
            Ok(AgentResponse::Ok)
        }
        AgentRequest::Shutdown => unreachable!("handled prior to synchronous dispatch"),
    }
}
