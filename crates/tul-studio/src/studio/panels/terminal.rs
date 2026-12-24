use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

gpui_kit::actions!(tul_terminal, [TerminalTab, TerminalBacktab]);

pub fn register_terminal_keybindings(cx: &mut gpui_kit::App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new("tab", TerminalTab, Some("TerminalPanel")),
        gpui_kit::KeyBinding::new("shift-tab", TerminalBacktab, Some("TerminalPanel")),
    ]);
}

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    canvas, div, px, rgb, Bounds, ClipboardItem, Context, Entity, FocusHandle, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point,
    Render, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::{ComponentContext, Theme as TulTheme};
use tul_ui::{badge_pill, empty_state, h_divider, panel_toolbar, section, GAP_S, PAD};

use crate::studio::run_configs::RunConfigKind;
use crate::studio::settings::StudioSettings;
use crate::studio::state::StudioState;
use crate::studio::terminal::{
    encode_alt_scroll_event, encode_mouse_event, TermColor, TerminalManager,
};

fn is_pua_glyph(ch: char) -> bool {
    ('\u{E000}'..='\u{F8FF}').contains(&ch)
}

#[allow(clippy::too_many_arguments)]
fn append_cell_segments(
    mut row: gpui_kit::Div,
    text: &str,
    fg: Hsla,
    bg: Option<Hsla>,
    bold: bool,
    font_shared: &SharedString,
    term_font_size: f32,
    line_h: gpui_kit::Pixels,
    cell_w_px: f32,
) -> gpui_kit::Div {
    let mut run = String::new();
    let flush_run = |row: &mut gpui_kit::Div, buf: &mut String| {
        if buf.is_empty() {
            return;
        }
        let count = buf.chars().count();
        let owned = std::mem::take(buf);
        let mut seg = div()
            .flex_none()
            .w(px(count as f32 * cell_w_px))
            .font_family(font_shared.clone())
            .text_size(px(term_font_size))
            .line_height(line_h)
            .whitespace_nowrap()
            .text_color(fg)
            .child(owned);
        if let Some(bg_c) = bg {
            seg = seg.bg(bg_c);
        }
        if bold {
            seg = seg.font_weight(FontWeight::BOLD);
        }
        let prev = std::mem::replace(row, div());
        *row = prev.child(seg);
    };

    for raw_ch in text.chars() {
        let ch = if raw_ch == '\u{00A0}' { ' ' } else { raw_ch };
        if is_pua_glyph(ch) {
            flush_run(&mut row, &mut run);
            let mut seg = div()
                .flex_none()
                .w(px(cell_w_px))
                .h(line_h)
                .flex()
                .items_center()
                .font_family(font_shared.clone())
                .text_size(px(term_font_size))
                .line_height(line_h)
                .text_color(fg)
                .child(ch.to_string());
            seg = if matches!(ch, '\u{E0B2}' | '\u{E0B3}' | '\u{E0B6}') {
                seg.justify_end()
            } else {
                seg.justify_start()
            };
            if let Some(bg_c) = bg {
                seg = seg.bg(bg_c);
            }
            if bold {
                seg = seg.font_weight(FontWeight::BOLD);
            }
            row = row.child(seg);
        } else {
            run.push(ch);
        }
    }
    flush_run(&mut row, &mut run);
    row
}

fn ansi_color(color: TermColor, default_color: Hsla) -> Hsla {
    match color {
        TermColor::Default => default_color,
        TermColor::Ansi(code) => match code {
            0 => rgb(0x0f172a).into(),
            1 => rgb(0xdc2626).into(),
            2 => rgb(0x16a34a).into(),
            3 => rgb(0xca8a04).into(),
            4 => rgb(0x1e40af).into(),
            5 => rgb(0x9333ea).into(),
            6 => rgb(0x0891b2).into(),
            7 => rgb(0xe2e8f0).into(),
            8 => rgb(0x64748b).into(),
            9 => rgb(0xf87171).into(),
            10 => rgb(0x4ade80).into(),
            11 => rgb(0xfde047).into(),
            12 => rgb(0x60a5fa).into(),
            13 => rgb(0xc084fc).into(),
            14 => rgb(0x22d3ee).into(),
            15 => rgb(0xffffff).into(),
            16..=231 => {
                const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
                let idx = (code - 16) as usize;
                let r = CUBE[idx / 36];
                let g = CUBE[(idx / 6) % 6];
                let b = CUBE[idx % 6];
                rgb(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)).into()
            }
            232..=255 => {
                let v = 8 + (code - 232) as u32 * 10;
                rgb((v << 16) | (v << 8) | v).into()
            }
        },
        TermColor::Rgb(r, g, b) => {
            let hex = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            rgb(hex).into()
        }
    }
}

