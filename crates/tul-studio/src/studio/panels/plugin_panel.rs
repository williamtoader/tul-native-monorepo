use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    div, px, rgba, App, AppContext, ClipboardItem, Context, CursorStyle, Entity, Focusable as _,
    FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, Theme as TulTheme, ThemeId};
use tul_plugin_abi::{ActiveContext, McpServerSpec, ThemeContribution, Tone, UiEvent, UiNode};
use tul_ui::{
    badge_pill, empty_state, h_divider, kbd_shortcut, panel_toolbar, section, segmented_item,
    segmented_track, selectable_row, status_bar, v_divider, Density, GAP_M, GAP_S, PAD,
};

use crate::studio::state::StudioState;

fn should_sync_plugin_input(
    incoming: &str,
    last_synced: Option<&str>,
    current_value: &str,
    is_focused: bool,
) -> bool {
    !incoming.is_empty()
        && last_synced != Some(incoming)
        && current_value != incoming
        && !is_focused
}

pub fn parse_plugin_hex_color(raw: &str) -> Option<Hsla> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    let val = match hex.len() {
        6 => (u32::from_str_radix(hex, 16).ok()? << 8) | 0xff,
        8 => u32::from_str_radix(hex, 16).ok()?,
        _ => return None,
    };
    Some(rgba(val).into())
}

pub fn theme_from_contribution(contrib: &ThemeContribution) -> TulTheme {
    let base_id = match contrib.base.trim().to_ascii_lowercase().as_str() {
        "executive" => ThemeId::Executive,
        "nordic" => ThemeId::Nordic,
        "cyber" => ThemeId::Cyber,
        "light" => ThemeId::Light,
        "retro" => ThemeId::Retro,
        _ => ThemeId::Orbit,
    };
    let mut theme = TulTheme::from_id(base_id);
    let mut base_overridden = false;
    let mut panel_overridden = false;
    let mut accent_overridden = false;

    if let Some(ref c) = contrib.bg_base
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_base = h;
        base_overridden = true;
    }
    if let Some(ref c) = contrib.bg_panel
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_panel = h;
        panel_overridden = true;
    }
    if let Some(ref c) = contrib.bg_tab
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_tab = h;
    }
    if let Some(ref c) = contrib.bg_tab_active
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_tab_active = h;
    } else if panel_overridden {
        theme.bg_tab_active = theme.bg_panel;
    }
    if let Some(ref c) = contrib.bg_header
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_header = h;
        theme.bg_header_active = h;
    } else if panel_overridden {
        theme.bg_header = theme.bg_panel;
        theme.bg_header_active = theme.bg_panel;
    }
    if let Some(ref c) = contrib.bg_editor
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_editor = h;
    } else if base_overridden {
        theme.bg_editor = theme.bg_base;
    }
    if let Some(ref c) = contrib.accent
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.accent = h;
        accent_overridden = true;
    }
    if let Some(ref c) = contrib.accent_hover
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.accent_hover = h;
    } else if accent_overridden {
        theme.accent_hover = theme.accent;
    }
    if let Some(ref c) = contrib.border_active_stack
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.border_active_stack = h;
    } else if accent_overridden {
        theme.border_active_stack = theme.accent;
    }
    if let Some(ref c) = contrib.text_primary
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.text_primary = h;
    }
    if let Some(ref c) = contrib.text_secondary
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.text_secondary = h;
    }
    if let Some(ref c) = contrib.border
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.border = h;
    }
    theme
}

/// Choose the closest built-in `ThemeId` (Light vs Orbit dark) for syncing GPUI Kit widgets.
pub fn kit_theme_id_for_tul_theme(theme: &TulTheme) -> ThemeId {
    let rgba: gpui_kit::Rgba = theme.bg_base.into();
    let luma = 0.299 * rgba.r + 0.587 * rgba.g + 0.114 * rgba.b;
    if luma > 0.55 {
        ThemeId::Light
    } else {
        ThemeId::Orbit
    }
}

pub struct PluginPanelView {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    plugin_id: String,
    panel_id: String,
    inputs: HashMap<String, Entity<InputState>>,
    input_clear_on_submit: Rc<RefCell<HashMap<String, bool>>>,
    last_synced_input_values: HashMap<String, String>,
    mcp_servers: Vec<McpServerSpec>,
    cached_tree: Option<Arc<UiNode>>,
    synced_plugin_rev: u64,
    last_context_key: (String, Option<String>),
    render_epoch: u64,
    last_error: Option<String>,
}

