use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    div, px, rgba, Anchor, App, AppContext, ClipboardItem, Context, CursorStyle, Entity,
    Focusable as _, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, Theme as TulTheme, ThemeId};
use tul_plugin_abi::{ActiveContext, McpServerSpec, ThemeContribution, Tone, UiEvent, UiNode};
use tul_ui::{
    badge_pill, empty_state, h_divider, kbd_shortcut, panel_toolbar, section, segmented_item,
    segmented_track, selectable_row, status_bar, v_divider, Density, GAP_M, GAP_S, PAD,
};

use crate::studio::panels::font_picker::{new_font_picker_state, render_font_picker, FontPickerItem};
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
        theme.bg_console = if base_id.is_light() && panel_overridden {
            theme.bg_panel
        } else {
            theme.bg_editor
        };
    } else if base_overridden {
        theme.bg_editor = theme.bg_base;
        theme.bg_console = if base_id.is_light() && panel_overridden {
            theme.bg_panel
        } else {
            theme.bg_editor
        };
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
        theme.text_editor = h;
        theme.text_header_active = h;
        theme.text_console = h;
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
    macro_rules! apply_color {
        ($field:ident) => {
            if let Some(ref c) = contrib.$field
                && let Some(h) = parse_plugin_hex_color(c)
            {
                theme.$field = h;
            }
        };
    }
    apply_color!(bg_header_active);
    apply_color!(bg_hover);
    apply_color!(bg_elevated);
    apply_color!(text_muted);
    apply_color!(text_header_active);
    apply_color!(text_editor);
    apply_color!(bg_console);
    apply_color!(text_console);
    apply_color!(success);
    apply_color!(warning);
    apply_color!(danger);
    apply_color!(info);
    apply_color!(drop_zone);
    apply_color!(close_hover);
    apply_color!(splitter_grip);

    if let Some(ref lay) = contrib.layout {
        if let Some(v) = lay.tab_height
            && v.is_finite()
        {
            theme.tab_height = v.clamp(20.0, 72.0);
        }
        if let Some(v) = lay.splitter_size
            && v.is_finite()
        {
            theme.splitter_size = v.clamp(1.0, 20.0);
        }
        if let Some(v) = lay.radius_panel
            && v.is_finite()
        {
            theme.radius_panel = v.clamp(0.0, 32.0);
        }
        if let Some(v) = lay.radius_inner
            && v.is_finite()
        {
            theme.radius_inner = v.clamp(0.0, 28.0);
        }
        if let Some(v) = lay.stack_border_width
            && v.is_finite()
        {
            theme.stack_border_width = v.clamp(0.0, 6.0);
        }
        if let Some(v) = lay.tab_gap
            && v.is_finite()
        {
            theme.tab_gap = v.clamp(0.0, 24.0);
        }
        if let Some(v) = lay.tab_pill_rounded {
            theme.tab_pill_rounded = v;
        }
        if let Some(v) = lay.tab_show_active_bar {
            theme.tab_show_active_bar = v;
        }
        if let Some(v) = lay.header_highlight_active {
            theme.header_highlight_active = v;
        }
        if let Some(ref fam) = lay.font_family
            && !fam.trim().is_empty()
        {
            theme.font_family = fam.trim().to_string().into();
        }
        if let Some(ref fam) = lay.mono_font_family
            && !fam.trim().is_empty()
        {
            theme.mono_font_family = fam.trim().to_string().into();
        }
    }
    if let Some(ref ed) = contrib.editor {
        macro_rules! apply_ed {
            ($field:ident) => {
                if let Some(ref c) = ed.$field
                    && let Some(h) = parse_plugin_hex_color(c)
                {
                    theme.editor_chrome.$field = h;
                }
            };
        }
        apply_ed!(gutter_bg);
        apply_ed!(gutter_fg);
        apply_ed!(gutter_active_fg);
        apply_ed!(active_line_bg);
        apply_ed!(selection_bg);
        apply_ed!(cursor);
        apply_ed!(matching_bracket_bg);
        apply_ed!(indent_guide);
        apply_ed!(inlay_hint_fg);
        apply_ed!(blame_fg);
        apply_ed!(diff_added_bg);
        apply_ed!(diff_removed_bg);
        apply_ed!(diff_modified_bg);
        apply_ed!(diag_error);
        apply_ed!(diag_warning);
        apply_ed!(diag_info);
        apply_ed!(diag_hint);
    }
    if let Some(ref syn) = contrib.syntax {
        macro_rules! apply_syn {
            ($field:ident) => {
                if let Some(ref c) = syn.$field
                    && let Some(h) = parse_plugin_hex_color(c)
                {
                    theme.syntax.$field = h;
                }
            };
        }
        apply_syn!(comment);
        apply_syn!(comment_doc);
        apply_syn!(keyword);
        apply_syn!(string);
        apply_syn!(string_escape);
        apply_syn!(number);
        apply_syn!(boolean);
        apply_syn!(constant);
        apply_syn!(function);
        apply_syn!(method);
        apply_syn!(type_name);
        apply_syn!(type_builtin);
        apply_syn!(variable);
        apply_syn!(parameter);
        apply_syn!(property);
        apply_syn!(field);
        apply_syn!(operator);
        apply_syn!(punctuation);
        apply_syn!(attribute);
        apply_syn!(macro_name);
        apply_syn!(tag);
        apply_syn!(namespace);
        apply_syn!(lifetime);
    }
    theme
}