fn keystroke_to_pty_bytes(ev: &KeyDownEvent, app_cursor_keys: bool) -> Option<Vec<u8>> {
    let mods = &ev.keystroke.modifiers;
    let key = ev.keystroke.key.as_str();

    if mods.control && !mods.platform && !mods.alt {
        let lower = key.to_ascii_lowercase();
        if lower.len() == 1 {
            let ch = lower.as_bytes()[0];
            if ch.is_ascii_lowercase() {
                return Some(vec![ch - b'a' + 1]);
            }
        }
    }

    if mods.platform || mods.control {
        return None;
    }

    match key {
        "enter" => return Some(vec![b'\r']),
        "backspace" => return Some(vec![0x7f]),
        "tab" => {
            return Some(if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                vec![b'\t']
            });
        }
        "escape" => return Some(vec![0x1b]),
        "space" => return Some(vec![b' ']),
        "up" => {
            return Some(if app_cursor_keys { b"\x1bOA" } else { b"\x1b[A" }.to_vec());
        }
        "down" => {
            return Some(if app_cursor_keys { b"\x1bOB" } else { b"\x1b[B" }.to_vec());
        }
        "right" => {
            return Some(if app_cursor_keys { b"\x1bOC" } else { b"\x1b[C" }.to_vec());
        }
        "left" => {
            return Some(if app_cursor_keys { b"\x1bOD" } else { b"\x1b[D" }.to_vec());
        }
        "home" => return Some(b"\x1b[H".to_vec()),
        "end" => return Some(b"\x1b[F".to_vec()),
        "delete" => return Some(b"\x1b[3~".to_vec()),
        "pageup" => return Some(b"\x1b[5~".to_vec()),
        "pagedown" => return Some(b"\x1b[6~".to_vec()),
        "f1" => return Some(b"\x1bOP".to_vec()),
        "f2" => return Some(b"\x1bOQ".to_vec()),
        "f3" => return Some(b"\x1bOR".to_vec()),
        "f4" => return Some(b"\x1bOS".to_vec()),
        "f5" => return Some(b"\x1b[15~".to_vec()),
        "f6" => return Some(b"\x1b[17~".to_vec()),
        "f7" => return Some(b"\x1b[18~".to_vec()),
        "f8" => return Some(b"\x1b[19~".to_vec()),
        "f9" => return Some(b"\x1b[20~".to_vec()),
        "f10" => return Some(b"\x1b[21~".to_vec()),
        _ => {}
    }

    if let Some(ref kc) = ev.keystroke.key_char
        && !kc.is_empty()
    {
        return Some(kc.as_bytes().to_vec());
    }
    if key.chars().count() == 1 {
        return Some(key.as_bytes().to_vec());
    }
    None
}

pub struct TerminalPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    terminal_manager: Arc<Mutex<TerminalManager>>,
    session_id: Option<String>,
    focus_handle: FocusHandle,
    installed_fonts: Vec<String>,
    viewport_bounds: Rc<Cell<Bounds<Pixels>>>,
    last_grid_size: Rc<Cell<(u16, u16)>>,
    scroll_accum_y: Rc<Cell<f32>>,
    show_configs: bool,
    last_error: Option<String>,
    scroll_handle: ScrollHandle,
    selection_anchor: Option<(usize, usize)>,
    selection_end: Option<(usize, usize)>,
    is_selecting: bool,
    last_lines: Vec<String>,
}

fn normalize_selection(
    anchor: Option<(usize, usize)>,
    end: Option<(usize, usize)>,
) -> Option<((usize, usize), (usize, usize))> {
    let (a, b) = (anchor?, end?);
    if a == b {
        None
    } else if a <= b {
        Some((a, b))
    } else {
        Some((b, a))
    }
}

fn row_selection_range(
    row: usize,
    line_len: usize,
    sel: Option<((usize, usize), (usize, usize))>,
) -> Option<(usize, usize)> {
    let ((sr, sc), (er, ec)) = sel?;
    if row < sr || row > er {
        return None;
    }
    let start = if row == sr { sc.min(line_len) } else { 0 };
    let end = if row == er {
        ec.min(line_len)
    } else {
        line_len
    };
    if start < end {
        Some((start, end))
    } else {
        None
    }
}

