use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    div, px, rgb, rgba, App, AppContext, ClipboardItem, Context, CursorStyle, Entity, FontWeight,
    Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, Theme as TulTheme, ThemeId};
use tul_plugin_abi::{ActiveContext, McpServerSpec, ThemeContribution, UiEvent, UiNode};
use tul_ui::{
    badge_pill, empty_state, h_divider, kbd_shortcut, panel_toolbar, section, selectable_row,
    status_bar, v_divider, Density, GAP_M, GAP_S, PAD,
};

use crate::studio::state::StudioState;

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
    if let Some(ref c) = contrib.bg_base
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_base = h;
    }
    if let Some(ref c) = contrib.bg_panel
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_panel = h;
    }
    if let Some(ref c) = contrib.bg_tab
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.bg_tab = h;
    }
    if let Some(ref c) = contrib.accent
        && let Some(h) = parse_plugin_hex_color(c)
    {
        theme.accent = h;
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

pub struct PluginPanelView {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    plugin_id: String,
    panel_id: String,
    inputs: HashMap<String, Entity<InputState>>,
    mcp_servers: Vec<McpServerSpec>,
    cached_tree: Option<Arc<UiNode>>,
    synced_plugin_rev: u64,
    last_context_key: (String, Option<String>),
    render_epoch: u64,
    last_error: Option<String>,
}

struct BgPluginResult {
    tree: Result<UiNode, String>,
    clipboard: Option<String>,
    toasts: Vec<(String, String)>,
    open_files: Vec<tul_plugin_abi::OpenFileRequest>,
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
                                tree: Ok(tree),
                                clipboard,
                                toasts,
                                open_files: Vec::new(),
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
                    let mut mgr = pm_bg.lock().ok()?;
                    let inst = mgr.plugins.get_mut(&pid_bg)?;
                    inst.set_active_context(active_ctx);
                    match inst.poll_tick() {
                        Ok(true) => {
                            let tree = inst.render_panel(&panel_bg);
                            let clipboard = inst.take_clipboard();
                            let toasts = inst.drain_toasts();
                            let open_files = inst.drain_open_files();
                            Some(BgPluginResult {
                                tree,
                                clipboard,
                                toasts,
                                open_files,
                            })
                        }
                        Ok(false) => None,
                        Err(err) => Some(BgPluginResult {
                            tree: Err(err),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                        }),
                    }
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
        match out.tree {
            Ok(tree) => {
                self.cached_tree = Some(Arc::new(tree));
                self.last_error = None;
            }
            Err(err) => {
                self.last_error = Some(err);
            }
        }
        self.flush_host_side_effects(out.clipboard, out.toasts, cx);
        self.studio.update(cx, |s, cx| {
            s.sync_plugin_editor_decorations();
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
                    let mut guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(inst) = guard.plugins.get_mut(&pid) {
                        inst.set_active_context(active_ctx);
                        let tree = inst.render_panel(&panel);
                        let clipboard = inst.take_clipboard();
                        let toasts = inst.drain_toasts();
                        let open_files = inst.drain_open_files();
                        BgPluginResult {
                            tree,
                            clipboard,
                            toasts,
                            open_files,
                        }
                    } else {
                        BgPluginResult {
                            tree: Err(format!("Plugin `{pid}` is not loaded")),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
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
        if let Some((_, msg)) = toasts.into_iter().last() {
            self.studio.update(cx, |s, cx| {
                s.status_text = msg;
                cx.notify();
            });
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
            let out = cx
                .background_executor()
                .spawn(async move {
                    let mut mgr = pm.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(inst) = mgr.plugins.get_mut(&pid) {
                        inst.set_active_context(active_ctx);
                        let event_res = inst.dispatch_event(&event);
                        let tree = match event_res {
                            Ok(_) => inst.render_panel(&panel),
                            Err(err) => Err(err),
                        };
                        let clipboard = inst.take_clipboard();
                        let toasts = inst.drain_toasts();
                        let open_files = inst.drain_open_files();
                        BgPluginResult {
                            tree,
                            clipboard,
                            toasts,
                            open_files,
                        }
                    } else {
                        BgPluginResult {
                            tree: Err(format!("Plugin `{pid}` is not loaded")),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                        }
                    }
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if epoch >= this.render_epoch {
                    this.apply_bg_result(out, cx);
                }
            });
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
        cx.subscribe_in(&input, window, move |this: &mut Self, state, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::Change => {
                    let val = state.read(cx).value().to_string();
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
                    state.update(cx, |s, cx| s.set_value("", window, cx));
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
                    el = el.child(self.render_ui_node(child, false, theme, window, cx));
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
                if justify.as_deref() == Some("between") {
                    el = el.w_full().justify_between();
                } else {
                    el = el.flex_wrap();
                }
                for child in children {
                    el = el.child(self.render_ui_node(child, false, theme, window, cx));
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
                    el = el.child(self.render_ui_node(child, false, theme, window, cx));
                }
                el.into_any_element()
            }
            UiNode::Toolbar { children } => {
                let mut el = panel_toolbar(theme).w_full().min_w_0();
                for child in children {
                    el = el.child(self.render_ui_node(child, false, theme, window, cx));
                }
                el.into_any_element()
            }
            UiNode::Section { title, children } => {
                let mut body = div().w_full().min_w_0().flex().flex_col().gap(px(GAP_S));
                for child in children {
                    body = body.child(self.render_ui_node(child, false, theme, window, cx));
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
                    .w_full()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(if *muted {
                        theme.text_secondary
                    } else {
                        theme.text_primary
                    })
                    .child(text.clone());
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
                let cb_id = id.clone().unwrap_or_else(|| "code".to_string());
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
                        let copy_id = id.clone().unwrap_or_else(|| "copy-code".to_string());
                        let code_text = code.clone();
                        header = header.child(
                            Button::new(self.namespaced_id(&copy_id))
                                .xsmall()
                                .ghost()
                                .label("Copy")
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
                    Some("user") => (theme.bg_tab, theme.accent),
                    Some("assistant") => (theme.bg_panel, theme.border),
                    Some("accent") => (theme.bg_tab, theme.accent),
                    Some("warning") => (theme.bg_tab, rgb(0xf59e0b).into()),
                    Some("error") => (theme.bg_tab, rgb(0xef4444).into()),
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
                    card = card.child(self.render_ui_node(child, false, theme, window, cx));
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
                        box_el = box_el.child(self.render_ui_node(child, false, theme, window, cx));
                    }
                }
                box_el.into_any_element()
            }
            UiNode::Button {
                id,
                label,
                primary,
                disabled,
            } => {
                let bid = id.clone();
                let btn = Button::new(self.namespaced_id(id))
                    .xsmall()
                    .min_w(px(22.0))
                    .label(label.clone());
                let btn = if *primary { btn.primary() } else { btn.ghost() };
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
                placeholder,
                submit_label,
                ..
            } => {
                let input_state = self.ensure_input(id, placeholder, window, cx);
                let input_id = id.clone();
                let mut row = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .p(px(8.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.bg_tab)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S))
                    .child(div().flex_1().min_w_0().child(Input::new(&input_state).small()));
                if let Some(lbl) = submit_label
                    && !lbl.is_empty()
                {
                    let st_for_submit = input_state.clone();
                    row = row.child(
                        Button::new(self.namespaced_id(&format!("{id}-submit")))
                            .small()
                            .primary()
                            .label(lbl.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let val = st_for_submit.read(cx).value().to_string();
                                st_for_submit.update(cx, |s, cx| s.set_value("", window, cx));
                                this.dispatch_plugin_event(
                                    UiEvent::InputSubmit {
                                        id: input_id.clone(),
                                        value: val,
                                    },
                                    cx,
                                );
                            })),
                    );
                }
                row.into_any_element()
            }
            UiNode::Badge { text } => badge_pill(text.clone(), theme).into_any_element(),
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
                action_id,
                action_label,
            } => {
                let btn = match (action_id, action_label) {
                    (Some(aid), Some(lbl)) => {
                        let aid_clone = aid.clone();
                        Some(
                            Button::new(self.namespaced_id(&format!("empty-action:{aid}")))
                                .xsmall()
                                .primary()
                                .label(lbl.clone())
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
                        IconName::Bot,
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
            self.render_ui_node(&tree, true, &theme, window, cx)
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
            bg_panel: None,
            bg_tab: None,
            accent: Some("#38bdf8".into()),
            text_primary: None,
            text_secondary: None,
            border: None,
        };
        let theme = theme_from_contribution(&contrib);
        let expected_accent: Hsla = rgba(0x38bdf8ff).into();
        let expected_base: Hsla = rgba(0x0b1020ff).into();
        assert_eq!(theme.accent, expected_accent);
        assert_eq!(theme.bg_base, expected_base);
    }
}