fn hsla_to_hex_rgba(color: gpui_kit::Hsla) -> String {
    let r: gpui_kit::Rgba = color.into();
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        to_u8(r.r),
        to_u8(r.g),
        to_u8(r.b),
        to_u8(r.a)
    )
}

fn hsla_to_hex_compact(color: Hsla) -> String {
    let r: gpui_kit::Rgba = color.into();
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (rb, gb, bb, ab) = (to_u8(r.r), to_u8(r.g), to_u8(r.b), to_u8(r.a));
    if ab == 255 {
        format!("#{rb:02x}{gb:02x}{bb:02x}")
    } else {
        format!("#{rb:02x}{gb:02x}{bb:02x}{ab:02x}")
    }
}

/// Build a GPUI Kit `HighlightTheme` from a `tul_gpui::Theme` so Tree-sitter syntax
/// highlighting and editor chrome colors track both built-in and plugin/preview themes.
pub fn build_highlight_theme_from_tul_theme(
    theme: &TulTheme,
    highlight_active_line: bool,
    tag_name: &str,
) -> gpui_kit::component::highlighter::HighlightTheme {
    use gpui_kit::component::highlighter::{HighlightTheme, SyntaxColors};
    use gpui_kit::component::ThemeMode;

    let is_light = kit_theme_id_for_tul_theme(theme).is_light();
    let mut hl = if is_light {
        (*HighlightTheme::default_light()).clone()
    } else {
        (*HighlightTheme::default_dark()).clone()
    };
    hl.name = format!("tul:{tag_name}");
    hl.appearance = if is_light {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    hl.style.editor_background = Some(theme.bg_editor);
    hl.style.editor_foreground = Some(theme.text_editor);
    hl.style.editor_active_line = Some(if highlight_active_line {
        theme.editor_chrome.active_line_bg
    } else {
        gpui_kit::rgba(0x00000000).into()
    });
    hl.style.editor_line_number = Some(theme.editor_chrome.gutter_fg);
    hl.style.editor_active_line_number = Some(theme.editor_chrome.gutter_active_fg);
    hl.style.editor_gutter_background = Some(theme.editor_chrome.gutter_bg);
    hl.style.editor_invisible = Some(theme.editor_chrome.indent_guide);

    let s = &theme.syntax;
    let tok = |c: gpui_kit::Hsla| serde_json::json!({ "color": hsla_to_hex_rgba(c) });
    let syn_json = serde_json::json!({
        "attribute": tok(s.attribute),
        "boolean": tok(s.boolean),
        "comment": tok(s.comment),
        "comment_doc": tok(s.comment_doc),
        "constant": tok(s.constant),
        "constructor": tok(s.type_name),
        "embedded": tok(s.string_escape),
        "enum": tok(s.type_name),
        "function": tok(s.function),
        "hint": tok(theme.editor_chrome.diag_hint),
        "keyword": tok(s.keyword),
        "label": tok(s.lifetime),
        "link_text": tok(theme.accent),
        "link_uri": tok(theme.info),
        "number": tok(s.number),
        "operator": tok(s.operator),
        "preproc": tok(s.macro_name),
        "property": tok(s.property),
        "punctuation": tok(s.punctuation),
        "punctuation.bracket": tok(s.punctuation),
        "punctuation.delimiter": tok(s.punctuation),
        "punctuation.list_marker": tok(s.operator),
        "punctuation.special": tok(s.macro_name),
        "string": tok(s.string),
        "string.escape": tok(s.string_escape),
        "string.regex": tok(s.string_escape),
        "string.special": tok(s.string_escape),
        "string.special.symbol": tok(s.constant),
        "tag": tok(s.tag),
        "title": tok(s.function),
        "type": tok(s.type_name),
        "variable": tok(s.variable),
        "variable.special": tok(s.parameter),
        "variant": tok(s.constant),
    });
    if let Ok(parsed) = serde_json::from_value::<SyntaxColors>(syn_json) {
        hl.style.syntax = parsed;
    }
    hl
}

pub fn sync_kit_theme_from_tul_theme(
    theme: &TulTheme,
    tag_name: &str,
    editor_font_family: Option<&str>,
    editor_font_size: Option<f32>,
    highlight_active_line: bool,
    cx: &mut gpui_kit::App,
) {
    let available = tul_gpui::cached_installed_fonts(cx);
    let ui_font = tul_gpui::resolve_ui_font(theme.font_family.as_ref(), available);
    let mono_font = crate::studio::settings::StudioSettings::resolve_installed_editor_font(
        editor_font_family,
        theme.mono_font_family.as_ref(),
        available,
    );

    let kit_id = kit_theme_id_for_tul_theme(theme);
    tul_ui::sync_kit_theme(kit_id, cx);
    let hl = build_highlight_theme_from_tul_theme(theme, highlight_active_line, tag_name);
    let kit = gpui_kit::component::Theme::global_mut(cx);
    kit.colors.caret = theme.editor_chrome.cursor;
    kit.colors.selection = theme.editor_chrome.selection_bg;
    kit.font_family = ui_font.into();
    kit.mono_font_family = mono_font.into();
    if let Some(sz) = editor_font_size {
        kit.mono_font_size = px(sz.clamp(10.0, 24.0));
    }
    kit.highlight_theme = Arc::new(hl);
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
    textareas: HashMap<String, Entity<TextareaState>>,
    input_clear_on_submit: Rc<RefCell<HashMap<String, bool>>>,
    textarea_submit_on_enter: Rc<RefCell<HashMap<String, bool>>>,
    textarea_rows_bounds: HashMap<String, (usize, usize)>,
    last_synced_input_values: HashMap<String, String>,
    color_pickers: HashMap<String, Entity<ColorPickerState>>,
    last_synced_colors: HashMap<String, String>,
    font_pickers: HashMap<String, Entity<SelectState<SearchableVec<FontPickerItem>>>>,
    last_synced_fonts: HashMap<String, String>,
    sliders: HashMap<String, Entity<SliderState>>,
    last_synced_sliders: HashMap<String, f32>,
    mcp_servers: Vec<McpServerSpec>,
    cached_tree: Option<Arc<UiNode>>,
    synced_plugin_rev: u64,
    last_context_key: (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ),
    render_epoch: u64,
    last_error: Option<String>,
}

struct BgPluginResult {
    tree: Option<Result<UiNode, String>>,
    clipboard: Option<String>,
    toasts: Vec<(String, String)>,
    open_files: Vec<tul_plugin_abi::OpenFileRequest>,
    decorations: Option<HashMap<String, Vec<tul_plugin_abi::EditorDecoration>>>,
    theme_preview: Option<Option<ThemeContribution>>,
    snapshot_request: Option<bool>,
    agent_handoff: Option<tul_plugin_abi::AgentHandoffRequest>,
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
            let ctx = st.snapshot_active_context(cx, mcp_servers.clone());
            let key = (
                ctx.workspace_root.clone(),
                ctx.active_file.clone(),
                ctx.active_theme.clone(),
                ctx.latest_layout_snapshot.clone(),
                ctx.latest_screenshot.clone(),
            );
            (st.plugin_manager.clone(), st.plugin_ui_revision, ctx, key)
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
                                theme_preview: None,
                                snapshot_request: None,
                                agent_handoff: None,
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
                                let theme_preview = inst.take_theme_preview();
                                let snapshot_request = inst.take_snapshot_request();
                                let agent_handoff = inst.take_agent_handoff();
                                Some((
                                    Some(tree),
                                    clipboard,
                                    toasts,
                                    open_files,
                                    theme_preview,
                                    snapshot_request,
                                    agent_handoff,
                                    true,
                                ))
                            }
                            Ok(false) => {
                                let tp = inst.take_theme_preview();
                                let sr = inst.take_snapshot_request();
                                let ah = inst.take_agent_handoff();
                                if tp.is_some() || sr.is_some() || ah.is_some() {
                                    Some((None, None, Vec::new(), Vec::new(), tp, sr, ah, false))
                                } else {
                                    None
                                }
                            }
                            Err(err) => Some((
                                Some(Err(err)),
                                None,
                                Vec::new(),
                                Vec::new(),
                                None,
                                None,
                                None,
                                false,
                            )),
                        }
                    }?;
                    let decorations = if out.7 {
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
                        theme_preview: out.4,
                        snapshot_request: out.5,
                        agent_handoff: out.6,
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
            textareas: HashMap::new(),
            input_clear_on_submit: Rc::new(RefCell::new(HashMap::new())),
            textarea_submit_on_enter: Rc::new(RefCell::new(HashMap::new())),
            textarea_rows_bounds: HashMap::new(),
            last_synced_input_values: HashMap::new(),
            color_pickers: HashMap::new(),
            last_synced_colors: HashMap::new(),
            font_pickers: HashMap::new(),
            last_synced_fonts: HashMap::new(),
            sliders: HashMap::new(),
            last_synced_sliders: HashMap::new(),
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
        st.snapshot_active_context(cx, self.mcp_servers.clone())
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
        if out.decorations.is_some()
            || has_open_files
            || out.theme_preview.is_some()
            || out.snapshot_request.is_some()
            || out.agent_handoff.is_some()
        {
            self.studio.update(cx, |s, cx| {
                if let Some(preview) = out.theme_preview {
                    s.set_preview_plugin_theme(preview, cx);
                }
                if let Some(decs) = out.decorations {
                    s.plugin_editor_decorations = decs;
                }
                if let Some(include_shot) = out.snapshot_request {
                    s.capture_feedback_snapshot(include_shot, None, cx);
                }
                if let Some(handoff) = out.agent_handoff {
                    s.handle_plugin_agent_handoff(handoff, cx);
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
                        let (
                            tree,
                            clipboard,
                            toasts,
                            open_files,
                            theme_preview,
                            snapshot_request,
                            agent_handoff,
                        ) = {
                            let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inst.set_active_context(active_ctx);
                            (
                                inst.render_panel(&panel),
                                inst.take_clipboard(),
                                inst.drain_toasts(),
                                inst.drain_open_files(),
                                inst.take_theme_preview(),
                                inst.take_snapshot_request(),
                                inst.take_agent_handoff(),
                            )
                        };
                        let decorations = pm.try_lock().ok().map(|g| g.all_editor_decorations());
                        BgPluginResult {
                            tree: Some(tree),
                            clipboard,
                            toasts,
                            open_files,
                            decorations,
                            theme_preview,
                            snapshot_request,
                            agent_handoff,
                        }
                    } else {
                        BgPluginResult {
                            tree: Some(Err(format!("Plugin `{pid}` is not loaded"))),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                            decorations: None,
                            theme_preview: None,
                            snapshot_request: None,
                            agent_handoff: None,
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
                        let (
                            tree,
                            want_decorations,
                            clipboard,
                            toasts,
                            open_files,
                            theme_preview,
                            snapshot_request,
                            agent_handoff,
                        ) = {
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
                                inst.take_theme_preview(),
                                inst.take_snapshot_request(),
                                inst.take_agent_handoff(),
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
                            && theme_preview.is_none()
                            && snapshot_request.is_none()
                            && agent_handoff.is_none()
                        {
                            None
                        } else {
                            Some(BgPluginResult {
                                tree,
                                clipboard,
                                toasts,
                                open_files,
                                decorations,
                                theme_preview,
                                snapshot_request,
                                agent_handoff,
                            })
                        }
                    } else {
                        Some(BgPluginResult {
                            tree: Some(Err(format!("Plugin `{pid}` is not loaded"))),
                            clipboard: None,
                            toasts: Vec::new(),
                            open_files: Vec::new(),
                            decorations: None,
                            theme_preview: None,
                            snapshot_request: None,
                            agent_handoff: None,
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

    #[allow(clippy::too_many_arguments)]
    fn ensure_textarea(
        &mut self,
        id: &str,
        placeholder: &str,
        min_rows: usize,
        max_rows: usize,
        submit_on_enter: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        if let Some(existing) = self.textareas.get(id) {
            return existing.clone();
        }
        let ph = placeholder.to_string();
        let ta = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(ph)
                .soft_wrap(true)
                .auto_grow(min_rows, max_rows)
                .submit_on_enter(submit_on_enter)
        });
        let ta_id = id.to_string();
        let clear_map = self.input_clear_on_submit.clone();
        let submit_map = self.textarea_submit_on_enter.clone();
        cx.subscribe_in(
            &ta,
            window,
            move |this: &mut Self, state, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let val = state.read(cx).value().to_string();
                    this.last_synced_input_values
                        .insert(ta_id.clone(), val.clone());
                    this.dispatch_plugin_event(
                        UiEvent::InputChange {
                            id: ta_id.clone(),
                            value: val,
                        },
                        cx,
                    );
                }
                InputEvent::PressEnter { secondary, shift } => {
                    // gpui-base always emits PressEnter even when inserting a newline,
                    // so gate submission explicitly by (submit_on_enter, secondary, shift).
                    let soe = submit_map.borrow().get(&ta_id).copied().unwrap_or(true);
                    if !should_submit_textarea_enter(soe, *secondary, *shift) {
                        return;
                    }
                    let val = state.read(cx).value().to_string();
                    let should_clear = clear_map.borrow().get(&ta_id).copied().unwrap_or(false);
                    if should_clear {
                        state.update(cx, |s, cx| s.set_value("", window, cx));
                        this.last_synced_input_values
                            .insert(ta_id.clone(), String::new());
                    }
                    this.dispatch_plugin_event(
                        UiEvent::InputSubmit {
                            id: ta_id.clone(),
                            value: val,
                        },
                        cx,
                    );
                }
                _ => {}
            },
        )
        .detach();
        self.textarea_rows_bounds
            .insert(id.to_string(), (min_rows, max_rows));
        self.textareas.insert(id.to_string(), ta.clone());
        ta
    }

    fn ensure_color_picker(
        &mut self,
        id: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ColorPickerState> {
        if let Some(existing) = self.color_pickers.get(id) {
            return existing.clone();
        }
        let parsed = parse_plugin_hex_color(value);
        let picker = cx.new(|cx| {
            let st = ColorPickerState::new(window, cx);
            if let Some(c) = parsed {
                st.default_value(c)
            } else {
                st
            }
        });
        let picker_id = id.to_string();
        cx.subscribe(&picker, move |this: &mut Self, _, ev: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(color)) = ev {
                let hex = hsla_to_hex_compact(*color);
                if this.last_synced_colors.get(&picker_id).map(String::as_str)
                    == Some(hex.as_str())
                {
                    return;
                }
                this.last_synced_colors
                    .insert(picker_id.clone(), hex.clone());
                this.dispatch_plugin_event(
                    UiEvent::InputChange {
                        id: picker_id.clone(),
                        value: hex,
                    },
                    cx,
                );
            }
        })
        .detach();
        if let Some(c) = parsed {
            self.last_synced_colors
                .insert(id.to_string(), hsla_to_hex_compact(c));
        }
        self.color_pickers.insert(id.to_string(), picker.clone());
        picker
    }

    fn ensure_font_picker(
        &mut self,
        id: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState<SearchableVec<FontPickerItem>>> {
        if let Some(existing) = self.font_pickers.get(id) {
            return existing.clone();
        }
        let installed = tul_gpui::cached_installed_fonts(cx);
        let initial = (!value.trim().is_empty()).then_some(value.trim());
        let picker = new_font_picker_state(installed, initial, None, window, cx);
        let picker_id = id.to_string();
        cx.subscribe(
            &picker,
            move |this: &mut Self, _, ev: &SelectEvent<SearchableVec<FontPickerItem>>, cx| {
                if let SelectEvent::Confirm(Some(font)) = ev {
                    if this.last_synced_fonts.get(&picker_id).map(String::as_str)
                        == Some(font.as_str())
                    {
                        return;
                    }
                    this.last_synced_fonts
                        .insert(picker_id.clone(), font.clone());
                    this.dispatch_plugin_event(
                        UiEvent::InputChange {
                            id: picker_id.clone(),
                            value: font.clone(),
                        },
                        cx,
                    );
                }
            },
        )
        .detach();
        self.last_synced_fonts
            .insert(id.to_string(), value.trim().to_string());
        self.font_pickers.insert(id.to_string(), picker.clone());
        picker
    }

    fn ensure_slider(
        &mut self,
        id: &str,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        cx: &mut Context<Self>,
    ) -> Entity<SliderState> {
        if let Some(existing) = self.sliders.get(id) {
            return existing.clone();
        }
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min)
                .max(max)
                .step(step)
                .default_value(value.clamp(min, max))
        });
        let slider_id = id.to_string();
        cx.subscribe(&slider, move |this: &mut Self, _, ev: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = ev {
                let v = val.start();
                if this
                    .last_synced_sliders
                    .get(&slider_id)
                    .is_some_and(|prev| (*prev - v).abs() < 0.001)
                {
                    return;
                }
                this.last_synced_sliders.insert(slider_id.clone(), v);
                let formatted = if step >= 1.0 {
                    format!("{}", v.round() as i32)
                } else {
                    format!("{v:.1}")
                };
                this.dispatch_plugin_event(
                    UiEvent::InputChange {
                        id: slider_id.clone(),
                        value: formatted,
                    },
                    cx,
                );
            }
        })
        .detach();
        self.last_synced_sliders
            .insert(id.to_string(), value.clamp(min, max));
        self.sliders.insert(id.to_string(), slider.clone());
        slider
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
            UiNode::Markdown { id, content } => {
                let studio_link = self.studio.clone();
                let workspace_root = self.studio.read(cx).project_root.clone();
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(
                        TextView::markdown(self.namespaced_id(id), content.clone())
                            .selectable(true)
                            .on_link_click(move |href, _, _window, cx| {
                                match crate::studio::markdown::resolve_plugin_markdown_link(
                                    href.as_ref(),
                                    &workspace_root,
                                ) {
                                    crate::studio::markdown::PluginLinkTarget::LocalFile {
                                        path,
                                        line,
                                        col,
                                    } => {
                                        if path.is_file() {
                                            studio_link.update(cx, |s, cx| {
                                                s.open_file_in_workspace(
                                                    path,
                                                    line.map(|l| {
                                                        (
                                                            l.saturating_sub(1),
                                                            col.map(|c| c.saturating_sub(1))
                                                                .unwrap_or(0),
                                                        )
                                                    }),
                                                    cx,
                                                );
                                            });
                                        } else {
                                            let msg = format!("File not found: {}", path.display());
                                            studio_link.update(cx, |s, cx| {
                                                s.status_text = msg;
                                                s.notify_chrome(cx);
                                            });
                                        }
                                    }
                                    crate::studio::markdown::PluginLinkTarget::ExternalUrl(url) => {
                                        cx.open_url(&url);
                                    }
                                    crate::studio::markdown::PluginLinkTarget::Blocked(reason) => {
                                        studio_link.update(cx, |s, cx| {
                                            s.status_text = reason;
                                            s.notify_chrome(cx);
                                        });
                                    }
                                }
                            }),
                    )
                    .into_any_element()
            }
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
            UiNode::TextArea {
                id,
                value,
                placeholder,
                submit_label,
                style,
                clear_on_submit,
                min_rows,
                max_rows,
                submit_on_enter,
            } => {
                let min_r = min_rows.unwrap_or(1).clamp(1, 12) as usize;
                let max_r = max_rows.unwrap_or(6).clamp(min_r as u32, 20) as usize;
                let is_composer = style.as_deref() == Some("composer")
                    || (style.is_none() && submit_label.is_some());
                let should_clear = clear_on_submit.unwrap_or(is_composer);
                let should_submit_enter = submit_on_enter.unwrap_or(is_composer || should_clear);

                let ta_state = self.ensure_textarea(
                    id,
                    placeholder,
                    min_r,
                    max_r,
                    should_submit_enter,
                    window,
                    cx,
                );
                self.input_clear_on_submit
                    .borrow_mut()
                    .insert(id.clone(), should_clear);
                let prev_soe = self
                    .textarea_submit_on_enter
                    .borrow_mut()
                    .insert(id.clone(), should_submit_enter);
                if prev_soe != Some(should_submit_enter) {
                    ta_state.update(cx, |s, cx| s.set_submit_on_enter(should_submit_enter, cx));
                }
                if self.textarea_rows_bounds.get(id).copied() != Some((min_r, max_r)) {
                    ta_state.update(cx, |s, cx| s.set_auto_grow(min_r, max_r, cx));
                    self.textarea_rows_bounds.insert(id.clone(), (min_r, max_r));
                }

                let (current_value, is_focused) = {
                    let st = ta_state.read(cx);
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
                    ta_state.update(cx, |s, cx| s.set_value(synced.clone(), window, cx));
                    self.last_synced_input_values.insert(id.clone(), synced);
                } else if current_value == *value {
                    self.last_synced_input_values
                        .insert(id.clone(), value.clone());
                }

                let ta_id = id.clone();
                let mut row = if is_composer {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .p(px(8.0))
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.bg_tab)
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Textarea::new(&ta_state).small()),
                        )
                } else if in_row {
                    div()
                        .flex_1()
                        .min_w(px(120.0))
                        .max_w_full()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Textarea::new(&ta_state).xsmall()),
                        )
                } else {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(GAP_S))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Textarea::new(&ta_state).xsmall()),
                        )
                };
                if let Some(lbl) = submit_label
                    && !lbl.is_empty()
                {
                    let st_for_submit = ta_state.clone();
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
                                .insert(ta_id.clone(), String::new());
                        }
                        this.dispatch_plugin_event(
                            UiEvent::InputSubmit {
                                id: ta_id.clone(),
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
            UiNode::ColorPicker {
                id,
                value,
                label,
                tooltip,
            } => {
                let picker = self.ensure_color_picker(id, value, window, cx);
                let is_open = picker.read(cx).is_open();
                if !is_open
                    && let Some(parsed) = parse_plugin_hex_color(value)
                {
                    let norm = hsla_to_hex_compact(parsed);
                    if self.last_synced_colors.get(id).map(String::as_str) != Some(norm.as_str()) {
                        picker.update(cx, |s, cx| s.set_value(parsed, window, cx));
                        self.last_synced_colors.insert(id.clone(), norm);
                    }
                }
                let a11y = label
                    .clone()
                    .or_else(|| tooltip.clone())
                    .unwrap_or_else(|| id.clone());
                let mut el = ColorPicker::new(&picker)
                    .small()
                    .anchor(Anchor::TopRight)
                    .accessibility_label(a11y);
                if let Some(lbl) = label {
                    el = el.label(lbl.clone());
                }
                div().flex_none().child(el).into_any_element()
            }
            UiNode::FontPicker {
                id,
                value,
                label,
                placeholder,
                tooltip,
            } => {
                let picker = self.ensure_font_picker(id, value, window, cx);
                let trimmed = value.trim().to_string();
                if self.last_synced_fonts.get(id).map(String::as_str) != Some(trimmed.as_str()) {
                    if picker.read(cx).selected_value().map(String::as_str)
                        != Some(trimmed.as_str())
                    {
                        picker.update(cx, |sel, cx| sel.set_selected_value(&trimmed, window, cx));
                    }
                    self.last_synced_fonts.insert(id.clone(), trimmed);
                }
                let a11y = label
                    .clone()
                    .or_else(|| tooltip.clone())
                    .unwrap_or_else(|| id.clone());
                let ph = placeholder
                    .clone()
                    .unwrap_or_else(|| "Select font…".to_string());
                let el = render_font_picker(self.namespaced_id(id), &picker, ph)
                    .accessibility_label(a11y);
                if let Some(lbl) = label {
                    div()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child(lbl.clone()),
                        )
                        .child(div().w_full().min_w_0().child(el))
                        .into_any_element()
                } else {
                    div().flex_none().w_full().min_w_0().child(el).into_any_element()
                }
            }
            UiNode::Switch {
                id,
                label,
                checked,
                tooltip,
            } => {
                let sid = id.clone();
                let tip = tooltip.clone().unwrap_or_else(|| label.clone());
                div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(GAP_S))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(theme.text_primary)
                            .child(label.clone()),
                    )
                    .child(
                        div().flex_none().child(
                            Switch::new(self.namespaced_id(id))
                                .checked(*checked)
                                .label(if *checked { "On" } else { "Off" })
                                .tooltip(tip)
                                .on_click(cx.listener(move |this, next, _, cx| {
                                    this.dispatch_plugin_event(
                                        UiEvent::InputChange {
                                            id: sid.clone(),
                                            value: if *next { "true" } else { "false" }.to_string(),
                                        },
                                        cx,
                                    );
                                })),
                        ),
                    )
                    .into_any_element()
            }
            UiNode::Slider {
                id,
                value,
                min,
                max,
                step,
                label,
                unit,
            } => {
                let eff_step = step.unwrap_or(1.0).max(0.05);
                let eff_max = if *max > *min { *max } else { *min + 1.0 };
                let clamped = value.clamp(*min, eff_max);
                let slider = self.ensure_slider(id, clamped, *min, eff_max, eff_step, cx);
                if self
                    .last_synced_sliders
                    .get(id)
                    .is_none_or(|prev| (*prev - clamped).abs() > 0.001)
                {
                    slider.update(cx, |s, cx| s.set_value(clamped, window, cx));
                    self.last_synced_sliders.insert(id.clone(), clamped);
                }
                let val_text = if eff_step >= 1.0 {
                    format!("{}{}", clamped.round() as i32, unit.as_deref().unwrap_or(""))
                } else {
                    format!("{clamped:.1}{}", unit.as_deref().unwrap_or(""))
                };
                let mut col = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0));
                if let Some(lbl) = label {
                    col = col.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(GAP_S))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_primary)
                                    .child(lbl.clone()),
                            )
                            .child(badge_pill(val_text, theme)),
                    );
                }
                col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .child(Slider::new(&slider).horizontal()),
                )
                .into_any_element()
            }
        }
    }
}