struct BgPluginResult {
    tree: Option<Result<UiNode, String>>,
    clipboard: Option<String>,
    toasts: Vec<(String, String)>,
    open_files: Vec<tul_plugin_abi::OpenFileRequest>,
    decorations: Option<HashMap<String, Vec<tul_plugin_abi::EditorDecoration>>>,
}

impl PluginPanelView {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        plugin_id: String,
        panel_id: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (chrome_domain, project_domain) = {
            let st = studio.read(cx);
            (st.chrome_domain.clone(), st.project_domain.clone())
        };
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&project_domain, |_, _, cx| cx.notify()).detach();

        let mcp_servers = tul_plugin_host::discover_agy_mcp_servers();
        let (pm_init, init_rev, init_ctx, init_ctx_key) = {
            let st = studio.read(cx);
            let root = st.project_root.to_string_lossy().into_owned();
            let active = st
                .active_file_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned());
            let ctx = ActiveContext {
                workspace_root: root.clone(),
                active_file: active.clone(),
                mcp_servers: mcp_servers.clone(),
            };
            (st.plugin_manager.clone(), st.plugin_ui_revision, ctx, (root, active))
        };

        // Background tick loop: executes `plugin_on_tick` and (when dirty) `render_panel`
        // completely off the GPUI UI thread so slow WASM plugins never stall 120fps frames.
        let pid_tick = plugin_id.clone();
        let panel_tick = panel_id.clone();
        let pm_tick = pm_init.clone();
        cx.spawn(async move |weak, cx| {
            let mut native_ui_rev: u64 = 0;
            loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let (active_ctx, proxy_opt, debug_pid) = match weak.read_with(cx, |this, cx| {
                let st = this.studio.read(cx);
                (
                    this.current_active_context(cx),
                    st.plugin_debug_proxy.clone(),
                    st.debug_plugin_id.clone(),
                )
            }) {
                Ok(v) => v,
                Err(_) => break,
            };
            if let Some(proxy) = proxy_opt
                && debug_pid.as_deref() == Some(pid_tick.as_str())
            {
                if let Some((rev, tree, clipboard, toasts)) =
                    proxy.poll_ui_update(native_ui_rev, active_ctx)
                {
                    native_ui_rev = rev;
                    let res = weak.update(cx, |this, cx| {
                        this.apply_bg_result(
                            BgPluginResult {
                                tree: Some(Ok(tree)),
                                clipboard,
                                toasts,
                                open_files: Vec::new(),
                                decorations: None,
                            },
                            cx,
                        );
                    });
                    if res.is_err() {
                        break;
                    }
                }
                continue;
            }
            let pm_bg = pm_tick.clone();
            let pid_bg = pid_tick.clone();
            let panel_bg = panel_tick.clone();
            let tick_out: Option<BgPluginResult> = cx
                .background_executor()
                .spawn(async move {
                    let inst_arc = {
                        let mgr = pm_bg.lock().ok()?;
                        mgr.plugin_handle(&pid_bg)?
                    };
                    let out = {
                        let mut inst = inst_arc.lock().ok()?;
                        inst.set_active_context(active_ctx);
                        match inst.poll_tick() {
                            Ok(true) => {
                                let tree = inst.render_panel(&panel_bg);
                                let clipboard = inst.take_clipboard();
                                let toasts = inst.drain_toasts();
                                let open_files = inst.drain_open_files();
                                Some((Some(tree), clipboard, toasts, open_files, true))
                            }
                            Ok(false) => None,
                            Err(err) => Some((Some(Err(err)), None, Vec::new(), Vec::new(), false)),
                        }
                    }?;
                    let decorations = if out.4 {
                        pm_bg.try_lock().ok().map(|g| g.all_editor_decorations())
                    } else {
                        None
                    };
                    Some(BgPluginResult {
                        tree: out.0,
                        clipboard: out.1,
                        toasts: out.2,
                        open_files: out.3,
                        decorations,
                    })
                })
                .await;
            if let Some(out) = tick_out {
                let res = weak.update(cx, |this, cx| {
                    this.apply_bg_result(out, cx);
                });
                if res.is_err() {
                    break;
                }
            }
        }
        })
        .detach();

        let mut view = Self {
            ctx,
            studio,
            plugin_id,
            panel_id,
            inputs: HashMap::new(),
            input_clear_on_submit: Rc::new(RefCell::new(HashMap::new())),
            last_synced_input_values: HashMap::new(),
            mcp_servers,
            cached_tree: None,
            synced_plugin_rev: init_rev,
            last_context_key: init_ctx_key,
            render_epoch: 0,
            last_error: None,
        };
        view.schedule_background_render_with_ctx(pm_init, init_ctx, cx);
        view
    }

    fn current_active_context(&self, cx: &App) -> ActiveContext {
        let st = self.studio.read(cx);
        ActiveContext {
            workspace_root: st.project_root.to_string_lossy().into_owned(),
            active_file: st
                .active_file_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            mcp_servers: self.mcp_servers.clone(),
        }
    }

    fn apply_bg_result(&mut self, out: BgPluginResult, cx: &mut Context<Self>) {
        if let Some(tree_res) = out.tree {
            match tree_res {
                Ok(tree) => {
                    self.cached_tree = Some(Arc::new(tree));
                    self.last_error = None;
                }
                Err(err) => {
                    self.last_error = Some(err);
                }
            }
        }
        self.flush_host_side_effects(out.clipboard, out.toasts, cx);
        let has_open_files = !out.open_files.is_empty();
        if out.decorations.is_some() || has_open_files {
            self.studio.update(cx, |s, cx| {
                if let Some(decs) = out.decorations {
                    s.plugin_editor_decorations = decs;
                }
                for req in out.open_files {
                let target_path = if let Some(content) = req.content {
                    let dir = std::env::temp_dir().join("tul-studio-diff");
                    let _ = std::fs::create_dir_all(&dir);
                    let safe_name = req
                        .path
                        .replace(['/', '\\', ':'], "_");
                    let p = dir.join(safe_name);
                    let _ = std::fs::write(&p, content);
                    p
                } else {
                    let p = std::path::PathBuf::from(&req.path);
                    if p.is_absolute() {
                        p
                    } else {
                        s.project_root.join(p)
                    }
                };
                s.open_file_in_workspace(target_path, req.line.map(|l| (l, 1)), cx);
                }
            });
        }
        cx.notify();
    }

    fn schedule_background_render_with_ctx(
        &mut self,
        pm: Arc<std::sync::Mutex<tul_plugin_host::PluginManager>>,
        active_ctx: ActiveContext,
        cx: &mut Context<Self>,
    ) {
        self.render_epoch += 1;
        let epoch = self.render_epoch;
        let pid = self.plugin_id.clone();
        let panel = self.panel_id.clone();
        cx.spawn(async move |weak, cx| {
            let out = cx
                .background_executor()
                .spawn(async move {
                    let inst_arc = {
                        let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                        guard.plugin_handle(&pid)
                    };
                    if let Some(inst_arc) = inst_arc {
                        let (tree, clipboard, toasts, open_files) = {
                            let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inst.set_active_context(active_ctx);
                            (
                                inst.render_panel(&panel),
                                inst.take_clipboard(),
                                inst.drain_toasts(),
                                inst.drain_open_files(),
                            )
                        };
                        let decorations = pm.try_lock().ok().map(|g| g.all_editor_decorations());
                        BgPluginResult {
                            tree: Some(tree),
                            clipboard,
                            toasts,
                            open_files,
                            decorations,
                        }
                    } else {
                        BgPluginResult {
                            tree: Some(Err(format!("Plugin `{pid}` is not loaded"))),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                            decorations: None,
                        }
                    }
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.render_epoch == epoch {
                    this.apply_bg_result(out, cx);
                }
            });
        })
        .detach();
    }

    fn flush_host_side_effects(
        &self,
        clipboard: Option<String>,
        toasts: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(text) = clipboard {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        if let Some((kind, msg)) = toasts.into_iter().last() {
            let toast_kind = match kind.trim().to_ascii_lowercase().as_str() {
                "error" => tul_core::ToastKind::Error,
                "warning" | "warn" => tul_core::ToastKind::Warning,
                "success" => tul_core::ToastKind::Success,
                _ => tul_core::ToastKind::Info,
            };
            let ws_weak = self.studio.update(cx, |s, cx| {
                s.status_text = msg.clone();
                cx.notify();
                s.workspace.clone()
            });
            if let Some(ws_weak) = ws_weak
                && let Some(ws) = ws_weak.upgrade()
            {
                ws.update(cx, |ws, cx| ws.show_toast(msg, toast_kind, cx));
            }
        }
    }

    fn dispatch_plugin_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        let active_ctx = self.current_active_context(cx);
        {
            let st = self.studio.read(cx);
            if let Some(ref proxy) = st.plugin_debug_proxy
                && st.debug_plugin_id.as_deref() == Some(self.plugin_id.as_str())
            {
                proxy.push_ui_event(event, active_ctx);
                return;
            }
        }
        let pm = self.studio.read(cx).plugin_manager.clone();
        let pid = self.plugin_id.clone();
        let panel = self.panel_id.clone();
        self.render_epoch += 1;
        let epoch = self.render_epoch;
        cx.spawn(async move |weak, cx| {
            let out: Option<BgPluginResult> = cx
                .background_executor()
                .spawn(async move {
                    let inst_arc = {
                        let mgr = pm.lock().unwrap_or_else(|e| e.into_inner());
                        mgr.plugin_handle(&pid)
                    };
                    if let Some(inst_arc) = inst_arc {
                        let (tree, want_decorations, clipboard, toasts, open_files) = {
                            let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inst.set_active_context(active_ctx);
                            let event_res = inst.dispatch_event(&event);
                            let (tree, want_decorations) = match event_res {
                                Ok(true) => (Some(inst.render_panel(&panel)), true),
                                Ok(false) => (None, false),
                                Err(err) => (Some(Err(err)), false),
                            };
                            (
                                tree,
                                want_decorations,
                                inst.take_clipboard(),
                                inst.drain_toasts(),
                                inst.drain_open_files(),
                            )
                        };
                        let decorations = if want_decorations {
                            pm.try_lock().ok().map(|g| g.all_editor_decorations())
                        } else {
                            None
                        };
                        if tree.is_none()
                            && clipboard.is_none()
                            && toasts.is_empty()
                            && open_files.is_empty()
                        {
                            None
                        } else {
                            Some(BgPluginResult {
                                tree,
                                clipboard,
                                toasts,
                                open_files,
                                decorations,
                            })
                        }
                    } else {
                        Some(BgPluginResult {
                            tree: Some(Err(format!("Plugin `{pid}` is not loaded"))),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                            decorations: None,
                        })
                    }
                })
                .await;
            if let Some(out) = out {
                let _ = weak.update(cx, |this, cx| {
                    if epoch >= this.render_epoch {
                        this.apply_bg_result(out, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn ensure_input(
        &mut self,
        id: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(existing) = self.inputs.get(id) {
            return existing.clone();
        }
        let ph = placeholder.to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
        let input_id = id.to_string();
        let clear_map = self.input_clear_on_submit.clone();
        cx.subscribe_in(&input, window, move |this: &mut Self, state, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::Change => {
                    let val = state.read(cx).value().to_string();
                    this.last_synced_input_values
                        .insert(input_id.clone(), val.clone());
                    this.dispatch_plugin_event(
                        UiEvent::InputChange {
                            id: input_id.clone(),
                            value: val,
                        },
                        cx,
                    );
                }
                InputEvent::PressEnter { .. } => {
                    let val = state.read(cx).value().to_string();
                    let should_clear = clear_map.borrow().get(&input_id).copied().unwrap_or(false);
                    if should_clear {
                        state.update(cx, |s, cx| s.set_value("", window, cx));
                        this.last_synced_input_values
                            .insert(input_id.clone(), String::new());
                    }
                    this.dispatch_plugin_event(
                        UiEvent::InputSubmit {
                            id: input_id.clone(),
                            value: val,
                        },
                        cx,
                    );
                }
                _ => {}
            }
        })
        .detach();
        self.inputs.insert(id.to_string(), input.clone());
        input
    }

    fn namespaced_id(&self, node_id: &str) -> SharedString {
        SharedString::from(format!("plugin:{}:{node_id}", self.plugin_id))
    }

    fn render_ui_node(
        &mut self,
        node: &UiNode,
        is_root: bool,
        in_row: bool,
        auto_id_seq: &mut usize,
        theme: &TulTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match node {
            UiNode::Column { gap, pad, children } => {
                let mut el = if is_root {
                    div()
                        .flex_1()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                } else {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                }
                .gap(px(gap.unwrap_or(GAP_S)));
                if let Some(p) = pad {
                    el = el.p(px(*p));
                }
                for child in children {
                    el = el.child(
                        self.render_ui_node(child, false, false, auto_id_seq, theme, window, cx),
                    );
                }
                el.into_any_element()
            }
            UiNode::Row {
                gap,
                pad,
                justify,
                children,
            } => {
                let mut el = div()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(gap.unwrap_or(GAP_S)));
                if !in_row {
                    el = el.flex_none().w_full();
                }
                if let Some(p) = pad {
                    el = el.p(px(*p));
                }
                match justify.as_deref() {
                    Some("between") => {
                        el = el.w_full().justify_between();
                    }
                    Some("center") => {
                        el = el.w_full().justify_center();
                    }
                    Some("end") => {
                        el = el.w_full().justify_end();
                    }
                    _ => {
                        el = el.flex_wrap();
                    }
                }
                for child in children {
                    el = el.child(
                        self.render_ui_node(child, false, true, auto_id_seq, theme, window, cx),
                    );
                }
                el.into_any_element()
            }
            UiNode::ScrollColumn {
                id,
                gap,
                pad,
                children,
            } => {
                let mut el = div()
                    .id(self.namespaced_id(id))
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .p(px(pad.unwrap_or(PAD)))
                    .flex()
                    .flex_col()
                    .gap(px(gap.unwrap_or(GAP_M)));
                for child in children {
                    el = el.child(
                        self.render_ui_node(child, false, false, auto_id_seq, theme, window, cx),
                    );
                }
                el.into_any_element()
            }
            UiNode::Toolbar { children } => {
                let mut el = panel_toolbar(theme).w_full().min_w_0();
                for child in children {
                    el = el.child(
                        self.render_ui_node(child, false, true, auto_id_seq, theme, window, cx),
                    );
                }
                el.into_any_element()
            }
            UiNode::Section { title, children } => {
                let mut body = div().w_full().min_w_0().flex().flex_col().gap(px(GAP_S));
                for child in children {
                    body = body.child(
                        self.render_ui_node(child, false, false, auto_id_seq, theme, window, cx),
                    );
                }
                section(title.clone(), theme, body)
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .into_any_element()
            }
            UiNode::Text {
                text,
                muted,
                bold,
                mono,
            } => {
                let mut el = div()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(if *muted {
                        theme.text_secondary
                    } else {
                        theme.text_primary
                    })
                    .child(text.clone());
                if !in_row {
                    el = el.w_full();
                }
                if *bold {
                    el = el.font_weight(FontWeight::SEMIBOLD);
                }
                if *mono {
                    el = el.font_family(theme.mono_font_family.clone());
                }
                el.into_any_element()
            }
            UiNode::Markdown { id, content } => div()
                .w_full()
                .min_w_0()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(TextView::markdown(self.namespaced_id(id), content.clone()).selectable(true))
                .into_any_element(),
            UiNode::CodeBlock {
                id,
                code,
                language,
                copyable,
            } => {
                *auto_id_seq += 1;
                let seq = *auto_id_seq;
                let cb_id = id.clone().unwrap_or_else(|| format!("code-{seq}"));
                let mut block = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .rounded(px(6.0))
                    .bg(theme.bg_base)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .flex()
                    .flex_col();

                if language.is_some() || *copyable {
                    let lang_label = language.clone().unwrap_or_else(|| "code".to_string());
                    let mut header = div()
                        .w_full()
                        .min_w_0()
                        .px(px(8.0))
                        .py(px(4.0))
                        .bg(theme.bg_tab)
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.text_secondary)
                                .child(lang_label),
                        );
                    if *copyable {
                        let copy_id = id
                            .as_ref()
                            .map(|s| format!("{s}-copy"))
                            .unwrap_or_else(|| format!("copy-code-{seq}"));
                        let code_text = code.clone();
                        header = header.child(
                            Button::new(self.namespaced_id(&copy_id))
                                .xsmall()
                                .ghost()
                                .label("Copy")
                                .tooltip("Copy code block to clipboard")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        code_text.clone(),
                                    ));
                                    this.studio.update(cx, |s, cx| {
                                        s.status_text = "Copied code block to clipboard".into();
                                        cx.notify();
                                    });
                                })),
                        );
                    }
                    block = block.child(header);
                }

                block
                    .child(
                        div()
                            .id(self.namespaced_id(&format!("{cb_id}-pre")))
                            .w_full()
                            .min_w_0()
                            .overflow_x_scroll()
                            .p(px(8.0))
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(11.5))
                            .text_color(theme.text_primary)
                            .child(code.clone()),
                    )
                    .into_any_element()
            }
            UiNode::Card {
                tone,
                pad,
                gap,
                children,
            } => {
                let (bg, border) = match tone.as_deref() {
                    Some("user") | Some("accent") => (theme.bg_tab, theme.accent),
                    Some("assistant") => (theme.bg_panel, theme.border),
                    Some("success") => (theme.bg_tab, theme.success),
                    Some("warning") => (theme.bg_tab, theme.warning),
                    Some("error") | Some("danger") => (theme.bg_tab, theme.danger),
                    Some("info") => (theme.bg_tab, theme.info),
                    _ => (theme.bg_panel, theme.border),
                };
                let mut card = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(pad.unwrap_or(8.0)))
                    .rounded(px(6.0))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap(px(gap.unwrap_or(GAP_S)));
                for child in children {
                    card = card.child(
                        self.render_ui_node(child, false, false, auto_id_seq, theme, window, cx),
                    );
                }
                card.into_any_element()
            }
            UiNode::Collapsible {
                id,
                title,
                badge,
                open,
                children,
            } => {
                let cid = id.clone();
                let chevron = if *open { "▾" } else { "▸" };
                let mut header = div()
                    .id(self.namespaced_id(&format!("{id}-hdr")))
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(theme.bg_tab)
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(GAP_S))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dispatch_plugin_event(
                            UiEvent::Click { id: cid.clone() },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_secondary)
                            .child(format!("{chevron} {title}")),
                    );
                if let Some(b) = badge {
                    header = header.child(badge_pill(b.clone(), theme));
                }

                let mut box_el = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.border)
                    .p(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(header);
                if *open {
                    for child in children {
                        box_el = box_el.child(self.render_ui_node(
                            child,
                            false,
                            false,
                            auto_id_seq,
                            theme,
                            window,
                            cx,
                        ));
                    }
                }
                box_el.into_any_element()
            }
            UiNode::Button {
                id,
                label,
                primary,
                disabled,
                tone,
                tooltip,
            } => {
                let bid = id.clone();
                let btn = Button::new(self.namespaced_id(id))
                    .xsmall()
                    .min_w(px(22.0))
                    .label(label.clone());
                let btn = match tone {
                    Tone::Danger => btn.danger(),
                    Tone::Accent => btn.primary(),
                    Tone::Success => btn.ghost().text_color(theme.success),
                    Tone::Warning => btn.ghost().text_color(theme.warning),
                    Tone::Neutral => {
                        if *primary {
                            btn.primary()
                        } else {
                            btn.ghost()
                        }
                    }
                };
                let btn = if let Some(tip) = tooltip {
                    btn.tooltip(tip.clone())
                } else {
                    btn.tooltip(label.clone())
                };
                btn.disabled(*disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dispatch_plugin_event(
                            UiEvent::Click { id: bid.clone() },
                            cx,
                        );
                    }))
                    .into_any_element()
            }
            UiNode::TextInput {
                id,
                value,
                placeholder,
                submit_label,
                style,
                clear_on_submit,
            } => {
                let input_state = self.ensure_input(id, placeholder, window, cx);
                let is_composer = style.as_deref() == Some("composer")
                    || (style.is_none() && submit_label.is_some());
                let should_clear = clear_on_submit.unwrap_or(is_composer);
                self.input_clear_on_submit
                    .borrow_mut()
                    .insert(id.clone(), should_clear);
                let (current_value, is_focused) = {
                    let st = input_state.read(cx);
                    (
                        st.value().to_string(),
                        st.focus_handle(cx).is_focused(window),
                    )
                };
                if should_sync_plugin_input(
                    value,
                    self.last_synced_input_values.get(id).map(String::as_str),
                    &current_value,
                    is_focused,
                ) {
                    let synced = value.clone();
                    input_state.update(cx, |s, cx| s.set_value(synced.clone(), window, cx));
                    self.last_synced_input_values.insert(id.clone(), synced);
                } else if current_value == *value {
                    self.last_synced_input_values
                        .insert(id.clone(), value.clone());
                }

                let input_id = id.clone();
                let mut row = if is_composer {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .p(px(8.0))
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.bg_tab)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Input::new(&input_state).small()),
                        )
                } else if in_row {
                    div()
                        .flex_1()
                        .min_w(px(120.0))
                        .max_w_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Input::new(&input_state).xsmall()),
                        )
                } else {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Input::new(&input_state).xsmall()),
                        )
                };
                if let Some(lbl) = submit_label
                    && !lbl.is_empty()
                {
                    let st_for_submit = input_state.clone();
                    let btn = Button::new(self.namespaced_id(&format!("{id}-submit")))
                        .primary()
                        .label(lbl.clone())
                        .tooltip(format!("Submit `{}`", lbl));
                    let btn = if is_composer { btn.small() } else { btn.xsmall() };
                    row = row.child(btn.on_click(cx.listener(move |this, _, window, cx| {
                        let val = st_for_submit.read(cx).value().to_string();
                        if should_clear {
                            st_for_submit.update(cx, |s, cx| s.set_value("", window, cx));
                            this.last_synced_input_values
                                .insert(input_id.clone(), String::new());
                        }
                        this.dispatch_plugin_event(
                            UiEvent::InputSubmit {
                                id: input_id.clone(),
                                value: val,
                            },
                            cx,
                        );
                    })));
                }
                row.into_any_element()
            }
            UiNode::Badge { text, tone } => {
                let mut pill = badge_pill(text.clone(), theme);
                pill = match tone {
                    Tone::Neutral => pill,
                    Tone::Accent => pill.border_color(theme.accent).text_color(theme.accent),
                    Tone::Success => pill.border_color(theme.success).text_color(theme.success),
                    Tone::Warning => pill.border_color(theme.warning).text_color(theme.warning),
                    Tone::Danger => pill.border_color(theme.danger).text_color(theme.danger),
                };
                pill.into_any_element()
            }
            UiNode::Kbd { keys } => kbd_shortcut(keys.clone(), theme).into_any_element(),
            UiNode::SelectableRow {
                id,
                label,
                selected,
            } => {
                let rid = id.clone();
                selectable_row(
                    self.namespaced_id(id),
                    *selected,
                    Density::Compact,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch_plugin_event(
                        UiEvent::SelectRow { id: rid.clone() },
                        cx,
                    );
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(label.clone()),
                )
                .into_any_element()
            }
            UiNode::Segmented { id, items, active } => {
                let mut track = segmented_track(theme);
                for item in items {
                    let iid = item.id.clone();
                    track = track.child(
                        segmented_item(
                            self.namespaced_id(&format!("{id}:{}", item.id)),
                            item.label.clone(),
                            None,
                            item.id == *active,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dispatch_plugin_event(
                                UiEvent::Click { id: iid.clone() },
                                cx,
                            );
                        })),
                    );
                }
                track.into_any_element()
            }
            UiNode::Spacer => div().flex_1().min_w_0().into_any_element(),
            UiNode::Divider { vertical } => {
                if *vertical {
                    v_divider(theme).into_any_element()
                } else {
                    h_divider(theme).into_any_element()
                }
            }
            UiNode::EmptyState {
                title,
                subtitle,
                icon,
                action_id,
                action_label,
            } => {
                let icon_name = match icon.as_deref() {
                    Some("git") => IconName::GitBranch,
                    Some("search") => IconName::Search,
                    Some("plan") | Some("list") => IconName::ListChecks,
                    Some("terminal") => IconName::Terminal,
                    Some("folder") => IconName::Folder,
                    _ => IconName::Bot,
                };
                let btn = match (action_id, action_label) {
                    (Some(aid), Some(lbl)) => {
                        let aid_clone = aid.clone();
                        Some(
                            Button::new(self.namespaced_id(&format!("empty-action:{aid}")))
                                .xsmall()
                                .primary()
                                .label(lbl.clone())
                                .tooltip(lbl.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dispatch_plugin_event(
                                        UiEvent::Click {
                                            id: aid_clone.clone(),
                                        },
                                        cx,
                                    );
                                })),
                        )
                    }
                    _ => None,
                };
                div()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(empty_state(
                        icon_name,
                        title.clone(),
                        subtitle.clone(),
                        btn,
                        theme,
                    ))
                    .into_any_element()
            }
            UiNode::StatusBar { left, right } => status_bar(theme)
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .truncate()
                        .child(left.clone()),
                )
                .child(div().flex_none().whitespace_nowrap().child(right.clone()))
                .into_any_element(),
        }
    }
}