fn extract_selected_text(
    lines: &[String],
    anchor: Option<(usize, usize)>,
    end: Option<(usize, usize)>,
) -> Option<String> {
    let ((sr, sc), (er, ec)) = normalize_selection(anchor, end)?;
    if lines.is_empty() || sr >= lines.len() {
        return None;
    }
    let er = er.min(lines.len() - 1);
    let mut out = Vec::new();
    for (r, line) in lines.iter().enumerate().take(er + 1).skip(sr) {
        let chars: Vec<char> = line.chars().collect();
        let start = if r == sr { sc.min(chars.len()) } else { 0 };
        let end_col = if r == er {
            ec.min(chars.len())
        } else {
            chars.len()
        };
        let slice: String = if start < end_col {
            chars[start..end_col].iter().collect()
        } else {
            String::new()
        };
        out.push(slice.trim_end_matches(' ').to_string());
    }
    let joined = out.join("\n");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn word_bounds_at(line: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let idx = col.min(chars.len() - 1);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.' || c == '/';
    if !is_word(chars[idx]) {
        return (idx, idx + 1);
    }
    let mut start = idx;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    (start, end)
}

impl Drop for TerminalPanel {
    fn drop(&mut self) {
        if let Some(ref sid) = self.session_id
            && let Ok(mut guard) = self.terminal_manager.lock()
        {
            guard.close_session(sid);
        }
    }
}

impl TerminalPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let chrome_domain = studio.read(cx).chrome_domain.clone();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();

        let (terminal_manager, project_root) = {
            let s = studio.read(cx);
            (s.terminal_manager.clone(), s.project_root.clone())
        };
        let initial_sid = ctx
            .initial_state
            .get("session_id")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        let mut last_error = None;
        let session_id = if let Some(sid) = initial_sid {
            Some(sid)
        } else {
            match terminal_manager.lock() {
                Ok(mut guard) => match guard.new_shell(project_root) {
                    Ok(id) => {
                        let title = guard
                            .session_by_id(&id)
                            .map(|s| s.title.clone())
                            .unwrap_or_else(|| id.clone());
                        let ctx_title = ctx.clone();
                        cx.defer(move |cx| ctx_title.set_title(title, cx));
                        Some(id)
                    }
                    Err(e) => {
                        last_error = Some(e);
                        None
                    }
                },
                Err(_) => {
                    last_error = Some("Terminal lock poisoned".to_string());
                    None
                }
            }
        };

        let wake_rx = session_id.as_deref().and_then(|sid| {
            terminal_manager
                .lock()
                .ok()
                .and_then(|guard| guard.wake_receiver_for(sid))
        });
        cx.spawn(async move |weak, cx| {
            if let Some(rx) = wake_rx {
                // Event-driven PTY wakeup: render immediately on first byte, then coalesce bursts at ~120fps.
                while rx.recv().await.is_ok() {
                    let res = weak.update(cx, |this, cx| {
                        let dirty = this
                            .terminal_manager
                            .lock()
                            .map(|mut guard| guard.poll_dirty())
                            .unwrap_or(false);
                        if dirty {
                            cx.notify();
                        }
                    });
                    if res.is_err() {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(8))
                        .await;
                    while rx.try_recv().is_ok() {}
                }
            } else {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    let res = weak.update(cx, |this, cx| {
                        let dirty = this
                            .terminal_manager
                            .lock()
                            .map(|mut guard| guard.poll_dirty())
                            .unwrap_or(false);
                        if dirty {
                            cx.notify();
                        }
                    });
                    if res.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            terminal_manager,
            session_id,
            focus_handle: cx.focus_handle(),
            installed_fonts: tul_gpui::cached_installed_fonts(cx).to_vec(),
            viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            last_grid_size: Rc::new(Cell::new((120, 24))),
            scroll_accum_y: Rc::new(Cell::new(0.0)),
            show_configs: false,
            last_error,
            scroll_handle: ScrollHandle::new(),
            selection_anchor: None,
            selection_end: None,
            is_selecting: false,
            last_lines: Vec::new(),
        }
    }

    fn write_to_active(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let res = self
            .terminal_manager
            .lock()
            .map_err(|_| "Terminal lock poisoned".to_string())
            .and_then(|guard| {
                let session = self
                    .session_id
                    .as_deref()
                    .and_then(|sid| guard.session_by_id(sid))
                    .ok_or_else(|| "No active terminal session".to_string())?;
                session.write_bytes(bytes)
            });
        self.last_error = res.err();
        cx.notify();
    }

    fn send_ctrl_c(&mut self, cx: &mut Context<Self>) {
        if let Ok(guard) = self.terminal_manager.lock()
            && let Some(sid) = self.session_id.as_deref()
            && let Some(s) = guard.session_by_id(sid)
        {
            self.last_error = s.send_ctrl_c().err();
        }
        cx.notify();
    }

    fn clear_active(&mut self, cx: &mut Context<Self>) {
        if let Ok(guard) = self.terminal_manager.lock()
            && let Some(sid) = self.session_id.as_deref()
            && let Some(s) = guard.session_by_id(sid)
        {
            s.clear();
        }
        cx.notify();
    }

    fn open_terminal_context_menu(
        &mut self,
        pos: Point<Pixels>,
        has_session: bool,
        cx: &mut Context<Self>,
    ) {
        use tul_ui::ContextMenuItem;
        let sel_text = extract_selected_text(&self.last_lines, self.selection_anchor, self.selection_end);
        let all_text = self.last_lines.join("\n");
        let panel_entity = cx.entity().clone();
        let st = self.studio.clone();
        let comp_id = self.ctx.component_id.clone();

        let mut items = Vec::new();
        {
            let has_sel = sel_text.is_some();
            items.push(
                ContextMenuItem::action("term-copy", "Copy Selection", move |_, cx| {
                    if let Some(ref txt) = sel_text {
                        cx.write_to_clipboard(ClipboardItem::new_string(txt.clone()));
                    }
                })
                .with_icon(IconName::Copy)
                .with_disabled(!has_sel)
                .with_shortcut("⌘C"),
            );
        }
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("term-paste", "Paste", move |_, cx| {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        pe.update(cx, |this, cx| this.write_to_active(text.as_bytes(), cx));
                    }
                })
                .with_disabled(!has_session)
                .with_shortcut("⌘V"),
            );
        }
        items.push(
            ContextMenuItem::action("term-select-all", "Select All", move |_, cx| {
                if !all_text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(all_text.clone()));
                }
            })
            .with_disabled(self.last_lines.is_empty())
            .with_shortcut("⌘A"),
        );
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("term-clear", "Clear Terminal", move |_, cx| {
                    pe.update(cx, |this, cx| this.clear_active(cx));
                })
                .with_disabled(!has_session),
            );
        }
        items.push(ContextMenuItem::Separator);
        {
            let st_new = st.clone();
            items.push(
                ContextMenuItem::action("term-new-tab", "New Shell Tab", move |_, cx| {
                    st_new.update(cx, |s, cx| {
                        let _ = s.spawn_terminal_shell(cx);
                    });
                })
                .with_icon(IconName::Plus),
            );
        }
        {
            let pe = panel_entity;
            items.push(
                ContextMenuItem::action("term-ctrl-c", "Send Ctrl+C", move |_, cx| {
                    pe.update(cx, |this, cx| this.send_ctrl_c(cx));
                })
                .with_disabled(!has_session)
                .with_shortcut("^C"),
            );
        }
        {
            let st_close = st.clone();
            items.push(
                ContextMenuItem::action("term-close-session", "Close Session", move |_, cx| {
                    st_close.update(cx, |s, cx| {
                        if let Some(ws) = s.workspace_entity() {
                            ws.update(cx, |w, cx| w.close_component(&comp_id, cx));
                        }
                    });
                })
                .with_danger(true),
            );
        }

        st.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    fn point_to_line_col(
        &self,
        pos: Point<Pixels>,
        pad: f32,
        cell_w: f32,
        line_h: f32,
        total_lines: usize,
    ) -> (usize, usize) {
        let vp = self.viewport_bounds.get();
        let scroll_y = f32::from(self.scroll_handle.offset().y);
        let rel_x = (f32::from(pos.x) - f32::from(vp.origin.x) - pad).max(0.0);
        let rel_y = (f32::from(pos.y) - f32::from(vp.origin.y) - pad - scroll_y).max(0.0);
        let max_row = total_lines.saturating_sub(1);
        let row = ((rel_y / line_h.max(1.0)).floor() as usize).min(max_row);
        let col = (rel_x / cell_w.max(1.0)).round() as usize;
        (row, col)
    }

    fn point_to_cell(
        &self,
        pos: Point<Pixels>,
        pad: f32,
        cell_w: f32,
        line_h: f32,
    ) -> (usize, usize) {
        let vp = self.viewport_bounds.get();
        let rel_x = (f32::from(pos.x) - f32::from(vp.origin.x) - pad).max(0.0);
        let rel_y = (f32::from(pos.y) - f32::from(vp.origin.y) - pad).max(0.0);
        let (cols, rows) = self.last_grid_size.get();
        let col1 = ((rel_x / cell_w.max(1.0)).floor() as usize + 1).clamp(1, cols.max(1) as usize);
        let row1 = ((rel_y / line_h.max(1.0)).floor() as usize + 1).clamp(1, rows.max(1) as usize);
        (col1, row1)
    }

    fn render_configs_overlay(&self, theme: &TulTheme, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let configs = self.studio.read(cx).run_configs.configs.clone();
        let mut cards = Vec::new();
        for cfg in configs {
            let (kind_label, detail) = match &cfg.kind {
                RunConfigKind::Shell { program, args, .. } => {
                    ("Shell", format!("{program} {}", args.join(" ")))
                }
                RunConfigKind::Debug { binary, args, .. } => {
                    ("Debug", format!("{binary} {}", args.join(" ")))
                }
                RunConfigKind::DebugPlugin { plugin_id, mode, .. } => {
                    ("Plugin", format!("{plugin_id} ({mode})"))
                }
                RunConfigKind::Compound { configs, .. } => {
                    ("Compound", format!("Runs: {}", configs.join(" + ")))
                }
            };
            let cfg_id = cfg.id.clone();
            let row = div()
                .w_full()
                .p(px(PAD))
                .rounded(px(6.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(GAP_S))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(GAP_S))
                                .child(badge_pill(kind_label, theme))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(cfg.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(detail),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("run-config-btn-{}", cfg.id)))
                        .xsmall()
                        .primary()
                        .label("Run")
                        .tooltip(format!("Run configuration `{}`", cfg.name))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = cfg_id.clone();
                            let res = this
                                .studio
                                .update(cx, |s, cx| s.run_configuration(&id, cx));
                            match res {
                                Ok(_) => {
                                    this.last_error = None;
                                    this.show_configs = false;
                                }
                                Err(err) => this.last_error = Some(err),
                            }
                            cx.notify();
                        })),
                );
            cards.push(row.into_any_element());
        }

        let mut list_body = div().w_full().flex().flex_col().gap(px(GAP_S));
        for c in cards {
            list_body = list_body.child(c);
        }

        div()
            .id("terminal-run-configs-scroll")
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .p(px(PAD))
            .flex()
            .flex_col()
            .gap(px(GAP_S))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Named & Compound Run/Debug Configurations"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(GAP_S))
                            .child(
                                Button::new("run-configs-reload-btn")
                                    .xsmall()
                                    .label("Reload")
                                    .tooltip("Reload run configurations from `.tulstudio/run-configs.json`")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.studio.update(cx, |s, cx| s.reload_run_configs(cx));
                                    })),
                            )
                            .child(
                                Button::new("run-configs-done-btn")
                                    .xsmall()
                                    .primary()
                                    .label("Done")
                                    .tooltip("Close Run Configurations overlay")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_configs = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(section("Configurations", theme, list_body))
            .into_any_element()
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let comp_id = self.ctx.component_id.clone();
        let (term_font_family, term_font_size) = {
            let s = self.studio.read(cx);
            (
                StudioSettings::resolve_installed_terminal_font(
                    &s.settings.terminal_font_family,
                    &self.installed_fonts,
                ),
                s.settings.clamped_terminal_font_size(),
            )
        };

        let (has_session, session_title, snap, active_cmd, active_running, active_exit) = {
            if let Ok(guard) = self.terminal_manager.lock() {
                let active = self
                    .session_id
                    .as_deref()
                    .and_then(|sid| guard.session_by_id(sid));
                let has_session = active.is_some();
                let title = active
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| "Terminal".to_string());
                let snap = active.map(|s| s.snapshot()).unwrap_or_default();
                let cmd = active.map(|s| s.command_line.clone()).unwrap_or_default();
                let running = active.map(|s| s.is_running()).unwrap_or(false);
                let exit = active.and_then(|s| s.exit_code());
                (has_session, title, snap, cmd, running, exit)
            } else {
                (
                    false,
                    "Terminal".to_string(),
                    Default::default(),
                    String::new(),
                    false,
                    None,
                )
            }
        };

        let status_dot = if !has_session {
            "○"
        } else if active_running {
            "●"
        } else {
            "○"
        };

        let toolbar = panel_toolbar(&theme)
            .w_full()
            .min_w_0()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if active_running {
                                rgb(0x4ade80).into()
                            } else {
                                theme.text_secondary
                            })
                            .child(status_dot),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(session_title),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S))
                    .child(
                        Button::new(SharedString::from(format!("terminal-new-shell-{comp_id}")))
                            .xsmall()
                            .label("+ Shell")
                            .tooltip("Open a new PTY shell session tab")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_configs = false;
                                if let Err(err) = this
                                    .studio
                                    .update(cx, |s, cx| s.spawn_terminal_shell(cx))
                                {
                                    this.last_error = Some(err);
                                }
                                cx.notify();
                            })),
                    )
                    .child({
                        let mut cfg_btn = Button::new(SharedString::from(format!(
                            "terminal-toggle-configs-{comp_id}"
                        )))
                        .xsmall()
                        .label("Run Configs")
                        .tooltip("Show or hide Run/Debug Configurations runner list");
                        if self.show_configs {
                            cfg_btn = cfg_btn.primary();
                        }
                        cfg_btn.on_click(cx.listener(|this, _, _, cx| {
                            this.show_configs = !this.show_configs;
                            cx.notify();
                        }))
                    })
                    .child(
                        Button::new(SharedString::from(format!("terminal-ctrl-c-{comp_id}")))
                            .xsmall()
                            .label("Ctrl+C")
                            .tooltip("Send SIGINT (^C) to the active terminal process")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_ctrl_c(cx);
                                this.focus_handle.focus(window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("terminal-clear-{comp_id}")))
                            .xsmall()
                            .label("Clear")
                            .tooltip("Clear terminal scrollback and screen buffer")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_active(cx);
                                this.focus_handle.focus(window, cx);
                            })),
                    ),
            );

        let is_focused = self.focus_handle.is_focused(window);
        let body: gpui_kit::AnyElement = if self.show_configs {
            self.render_configs_overlay(&theme, cx)
        } else if !has_session {
            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .child(empty_state(
                    IconName::Bot,
                    "No Terminal Session",
                    "Open a new shell tab or run a named/compound Run Configuration.",
                    Some(
                        Button::new(SharedString::from(format!(
                            "terminal-empty-new-shell-{comp_id}"
                        )))
                        .xsmall()
                        .primary()
                        .label("Open Shell")
                        .tooltip("Spawn a new interactive shell session")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Err(err) = this
                                .studio
                                .update(cx, |s, cx| s.spawn_terminal_shell(cx))
                            {
                                this.last_error = Some(err);
                            }
                            cx.notify();
                        })),
                    ),
                    &theme,
                ))
                .into_any_element()
        } else {
            let app_cursor_keys = snap.app_cursor_keys;
            let in_alt_screen = snap.in_alt_screen;
            let mouse_reporting = snap.mouse_reporting;
            let sgr_mouse_mode = snap.sgr_mouse_mode;
            let alternate_scroll = snap.alternate_scroll;
            let pad = if in_alt_screen { 4.0 } else { PAD };
            let line_h_px = (term_font_size * 1.3).round();
            let font_id = window
                .text_system()
                .resolve_font(&gpui_kit::font(term_font_family.clone()));
            let cell_w_px = window
                .text_system()
                .advance(font_id, px(term_font_size), 'M')
                .ok()
                .map(|sz| f32::from(sz.width))
                .filter(|w| w.is_finite() && *w > 1.0)
                .unwrap_or(term_font_size * 0.602);
            let line_h = px(line_h_px);

            let vp_prepaint = Rc::clone(&self.viewport_bounds);
            let grid_size_cell = Rc::clone(&self.last_grid_size);
            let tm_resize = self.terminal_manager.clone();
            let sid_resize = self.session_id.clone();
            let self_id = cx.entity_id();
            let viewport_measure = canvas(
                move |bounds, _, cx| {
                    vp_prepaint.set(bounds);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    if w > 40.0 && h > 20.0 {
                        let cols = ((w - pad * 2.0) / cell_w_px).floor().clamp(20.0, 400.0) as u16;
                        let rows = ((h - pad * 2.0) / line_h_px).floor().clamp(4.0, 200.0) as u16;
                        let prev = grid_size_cell.get();
                        if (cols, rows) != prev {
                            grid_size_cell.set((cols, rows));
                            if let Some(ref sid) = sid_resize
                                && let Ok(mut guard) = tm_resize.lock()
                            {
                                guard.resize_session(sid, cols, rows);
                            }
                            cx.defer(move |cx| cx.notify(self_id));
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();

            let mut out = div()
                .id(SharedString::from(format!("terminal-output-scroll-{comp_id}")))
                .relative()
                .track_focus(&self.focus_handle)
                .key_context("TerminalPanel")
                .on_action(cx.listener(|this, _: &TerminalTab, _, cx| {
                    this.write_to_active(b"\t", cx);
                }))
                .on_action(cx.listener(|this, _: &TerminalBacktab, _, cx| {
                    this.write_to_active(b"\x1b[Z", cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                        this.focus_handle.focus(window, cx);
                        if let Some(ref sid) = this.session_id
                            && let Ok(mut guard) = this.terminal_manager.lock()
                        {
                            guard.set_active(sid);
                        }
                        if mouse_reporting && !ev.modifiers.shift {
                            let (col1, row1) =
                                this.point_to_cell(ev.position, pad, cell_w_px, line_h_px);
                            let seq = encode_mouse_event(0, col1, row1, true, sgr_mouse_mode);
                            this.write_to_active(&seq, cx);
                        } else {
                            let total_lines = this.last_lines.len();
                            let (row, col) = this.point_to_line_col(
                                ev.position,
                                pad,
                                cell_w_px,
                                line_h_px,
                                total_lines,
                            );
                            if ev.click_count >= 3 {
                                let line_len = this
                                    .last_lines
                                    .get(row)
                                    .map(|l| l.chars().count())
                                    .unwrap_or(0);
                                this.selection_anchor = Some((row, 0));
                                this.selection_end = Some((row, line_len));
                                this.is_selecting = false;
                            } else if ev.click_count == 2 {
                                let line = this
                                    .last_lines
                                    .get(row)
                                    .map(|s| s.as_str())
                                    .unwrap_or("");
                                let (ws, we) = word_bounds_at(line, col);
                                this.selection_anchor = Some((row, ws));
                                this.selection_end = Some((row, we));
                                this.is_selecting = false;
                            } else {
                                this.selection_anchor = Some((row, col));
                                this.selection_end = Some((row, col));
                                this.is_selecting = true;
                            }
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                    if this.is_selecting && ev.dragging() {
                        let total_lines = this.last_lines.len();
                        let pos = this.point_to_line_col(
                            ev.position,
                            pad,
                            cell_w_px,
                            line_h_px,
                            total_lines,
                        );
                        if this.selection_end != Some(pos) {
                            this.selection_end = Some(pos);
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &gpui_kit::MouseUpEvent, _, cx| {
                        if mouse_reporting && !ev.modifiers.shift && !this.is_selecting {
                            let (col1, row1) =
                                this.point_to_cell(ev.position, pad, cell_w_px, line_h_px);
                            let seq = encode_mouse_event(0, col1, row1, false, sgr_mouse_mode);
                            this.write_to_active(&seq, cx);
                        }
                        if this.is_selecting {
                            this.is_selecting = false;
                            if this.selection_anchor == this.selection_end {
                                this.selection_anchor = None;
                                this.selection_end = None;
                            }
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                        if mouse_reporting && !ev.modifiers.shift {
                            let (col1, row1) =
                                this.point_to_cell(ev.position, pad, cell_w_px, line_h_px);
                            let seq = encode_mouse_event(2, col1, row1, true, sgr_mouse_mode);
                            this.write_to_active(&seq, cx);
                        } else {
                            this.open_terminal_context_menu(ev.position, has_session, cx);
                            cx.stop_propagation();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui_kit::MouseUpEvent, _, cx| {
                        if mouse_reporting && !ev.modifiers.shift {
                            let (col1, row1) =
                                this.point_to_cell(ev.position, pad, cell_w_px, line_h_px);
                            let seq = encode_mouse_event(2, col1, row1, false, sgr_mouse_mode);
                            this.write_to_active(&seq, cx);
                        }
                    }),
                )
                .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                    let forward_scroll = mouse_reporting || (in_alt_screen && alternate_scroll);
                    if !forward_scroll {
                        return;
                    }
                    let dy = f32::from(ev.delta.pixel_delta(line_h).y);
                    if dy.abs() > 0.05 {
                        let prev = this.scroll_accum_y.get();
                        let next = if prev != 0.0 && prev.signum() != dy.signum() {
                            dy
                        } else {
                            prev + dy
                        };
                        let step_px = (line_h_px * 0.75).max(8.0);
                        let raw_steps = (next.abs() / step_px).floor() as usize;
                        if raw_steps > 0 {
                            let steps = raw_steps.min(5);
                            let up = next > 0.0;
                            let consumed = (raw_steps as f32) * step_px * next.signum();
                            this.scroll_accum_y.set(next - consumed);
                            let mut payload = Vec::new();
                            if mouse_reporting {
                                let btn = if up { 64 } else { 65 };
                                let (col1, row1) =
                                    this.point_to_cell(ev.position, pad, cell_w_px, line_h_px);
                                let seq = encode_mouse_event(btn, col1, row1, true, sgr_mouse_mode);
                                for _ in 0..steps {
                                    payload.extend_from_slice(&seq);
                                }
                            } else {
                                let seq = encode_alt_scroll_event(up, app_cursor_keys);
                                for _ in 0..steps {
                                    payload.extend_from_slice(seq);
                                }
                            }
                            this.write_to_active(&payload, cx);
                        } else {
                            this.scroll_accum_y.set(next);
                        }
                    }
                    cx.stop_propagation();
                }))
                .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    if !this.focus_handle.is_focused(window) {
                        return;
                    }
                    if ev.keystroke.modifiers.platform
                        && ev.keystroke.key.eq_ignore_ascii_case("c")
                        && let Some(text) = extract_selected_text(
                            &this.last_lines,
                            this.selection_anchor,
                            this.selection_end,
                        )
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    if ev.keystroke.modifiers.platform
                        && ev.keystroke.key.eq_ignore_ascii_case("a")
                        && !this.last_lines.is_empty()
                    {
                        let last_row = this.last_lines.len() - 1;
                        let last_col = this.last_lines[last_row].chars().count();
                        this.selection_anchor = Some((0, 0));
                        this.selection_end = Some((last_row, last_col));
                        window.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if ev.keystroke.modifiers.platform
                        && ev.keystroke.key.eq_ignore_ascii_case("v")
                        && let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        this.write_to_active(text.as_bytes(), cx);
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    if let Some(bytes) = keystroke_to_pty_bytes(ev, app_cursor_keys) {
                        this.selection_anchor = None;
                        this.selection_end = None;
                        this.write_to_active(&bytes, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }))
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .bg(rgb(0x0b0f17))
                .p(px(pad))
                .font_family(SharedString::from(term_font_family.clone()))
                .text_size(px(term_font_size));
            if let Some(fb) = tul_gpui::linux_glyph_fallbacks(&self.installed_fonts) {
                out.text_style().font_fallbacks = Some(fb);
            }
            let mut out = out
                .flex()
                .flex_col()
                .gap(px(0.0))
                .child(viewport_measure);
            out = if in_alt_screen {
                out.overflow_hidden()
            } else {
                out.overflow_y_scroll()
                    .overflow_x_hidden()
                    .track_scroll(&self.scroll_handle)
            };

            self.last_lines = snap
                .lines
                .iter()
                .map(|line| line.iter().map(|s| s.text.as_str()).collect::<String>())
                .collect();
            let active_sel = normalize_selection(self.selection_anchor, self.selection_end);
            let default_fg: Hsla = rgb(0xe2e8f0).into();
            let term_bg: Hsla = rgb(0x0b0f17).into();
            let font_shared = SharedString::from(term_font_family.clone());
            let show_cursor = is_focused && snap.cursor_visible;
            let cursor_row = snap.cursor_row;
            let cursor_col = snap.cursor_col;
            for (idx, line) in snap.lines.into_iter().enumerate() {
                let is_cursor_row = show_cursor && idx == cursor_row;
                let char_len: usize = line.iter().map(|s| s.text.chars().count()).sum();
                if line.is_empty() && !is_cursor_row {
                    out = out.child(div().flex_none().h(line_h));
                    continue;
                }
                let row_sel = row_selection_range(idx, char_len, active_sel);
                let mut row = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .h(line_h)
                    .flex()
                    .flex_row()
                    .items_center()
                    .whitespace_nowrap();
                let mut col_offset = 0usize;
                let mut cursor_rendered = false;
                for span in line {
                    let span_chars: Vec<char> = span.text.chars().collect();
                    let span_len = span_chars.len();
                    let fg = ansi_color(span.fg, default_fg);
                    let bg = if span.bg == TermColor::Default {
                        None
                    } else {
                        Some(ansi_color(span.bg, term_bg))
                    };
                    let mut run_start = 0usize;
                    while run_start < span_len {
                        let abs_col = col_offset + run_start;
                        let is_cur = is_cursor_row && abs_col == cursor_col;
                        let is_sel = row_sel.is_some_and(|(s, e)| abs_col >= s && abs_col < e);
                        if is_cur {
                            cursor_rendered = true;
                        }
                        let mut run_end = run_start + 1;
                        if !is_cur {
                            while run_end < span_len {
                                let next_col = col_offset + run_end;
                                if is_cursor_row && next_col == cursor_col {
                                    break;
                                }
                                let next_sel =
                                    row_sel.is_some_and(|(s, e)| next_col >= s && next_col < e);
                                if next_sel != is_sel {
                                    break;
                                }
                                run_end += 1;
                            }
                        }
                        let part: String = span_chars[run_start..run_end].iter().collect();
                        let (part_fg, part_bg) = if is_cur {
                            (rgb(0x0b0f17).into(), Some(rgb(0x38bdf8).into()))
                        } else if is_sel {
                            (rgb(0xffffff).into(), Some(rgb(0x2563eb).into()))
                        } else {
                            (fg, bg)
                        };
                        row = append_cell_segments(
                            row,
                            &part,
                            part_fg,
                            part_bg,
                            span.bold,
                            &font_shared,
                            term_font_size,
                            line_h,
                            cell_w_px,
                        );
                        run_start = run_end;
                    }
                    col_offset += span_len;
                }
                if is_cursor_row && (!cursor_rendered || cursor_col >= char_len) {
                    if cursor_col > char_len {
                        let pad_count = (cursor_col - char_len).min(120);
                        let pad_spaces = " ".repeat(pad_count);
                        row = row.child(
                            div()
                                .flex_none()
                                .w(px(pad_count as f32 * cell_w_px))
                                .font_family(font_shared.clone())
                                .text_size(px(term_font_size))
                                .line_height(line_h)
                                .whitespace_nowrap()
                                .child(pad_spaces),
                        );
                    }
                    row = row.child(
                        div()
                            .flex_none()
                            .w(px(cell_w_px))
                            .font_family(font_shared.clone())
                            .text_size(px(term_font_size))
                            .line_height(line_h)
                            .bg(rgb(0x38bdf8))
                            .text_color(rgb(0x0b0f17))
                            .child(" "),
                    );
                }
                out = out.child(row);
            }
            out.into_any_element()
        };

        let _ = (active_cmd, active_running, active_exit);

        div()
            .id("tul-studio-terminal-root")
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(theme.bg_base)
            .flex()
            .flex_col()
            .child(toolbar)
            .child(h_divider(&theme))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_selection_extracts_single_and_multiline_and_reversed() {
        let lines = vec![
            "hello world   ".to_string(),
            "second line".to_string(),
            "third".to_string(),
        ];
        assert_eq!(
            extract_selected_text(&lines, Some((0, 6)), Some((0, 11))),
            Some("world".to_string())
        );
        // Reversed selection
        assert_eq!(
            extract_selected_text(&lines, Some((1, 6)), Some((0, 6))),
            Some("world\nsecond".to_string())
        );
        // Empty / collapsed selection
        assert_eq!(extract_selected_text(&lines, Some((0, 2)), Some((0, 2))), None);
    }

    #[test]
    fn terminal_word_bounds_and_row_range_work() {
        assert_eq!(word_bounds_at("cargo test --lib", 7), (6, 10));
        assert_eq!(word_bounds_at("foo/bar.rs:12", 5), (0, 10));
        let sel = normalize_selection(Some((0, 4)), Some((2, 3)));
        assert_eq!(row_selection_range(0, 10, sel), Some((4, 10)));
        assert_eq!(row_selection_range(1, 10, sel), Some((0, 10)));
        assert_eq!(row_selection_range(2, 10, sel), Some((0, 3)));
        assert_eq!(row_selection_range(3, 10, sel), None);
    }
}