impl Render for PluginPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (pm, plugin_rev, active_ctx, ctx_key) = {
            let st = self.studio.read(cx);
            let ctx = st.snapshot_active_context(cx, self.mcp_servers.clone());
            let key = (
                ctx.workspace_root.clone(),
                ctx.active_file.clone(),
                ctx.active_theme.clone(),
                ctx.latest_layout_snapshot.clone(),
                ctx.latest_screenshot.clone(),
            );
            (st.plugin_manager.clone(), st.plugin_ui_revision, ctx, key)
        };
        let is_enabled = {
            let st = self.studio.read(cx);
            st.plugin_manager
                .try_lock()
                .map(|g| g.is_plugin_enabled(&self.plugin_id))
                .unwrap_or(true)
        };
        if is_enabled && (plugin_rev != self.synced_plugin_rev || ctx_key != self.last_context_key) {
            self.synced_plugin_rev = plugin_rev;
            self.last_context_key = ctx_key;
            self.schedule_background_render_with_ctx(pm, active_ctx, cx);
        }

        // Lock-free render: reads cached immutable UiNode snapshot without touching WASM on UI thread.
        let body = if !is_enabled {
            let st_enable = self.studio.clone();
            let pid_enable = self.plugin_id.clone();
            empty_state(
                IconName::Blocks,
                format!("Plugin Disabled ({})", self.plugin_id),
                "This plugin is currently disabled in Settings.",
                Some(
                    Button::new(SharedString::from(format!(
                        "plugin-panel-enable-{}",
                        self.plugin_id
                    )))
                    .small()
                    .primary()
                    .label("Enable Plugin")
                    .tooltip("Re-enable this plugin and load its panel")
                    .on_click(move |_, _, cx| {
                        st_enable.update(cx, |s, cx| {
                            let _ = s.set_plugin_enabled(&pid_enable, true, cx);
                        });
                    }),
                ),
                &theme,
            )
            .into_any_element()
        } else if let Some(ref err) = self.last_error {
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

fn should_submit_textarea_enter(submit_on_enter: bool, secondary: bool, shift: bool) -> bool {
    if submit_on_enter {
        !shift
    } else {
        secondary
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
            editor: None,
            syntax: None,
            ..Default::default()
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

    #[test]
    fn editor_and_syntax_theme_overrides_sync_into_highlight_theme() {
        let contrib = ThemeContribution {
            id: "custom-hl".into(),
            name: "Custom HL".into(),
            base: "orbit".into(),
            editor: Some(tul_plugin_abi::EditorChromeContribution {
                gutter_bg: Some("#101018".into()),
                cursor: Some("#ff5500".into()),
                active_line_bg: Some("#202030".into()),
                ..Default::default()
            }),
            syntax: Some(tul_plugin_abi::SyntaxPaletteContribution {
                keyword: Some("#ff00aa".into()),
                string: Some("#00ff88".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let theme = theme_from_contribution(&contrib);
        let expected_gutter: Hsla = rgba(0x101018ff).into();
        let expected_cursor: Hsla = rgba(0xff5500ff).into();
        let expected_kw: Hsla = rgba(0xff00aaff).into();
        assert_eq!(theme.editor_chrome.gutter_bg, expected_gutter);
        assert_eq!(theme.editor_chrome.cursor, expected_cursor);
        assert_eq!(theme.syntax.keyword, expected_kw);

        let hl = build_highlight_theme_from_tul_theme(&theme, true, "custom-hl");
        assert_eq!(hl.name, "tul:custom-hl");
        assert_eq!(hl.style.editor_gutter_background, Some(expected_gutter));
        assert!(hl.style.syntax.keyword.is_some());
    }

    #[test]
    fn builtin_themes_build_distinct_highlight_themes_and_plugin_propagates_editor_console() {
        let mut names = std::collections::HashSet::new();
        let mut keyword_colors = std::collections::HashSet::new();
        for id in ThemeId::ALL {
            let t = TulTheme::from_id(id);
            let hl = build_highlight_theme_from_tul_theme(&t, true, id.css_class());
            assert!(
                names.insert(hl.name.clone()),
                "duplicate highlight theme name: {}",
                hl.name
            );
            let kw = hl
                .style
                .syntax
                .style("keyword")
                .and_then(|s| s.color)
                .expect("keyword color must be set");
            keyword_colors.insert(hsla_to_hex_rgba(kw));
            assert!(hl.style.syntax.comment.is_some());
            assert!(hl.style.syntax.string.is_some());
            assert!(hl.style.syntax.function.is_some());
        }
        assert_eq!(names.len(), ThemeId::ALL.len());
        assert_eq!(keyword_colors.len(), ThemeId::ALL.len());

        let dark_contrib = ThemeContribution {
            id: "obsidian-violet-test".into(),
            name: "Obsidian Violet Test".into(),
            base: "orbit".into(),
            bg_editor: Some("#282a36".into()),
            text_primary: Some("#f8f8f2".into()),
            ..Default::default()
        };
        let dark_theme = theme_from_contribution(&dark_contrib);
        assert_eq!(dark_theme.text_editor, dark_theme.text_primary);
        assert_eq!(dark_theme.text_header_active, dark_theme.text_primary);
        assert_eq!(dark_theme.text_console, dark_theme.text_primary);
        assert_eq!(dark_theme.bg_console, dark_theme.bg_editor);

        let light_contrib = ThemeContribution {
            id: "solarized-light-test".into(),
            name: "Solarized Light Test".into(),
            base: "light".into(),
            bg_panel: Some("#f5efdc".into()),
            bg_editor: Some("#fdf6e3".into()),
            text_primary: Some("#586e75".into()),
            ..Default::default()
        };
        let light_theme = theme_from_contribution(&light_contrib);
        assert_eq!(light_theme.text_editor, light_theme.text_primary);
        assert_eq!(light_theme.text_console, light_theme.text_primary);
        assert_eq!(light_theme.bg_console, light_theme.bg_panel);
    }

    #[test]
    fn full_theme_contribution_applies_surfaces_bevels_layout_flags_and_compact_hex() {
        assert_eq!(hsla_to_hex_compact(rgba(0x7c9cffff).into()), "#7c9cff");
        assert_eq!(hsla_to_hex_compact(rgba(0x7c9cff44).into()), "#7c9cff44");

        let contrib = ThemeContribution {
            id: "retro-full".into(),
            name: "Retro Full".into(),
            base: "retro".into(),
            bg_header_active: Some("#000080".into()),
            bg_hover: Some("#d4d4d4".into()),
            bg_elevated: Some("#e0e0e0".into()),
            bg_console: Some("#101010".into()),
            text_muted: Some("#555555".into()),
            text_header_active: Some("#ffffaa".into()),
            text_editor: Some("#111111".into()),
            text_console: Some("#00ff88".into()),
            success: Some("#008800".into()),
            warning: Some("#aa6600".into()),
            danger: Some("#cc0000".into()),
            info: Some("#0044cc".into()),
            drop_zone: Some("#00008033".into()),
            close_hover: Some("#ff2222".into()),
            splitter_grip: Some("#666666aa".into()),
            layout: Some(tul_plugin_abi::ThemeLayoutContribution {
                tab_height: Some(999.0),
                splitter_size: Some(0.0),
                radius_panel: Some(12.0),
                radius_inner: Some(4.0),
                stack_border_width: Some(2.0),
                tab_gap: Some(5.0),
                tab_pill_rounded: Some(true),
                tab_show_active_bar: Some(false),
                header_highlight_active: Some(true),
                font_family: Some("IBM Plex Sans".into()),
                mono_font_family: Some("JetBrains Mono".into()),
            }),
            ..Default::default()
        };
        let t = theme_from_contribution(&contrib);
        assert_eq!(t.bg_header_active, rgba(0x000080ff).into());
        assert_eq!(t.bg_console, rgba(0x101010ff).into());
        assert_eq!(t.text_console, rgba(0x00ff88ff).into());
        assert_eq!(t.text_editor, rgba(0x111111ff).into());
        assert_eq!(t.success, rgba(0x008800ff).into());
        assert_eq!(t.close_hover, rgba(0xff2222ff).into());
        assert_eq!(t.tab_height, 72.0);
        assert_eq!(t.splitter_size, 1.0);
        assert_eq!(t.radius_panel, 12.0);
        assert_eq!(t.radius_inner, 4.0);
        assert_eq!(t.stack_border_width, 2.0);
        assert_eq!(t.tab_gap, 5.0);
        assert!(t.tab_pill_rounded);
        assert!(!t.tab_show_active_bar);
        assert!(t.header_highlight_active);
        assert_eq!(t.font_family.as_ref(), "IBM Plex Sans");
        assert_eq!(t.mono_font_family.as_ref(), "JetBrains Mono");
    }

    #[test]
    fn textarea_enter_submit_gating_covers_all_combinations() {
        // submit_on_enter = true: Enter and Cmd/Ctrl+Enter submit; Shift+Enter inserts newline
        assert!(should_submit_textarea_enter(true, false, false));
        assert!(should_submit_textarea_enter(true, true, false));
        assert!(!should_submit_textarea_enter(true, false, true));
        assert!(!should_submit_textarea_enter(true, true, true));

        // submit_on_enter = false: only Cmd/Ctrl+Enter submits; Enter and Shift+Enter insert newline
        assert!(!should_submit_textarea_enter(false, false, false));
        assert!(should_submit_textarea_enter(false, true, false));
        assert!(!should_submit_textarea_enter(false, false, true));
        assert!(should_submit_textarea_enter(false, true, true));
    }
}