impl Render for PluginPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (pm, plugin_rev, ctx_key) = {
            let st = self.studio.read(cx);
            (
                st.plugin_manager.clone(),
                st.plugin_ui_revision,
                (
                    st.project_root.to_string_lossy().into_owned(),
                    st.active_file_path
                        .as_ref()
                        .map(|p| p.to_string_lossy().into_owned()),
                ),
            )
        };
        if plugin_rev != self.synced_plugin_rev || ctx_key != self.last_context_key {
            self.synced_plugin_rev = plugin_rev;
            self.last_context_key = ctx_key.clone();
            let active_ctx = ActiveContext {
                workspace_root: ctx_key.0,
                active_file: ctx_key.1,
                mcp_servers: self.mcp_servers.clone(),
            };
            self.schedule_background_render_with_ctx(pm, active_ctx, cx);
        }

        // Lock-free render: reads cached immutable UiNode snapshot without touching WASM on UI thread.
        let body = if let Some(ref err) = self.last_error {
            empty_state(
                IconName::CircleAlert,
                format!("Plugin Error ({})", self.plugin_id),
                err.clone(),
                None,
                &theme,
            )
            .into_any_element()
        } else if let Some(tree) = self.cached_tree.clone() {
            let mut auto_id_seq = 0usize;
            self.render_ui_node(&tree, true, false, &mut auto_id_seq, &theme, window, cx)
        } else {
            empty_state(
                IconName::Bot,
                format!("Loading {}…", self.plugin_id),
                "Rendering plugin panel off-thread.",
                None,
                &theme,
            )
            .into_any_element()
        };

        div()
            .id(SharedString::from(format!(
                "plugin-panel-{}-{}",
                self.plugin_id, self.panel_id
            )))
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.bg_panel)
            .flex()
            .flex_col()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_theme_contribution_applies_hex_overrides() {
        let contrib = ThemeContribution {
            id: "acp-midnight".into(),
            name: "ACP Midnight".into(),
            base: "orbit".into(),
            bg_base: Some("#0b1020".into()),
            bg_panel: Some("#141b2d".into()),
            bg_tab: None,
            bg_tab_active: Some("#1d2740".into()),
            bg_header: Some("#101728".into()),
            bg_editor: Some("#0d1324".into()),
            accent: Some("#38bdf8".into()),
            accent_hover: Some("#7dd3fc".into()),
            border_active_stack: Some("#38bdf8".into()),
            text_primary: None,
            text_secondary: None,
            border: None,
        };
        let theme = theme_from_contribution(&contrib);
        let expected_accent: Hsla = rgba(0x38bdf8ff).into();
        let expected_accent_hover: Hsla = rgba(0x7dd3fcff).into();
        let expected_base: Hsla = rgba(0x0b1020ff).into();
        let expected_editor: Hsla = rgba(0x0d1324ff).into();
        let expected_header: Hsla = rgba(0x101728ff).into();
        let expected_tab_active: Hsla = rgba(0x1d2740ff).into();
        assert_eq!(theme.accent, expected_accent);
        assert_eq!(theme.accent_hover, expected_accent_hover);
        assert_eq!(theme.border_active_stack, expected_accent);
        assert_eq!(theme.bg_base, expected_base);
        assert_eq!(theme.bg_editor, expected_editor);
        assert_eq!(theme.bg_header, expected_header);
        assert_eq!(theme.bg_tab_active, expected_tab_active);
    }

    #[test]
    fn should_sync_plugin_input_skips_echoes_and_focused_edits() {
        assert!(!should_sync_plugin_input("", None, "", false));
        assert!(!should_sync_plugin_input("abc", Some("abc"), "def", false));
        assert!(!should_sync_plugin_input("abc", None, "abc", false));
        assert!(!should_sync_plugin_input("ab", None, "abc", true));
        assert!(should_sync_plugin_input("preset", None, "", false));
        assert!(should_sync_plugin_input(
            "updated",
            Some("old"),
            "old",
            false
        ));
    }
}
