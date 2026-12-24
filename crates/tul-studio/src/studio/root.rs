use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    canvas, div, px, rgb, AppContext as _, Bounds, ClickEvent, Context, CursorStyle, Div, Entity,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent,
    ParentElement, Pixels, Render, SharedString, Stateful, StatefulInteractiveElement,
    Subscription, Styled, TestSupportExt as _, Window, WindowControlArea,
};
use tul_gpui::{WorkspaceModel, WorkspaceView};
use tul_ui::{badge_pill, modal_backdrop, modal_shell, status_bar, v_divider, GAP_M, GAP_S, PAD_L};

use crate::studio::lsp::{LspKind, LspServerStatus};
use crate::studio::panels::CommandPaletteView;
use crate::studio::run_configs::RunConfigKind;
use crate::studio::state::StudioState;
use crate::studio::tooltip::{tooltip_destructive, tooltip_with_shortcut};
use crate::studio::window_manager::{
    clamp_tab_index_after_remove, create_project_session, format_project_window_title,
    open_project_window, sync_theme_for_studio, ProjectSession, INTEGRATED_TITLEBAR_HEIGHT,
};

const MACOS_TITLEBAR_LEFT_INSET_WINDOWED: f32 = 78.0;
const MACOS_TITLEBAR_LEFT_INSET_FULLSCREEN: f32 = 12.0;
const DEFAULT_TOPBAR_PAD_X: f32 = 10.0;
const DEFAULT_PROJECT_TABS_PAD_X: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum TopbarSearchLayout {
    /// Non-Linux (macOS / Windows): wide center command-palette button.
    WideCenterButton,
    /// Linux: in-topbar AppMenuBar in the center slot + compact Search button.
    MenuBarWithCompactSearch,
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn compute_topbar_search_layout(is_linux: bool) -> TopbarSearchLayout {
    if is_linux {
        TopbarSearchLayout::MenuBarWithCompactSearch
    } else {
        TopbarSearchLayout::WideCenterButton
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TopChromeLayout {
    pub project_tabs_visible: bool,
    pub project_tabs_owns_titlebar: bool,
    pub topbar_owns_titlebar: bool,
    pub project_tabs_height: f32,
    pub project_tabs_left_pad: f32,
    pub topbar_left_pad: f32,
}

pub(crate) fn compute_top_chrome_layout(
    project_count: usize,
    is_macos: bool,
    is_fullscreen: bool,
) -> TopChromeLayout {
    let leading_inset = if is_macos {
        if is_fullscreen {
            MACOS_TITLEBAR_LEFT_INSET_FULLSCREEN
        } else {
            MACOS_TITLEBAR_LEFT_INSET_WINDOWED
        }
    } else {
        DEFAULT_TOPBAR_PAD_X
    };

    if project_count > 1 {
        TopChromeLayout {
            project_tabs_visible: true,
            project_tabs_owns_titlebar: true,
            topbar_owns_titlebar: false,
            project_tabs_height: INTEGRATED_TITLEBAR_HEIGHT,
            project_tabs_left_pad: if is_macos {
                leading_inset
            } else {
                DEFAULT_PROJECT_TABS_PAD_X
            },
            topbar_left_pad: DEFAULT_TOPBAR_PAD_X,
        }
    } else {
        TopChromeLayout {
            project_tabs_visible: false,
            project_tabs_owns_titlebar: false,
            topbar_owns_titlebar: true,
            project_tabs_height: INTEGRATED_TITLEBAR_HEIGHT,
            project_tabs_left_pad: DEFAULT_PROJECT_TABS_PAD_X,
            topbar_left_pad: leading_inset,
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn render_non_macos_window_controls(theme: &tul_gpui::Theme, window: &Window) -> gpui_kit::AnyElement {
    #[cfg(target_os = "linux")]
    if !matches!(window.window_decorations(), gpui_kit::Decorations::Client { .. }) {
        return div().into_any_element();
    }

    let is_windows = cfg!(target_os = "windows");
    let is_linux = cfg!(target_os = "linux");
    let is_max = window.is_maximized();
    let max_icon = if is_max {
        IconName::WindowRestore
    } else {
        IconName::WindowMaximize
    };
    let hover_bg = theme.bg_hover;
    let danger_bg = theme.danger;
    let fg = theme.text_secondary;

    let make_btn = |id: &'static str, icon: IconName, area: WindowControlArea, is_close: bool| {
        let mut btn = div()
            .flex_none()
            .w(px(INTEGRATED_TITLEBAR_HEIGHT))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(fg)
            .hover(move |s| {
                s.bg(if is_close { danger_bg } else { hover_bg })
                    .text_color(if is_close { rgb(0xffffff).into() } else { fg })
            })
            .id(id);
        if is_windows {
            btn = btn.window_control_area(area);
        }
        if is_linux {
            btn = btn
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => window.remove_window(),
                        _ => {}
                    }
                });
        }
        btn.test_support()
            .child(gpui_kit::component::Icon::new(icon).xsmall())
    };

    div()
        .id("ide-window-controls")
        .test_support()
        .flex_none()
        .h_full()
        .flex()
        .flex_row()
        .items_center()
        .child(make_btn(
            "ide-win-min",
            IconName::WindowMinimize,
            WindowControlArea::Min,
            false,
        ))
        .child(make_btn(
            "ide-win-max",
            max_icon,
            WindowControlArea::Max,
            false,
        ))
        .child(make_btn(
            "ide-win-close",
            IconName::WindowClose,
            WindowControlArea::Close,
            true,
        ))
        .into_any_element()
}

struct ProjectTab {
    id: u64,
    studio: Entity<StudioState>,
    workspace: Entity<WorkspaceModel>,
    workspace_view: Entity<WorkspaceView>,
    palette: Entity<CommandPaletteView>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectTab {
    fn from_session(
        session: ProjectSession,
        window: &mut Window,
        cx: &mut Context<StudioRootView>,
    ) -> Self {
        let (chrome_domain, debug_domain, devtools_domain, editor_domain) = {
            let st = session.studio.read(cx);
            (
                st.chrome_domain.clone(),
                st.debug_domain.clone(),
                st.devtools_domain.clone(),
                st.editor_domain.clone(),
            )
        };
        let subs = vec![
            cx.observe(&chrome_domain, |_, _, cx| cx.notify()),
            cx.observe(&debug_domain, |_, _, cx| cx.notify()),
            cx.observe(&devtools_domain, |_, _, cx| cx.notify()),
            cx.observe(&editor_domain, |_, _, cx| cx.notify()),
        ];

        // Clear any window-bound mounted views / bounds cache when mounting inside a host window
        // so GPUI constructs fresh views without losing LayoutEngine or StudioState.
        session.workspace.update(cx, |ws, _| {
            ws.mounted_views.clear();
            ws.bounds_cache.borrow_mut().clear();
        });

        let workspace_view = cx.new(|cx| WorkspaceView::new(session.workspace.clone(), cx));
        let palette = cx.new(|cx| CommandPaletteView::new(session.studio.clone(), window, cx));

        Self {
            id: session.id,
            studio: session.studio,
            workspace: session.workspace,
            workspace_view,
            palette,
            _subscriptions: subs,
        }
    }

    fn into_session(self) -> ProjectSession {
        ProjectSession {
            id: self.id,
            studio: self.studio,
            workspace: self.workspace,
        }
    }
}

pub struct StudioRootView {
    projects: Vec<ProjectTab>,
    active_project_idx: usize,
    transferred_on_merge: bool,
    last_window_title: String,
    run_config_menu_open: bool,
    run_config_btn_bounds: std::rc::Rc<std::cell::RefCell<Option<Bounds<Pixels>>>>,
    titlebar_should_move: bool,
    titlebar_press_on_empty: bool,
    #[cfg(target_os = "linux")]
    app_menu_bar: Entity<gpui_kit::component::menu::AppMenuBar>,
}

impl StudioRootView {
    pub fn new(
        workspace: Entity<WorkspaceModel>,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let session = ProjectSession {
            id: 0,
            studio,
            workspace,
        };
        Self::new_from_session(session, window, cx)
    }

    pub fn new_from_session(
        session: ProjectSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_title = format_project_window_title(&session.studio.read(cx).project_root);
        // `TitlebarOptions.title` is `None` so the native titlebar merges cleanly; publish the
        // initial OS title explicitly for Window menu, Mission Control, Dock, and accessibility.
        window.set_window_title(&initial_title);
        let tab = ProjectTab::from_session(session, window, cx);
        Self {
            projects: vec![tab],
            active_project_idx: 0,
            transferred_on_merge: false,
            last_window_title: initial_title,
            run_config_menu_open: false,
            run_config_btn_bounds: std::rc::Rc::new(std::cell::RefCell::new(None)),
            titlebar_should_move: false,
            titlebar_press_on_empty: false,
            #[cfg(target_os = "linux")]
            app_menu_bar: gpui_kit::component::menu::AppMenuBar::new(cx),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn reload_menu_bar(&mut self, cx: &mut Context<Self>) {
        self.app_menu_bar.update(cx, |bar, cx| bar.reload(cx));
        cx.notify();
    }

    fn active_project(&self) -> &ProjectTab {
        let idx = self
            .active_project_idx
            .min(self.projects.len().saturating_sub(1));
        &self.projects[idx]
    }

    pub fn active_studio(&self) -> Entity<StudioState> {
        self.active_project().studio.clone()
    }

    pub fn active_workspace(&self) -> Entity<WorkspaceModel> {
        self.active_project().workspace.clone()
    }

    pub fn all_studios(&self) -> Vec<Entity<StudioState>> {
        self.projects.iter().map(|p| p.studio.clone()).collect()
    }

    pub fn project_roots(&self, cx: &gpui_kit::App) -> Vec<PathBuf> {
        self.projects
            .iter()
            .map(|p| p.studio.read(cx).project_root.clone())
            .collect()
    }

    pub fn project_count(&self) -> usize {
        self.projects.len()
    }

    pub fn active_project_index(&self) -> usize {
        self.active_project_idx
    }

    pub fn close_snapshot(&self) -> (bool, Vec<Entity<StudioState>>) {
        (self.transferred_on_merge, self.all_studios())
    }

    pub fn add_project_session(
        &mut self,
        session: ProjectSession,
        activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = ProjectTab::from_session(session, window, cx);
        self.projects.push(tab);
        if activate {
            self.active_project_idx = self.projects.len() - 1;
            self.run_config_menu_open = false;
            let st = self.active_studio();
            sync_theme_for_studio(&st, cx);
            st.update(cx, |s, cx| s.schedule_menu_refresh(cx));
        }
        cx.notify();
    }

    pub fn select_project_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.projects.len() || idx == self.active_project_idx {
            return;
        }
        self.active_project_idx = idx;
        self.run_config_menu_open = false;
        let st = self.active_studio();
        sync_theme_for_studio(&st, cx);
        st.update(cx, |s, cx| s.schedule_menu_refresh(cx));
        cx.notify();
    }

    pub fn cycle_project_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.projects.len();
        if len <= 1 {
            return;
        }
        let next = (self.active_project_idx as isize + delta).rem_euclid(len as isize) as usize;
        self.select_project_tab(next, cx);
    }

    pub fn close_project_tab(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if idx >= self.projects.len() {
            return;
        }
        let removed = self.projects.remove(idx);
        removed.studio.update(cx, |s, cx| {
            s.save_project_workspace_state(Some(cx));
            s.shutdown_background_services();
        });
        if self.projects.is_empty() {
            self.transferred_on_merge = true;
            let handle = window.window_handle();
            cx.spawn(async move |_, cx| {
                let _ = cx.update(|cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            })
            .detach();
            return;
        }
        self.active_project_idx =
            clamp_tab_index_after_remove(self.active_project_idx, idx, self.projects.len());
        self.run_config_menu_open = false;
        let st = self.active_studio();
        sync_theme_for_studio(&st, cx);
        st.update(cx, |s, cx| s.schedule_menu_refresh(cx));
        cx.notify();
    }

    pub fn detach_project_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.projects.len() <= 1 || idx >= self.projects.len() {
            return;
        }
        let removed = self.projects.remove(idx);
        self.active_project_idx =
            clamp_tab_index_after_remove(self.active_project_idx, idx, self.projects.len());
        self.run_config_menu_open = false;
        let session = removed.into_session();
        session.workspace.update(cx, |ws, _| {
            ws.mounted_views.clear();
            ws.bounds_cache.borrow_mut().clear();
        });
        open_project_window(session, cx);
        cx.notify();
    }

    pub fn take_all_sessions_for_merge(&mut self) -> Vec<ProjectSession> {
        self.transferred_on_merge = true;
        self.active_project_idx = 0;
        self.projects
            .drain(..)
            .map(ProjectTab::into_session)
            .collect()
    }

    fn attach_integrated_titlebar_behavior(
        &self,
        el: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let el = if cfg!(not(target_family = "wasm")) {
            el.window_control_area(WindowControlArea::Drag)
        } else {
            el
        };
        el.on_mouse_down_out(cx.listener(|this, _, _, _| {
            this.titlebar_should_move = false;
            this.titlebar_press_on_empty = false;
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, _| {
                let empty = !window.default_prevented();
                this.titlebar_should_move = empty;
                this.titlebar_press_on_empty = empty;
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| {
                this.titlebar_should_move = false;
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                this.titlebar_should_move = false;
                return;
            }
            if this.titlebar_should_move {
                this.titlebar_should_move = false;
                this.titlebar_press_on_empty = false;
                gpui_kit::base::TextSelection::end(window, cx);
                cx.stop_active_drag(window);
                window.start_window_move();
            }
        }))
        .on_click(cx.listener(|this, event: &ClickEvent, window, _| {
            if event.click_count() == 2 && this.titlebar_press_on_empty {
                this.titlebar_press_on_empty = false;
                #[cfg(target_os = "macos")]
                window.titlebar_double_click();
                #[cfg(not(target_os = "macos"))]
                window.zoom_window();
            }
        }))
    }

    fn render_project_tabs(
        &self,
        theme: &tul_gpui::Theme,
        layout: TopChromeLayout,
        #[cfg_attr(target_os = "macos", allow(unused_variables))] window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut bar = div()
            .id("ide-project-tabs")
            .flex_none()
            .w_full()
            .h(px(layout.project_tabs_height))
            .pl(px(layout.project_tabs_left_pad))
            .pr(px(DEFAULT_PROJECT_TABS_PAD_X))
            .bg(theme.bg_header)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .overflow_hidden();

        let mut strip = div()
            .id("ide-project-tabs-strip")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .overflow_x_scroll();

        for (idx, tab) in self.projects.iter().enumerate() {
            let is_active = idx == self.active_project_idx;
            let (name, full_path) = {
                let s = tab.studio.read(cx);
                let n = s
                    .project_root
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or("workspace")
                    .to_string();
                (n, s.project_root.display().to_string())
            };
            let tab_bg = if is_active {
                theme.bg_tab_active
            } else {
                theme.bg_tab
            };
            let tab_fg = if is_active {
                theme.text_primary
            } else {
                theme.text_secondary
            };
            let tip_text = full_path.clone();

            let pill = div()
                .relative()
                .flex_none()
                .h(px(24.0))
                .pl(px(8.0))
                .pr(px(3.0))
                .rounded(px(4.0))
                .bg(tab_bg)
                .border_1()
                .border_color(if is_active {
                    theme.border_active_stack
                } else {
                    theme.border
                })
                .text_size(px(11.5))
                .font_weight(if is_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(tab_fg)
                .cursor(CursorStyle::PointingHand)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .id(SharedString::from(format!("project-tab-{idx}")))
                .tooltip(move |w, cx| Tooltip::new(tip_text.clone()).build(w, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.select_project_tab(idx, cx);
                    }),
                )
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .test_support()
                .child(
                    div()
                        .flex_none()
                        .test_text(name.clone())
                        .whitespace_nowrap()
                        .child(name),
                )
                .child(
                    Button::new(SharedString::from(format!("project-tab-detach-{idx}")))
                        .xsmall()
                        .ghost()
                        .min_w(px(22.0))
                        .icon(IconName::ExternalLink)
                        .label("")
                        .tooltip("Move Project to New Window")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.detach_project_tab(idx, cx);
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("project-tab-close-{idx}")))
                        .xsmall()
                        .ghost()
                        .min_w(px(22.0))
                        .icon(IconName::Close)
                        .label("")
                        .tooltip("Close Project Tab")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_project_tab(idx, window, cx);
                        })),
                );

            let pill = if is_active {
                pill.child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(4.0))
                        .right(px(4.0))
                        .h(px(2.0))
                        .rounded_full()
                        .bg(theme.accent),
                )
            } else {
                pill
            };
            strip = strip.child(pill);
        }

        let st_add = self.active_studio();
        bar = bar.child(strip).child(
            Button::new("project-tab-add")
                .xsmall()
                .ghost()
                .min_w(px(22.0))
                .icon(IconName::Plus)
                .label("")
                .tooltip("Open Project Folder…")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    StudioState::open_project_folder_dialog(st_add.clone(), cx);
                }),
        );
        #[cfg(not(target_os = "macos"))]
        if layout.project_tabs_owns_titlebar {
            bar = bar.child(render_non_macos_window_controls(theme, window));
        }
        if layout.project_tabs_owns_titlebar {
            bar = self.attach_integrated_titlebar_behavior(bar, cx);
        }
        bar.test_support()
    }
}

fn lsp_short_label(name: &str, status: &LspServerStatus) -> String {
    let state = match status {
        LspServerStatus::Stopped => "off",
        LspServerStatus::Starting => "starting",
        LspServerStatus::Ready(_) => "ready",
        LspServerStatus::Error(_) => "err",
        LspServerStatus::Unavailable(_) => "n/a",
    };
    format!("{name}:{state}")
}

impl Render for StudioRootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.projects.is_empty() {
            return div().size_full();
        }
        let active_studio = self.active_studio();
        let active_workspace_view = self.active_project().workspace_view.clone();
        let active_palette = self.active_project().palette.clone();

        let (
            palette_open,
            theme,
            theme_label,
            project_name,
            project_root_path,
            status_text,
            active_file,
            active_editor_status,
            is_connected,
            is_debugging,
            rust_status,
            ts_status,
            go_status,
            active_lsp,
            lsp_manager,
            plugin_count,
            run_configs,
            is_sandbox_host,
            debug_plugin_id,
            active_context_menu,
            pending_open_project,
            settings_snapshot,
        ) = {
            let s = active_studio.read(cx);
            let pname = s
                .project_root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace")
                .to_string();
            let active_file = s
                .active_file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(ToString::to_string);
            let active_lsp = s
                .active_file_path
                .as_ref()
                .and_then(|p| s.lsp_manager.resolve_language_for_path(p))
                .map(|(_, kind)| {
                    let st = match &kind {
                        LspKind::Rust => s.lsp_rust_status.clone(),
                        LspKind::TypeScript => s.lsp_ts_status.clone(),
                        LspKind::Go => s.lsp_go_status.clone(),
                        LspKind::Plugin(lang) => s
                            .lsp_plugin_statuses
                            .get(lang)
                            .cloned()
                            .unwrap_or(LspServerStatus::Stopped),
                    };
                    (kind, st)
                });
            let active_editor_status = s
                .active_editor_status
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let plugin_count = s
                .plugin_manager
                .lock()
                .map(|g| g.plugins.len())
                .unwrap_or(0);
            let theme_label = s
                .active_plugin_theme
                .as_ref()
                .map(|t| t.name.clone())
                .unwrap_or_else(|| format!("{:?}", s.settings.theme_id()));
            (
                s.command_palette_open,
                s.resolved_effective_theme(cx),
                theme_label,
                pname,
                s.project_root.clone(),
                s.status_text.clone(),
                active_file,
                active_editor_status,
                s.is_connected(),
                s.debug_session.is_some(),
                s.lsp_rust_status.clone(),
                s.lsp_ts_status.clone(),
                s.lsp_go_status.clone(),
                active_lsp,
                s.lsp_manager.clone(),
                plugin_count,
                s.run_configs.clone(),
                s.is_sandbox_host,
                s.debug_plugin_id.clone(),
                s.active_context_menu.clone(),
                s.pending_open_project.clone(),
                s.settings.clone(),
            )
        };

        let expected_title = format_project_window_title(&project_root_path);
        if self.last_window_title != expected_title {
            window.set_window_title(&expected_title);
            self.last_window_title = expected_title;
        }

        let can_stop = is_connected || is_debugging;
        let active_cfg_label = run_configs
            .active_config()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Select Run Config".to_string());
        let active_cfg_id = run_configs.active_config().map(|c| c.id.clone());

        let st_palette = active_studio.clone();
        let st_run = active_studio.clone();
        let st_debug = active_studio.clone();
        let st_stop = active_studio.clone();
        let st_settings_top = active_studio.clone();

        let btn_bounds_ref = self.run_config_btn_bounds.clone();
        let mut right_controls = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0));

        #[cfg(target_os = "linux")]
        {
            right_controls = right_controls.child(
                Button::new("ide-topbar-palette")
                    .xsmall()
                    .outline()
                    .min_w(px(22.0))
                    .icon(IconName::Search)
                    .label("Search")
                    .tooltip(tooltip_with_shortcut(
                        "Open Command Palette",
                        "studio.command_palette",
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_palette.update(cx, |s, cx| s.open_command_palette(cx));
                    }),
            );
        }

        let mut right_controls = right_controls
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        canvas(
                            move |bounds, _w, _cx| {
                                *btn_bounds_ref.borrow_mut() = Some(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        Button::new("ide-topbar-run-config-selector")
                            .xsmall()
                            .outline()
                            .icon(IconName::ChevronDown)
                            .label(active_cfg_label.clone())
                            .tooltip("Select Active Run Configuration")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.run_config_menu_open = !this.run_config_menu_open;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new("ide-topbar-run")
                    .xsmall()
                    .primary()
                    .icon(IconName::Play)
                    .label("Run")
                    .tooltip(format!("Run {active_cfg_label}"))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_run.update(cx, |s, cx| {
                            let _ = s.run_active_configuration(cx);
                        });
                    }),
            )
            .child(
                Button::new("ide-topbar-debug")
                    .xsmall()
                    .outline()
                    .icon(IconName::BugPlay)
                    .label("Debug")
                    .tooltip(tooltip_with_shortcut(
                        "Launch Target with Debugger",
                        "sandbox.launch_debug",
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_debug.update(cx, |s, cx| s.debug_active_context(cx));
                    }),
            );

        if can_stop {
            right_controls = right_controls.child(
                Button::new("ide-topbar-stop")
                    .xsmall()
                    .danger()
                    .outline()
                    .icon(IconName::Square)
                    .label("Stop")
                    .tooltip(tooltip_destructive(
                        "Stop Active Process",
                        "terminates running sandbox or debug session",
                        Some("sandbox.stop"),
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_stop.update(cx, |s, cx| s.stop(cx));
                    }),
            );
        }

        right_controls = right_controls.child(
            Button::new("ide-topbar-settings")
                .xsmall()
                .ghost()
                .icon(IconName::Settings)
                .label("Settings")
                .tooltip(tooltip_with_shortcut(
                    "Open Settings",
                    "studio.open_settings",
                    &settings_snapshot,
                ))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st_settings_top.update(cx, |s, cx| s.open_settings(cx));
                }),
        );

        let top_layout = compute_top_chrome_layout(
            self.projects.len(),
            cfg!(target_os = "macos"),
            window.is_fullscreen(),
        );

        #[cfg(not(target_os = "macos"))]
        if top_layout.topbar_owns_titlebar {
            right_controls = right_controls.child(render_non_macos_window_controls(&theme, window));
        }

        #[cfg(target_os = "linux")]
        let center_slot = div()
            .id("ide-topbar-menu-bar")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(4.0))
            .child(self.app_menu_bar.clone());

        #[cfg(not(target_os = "linux"))]
        let center_slot = div()
            .flex_1()
            .max_w(px(420.0))
            .min_w(px(120.0))
            .child(
                Button::new("ide-topbar-palette")
                    .xsmall()
                    .outline()
                    .w_full()
                    .icon(IconName::Search)
                    .label("Search files & commands… (⌘⇧P)")
                    .tooltip(tooltip_with_shortcut(
                        "Open Command Palette",
                        "studio.command_palette",
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_palette.update(cx, |s, cx| s.open_command_palette(cx));
                    }),
            );

        let topbar = div()
            .flex_none()
            .w_full()
            .h(px(INTEGRATED_TITLEBAR_HEIGHT))
            .pl(px(top_layout.topbar_left_pad))
            .pr(px(DEFAULT_TOPBAR_PAD_X))
            .bg(theme.bg_panel)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(GAP_S))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("TulStudio"),
                    )
                    .child(badge_pill(project_name, &theme)),
            )
            .child(center_slot)
            .child(right_controls);
        let mut topbar = topbar.id("ide-topbar");
        if top_layout.topbar_owns_titlebar {
            topbar = self.attach_integrated_titlebar_behavior(topbar, cx);
        }
        let topbar = topbar.test_support();

        let middle = div()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .child(active_workspace_view);

        let show_go_lsp = !matches!(go_status, LspServerStatus::Stopped)
            || active_file
                .as_deref()
                .is_some_and(|f| f.ends_with(".go"));
        let lsp_summary = if show_go_lsp {
            format!(
                "{} · {} · {}",
                lsp_short_label("rust", &rust_status),
                lsp_short_label("ts", &ts_status),
                lsp_short_label("go", &go_status)
            )
        } else {
            format!(
                "{} · {}",
                lsp_short_label("rust", &rust_status),
                lsp_short_label("ts", &ts_status)
            )
        };
        let right_summary = match active_file {
            Some(f) => format!("{f} · Plugins: {plugin_count} · {theme_label}"),
            None => format!("Plugins: {plugin_count} · {theme_label}"),
        };

        let mut global_status = status_bar(&theme)
            .id("ide-global-status-bar")
            .w_full()
            .min_w_0()
            .overflow_hidden();
        if is_sandbox_host {
            let badge_label = match debug_plugin_id {
                Some(ref pid) => format!("SANDBOX IDE · {pid}"),
                None => "SANDBOX IDE".to_string(),
            };
            global_status = global_status
                .bg(gpui_kit::rgb(0xb91c1c))
                .border_color(gpui_kit::rgb(0x991b1b))
                .text_color(gpui_kit::rgb(0xffffff))
                .child(
                    div()
                        .flex_none()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(gpui_kit::rgb(0x7f1d1d))
                        .font_weight(FontWeight::BOLD)
                        .whitespace_nowrap()
                        .child(badge_label),
                );
        }
        let status_tip = status_text.clone();
        let mut global_status = global_status.child(
            div()
                .id("ide-status-message")
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .truncate()
                .tooltip(move |w, cx| Tooltip::new(status_tip.clone()).build(w, cx))
                .child(status_text),
        );
        if let Some(ed_status) = active_editor_status {
            let ed_tip = format!("Active editor buffer: {ed_status}");
            global_status = global_status.child(v_divider(&theme)).child(
                div()
                    .id("ide-status-editor")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(ed_tip.clone()).build(w, cx))
                    .child(ed_status),
            );
        }
        let lsp_tip = format!("Language server statuses: {lsp_summary}");
        let lsp_status_el: gpui_kit::AnyElement = match active_lsp {
            Some((kind, st)) => match st {
                LspServerStatus::Ready(name) => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(rgb(0x22c55e)),
                    )
                    .child(format!("LSP: {name}"))
                    .into_any_element(),
                LspServerStatus::Starting => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(theme.accent),
                    )
                    .child("LSP: Starting…")
                    .into_any_element(),
                LspServerStatus::Unavailable(ref msg) => {
                    let short = st.short_label();
                    let kind_retry = kind.clone();
                    let mgr_retry = lsp_manager.clone();
                    let mgr_install = lsp_manager.clone();
                    let tip = format!("{msg}\n{lsp_tip}");
                    let mut row = div()
                        .id("ide-status-lsp")
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("ide-status-lsp-retry-btn")
                                .ghost()
                                .xsmall()
                                .label(format!("LSP: {short} (Retry)"))
                                .tooltip(tip)
                                .on_click(move |_, _, _| {
                                    mgr_retry.retry(kind_retry.clone());
                                }),
                        );
                    if kind == LspKind::Rust {
                        row = row.child(
                            Button::new("ide-status-lsp-install-ra-btn")
                                .outline()
                                .xsmall()
                                .label("Install rust-analyzer")
                                .tooltip("Run `rustup component add rust-analyzer`")
                                .on_click(move |_, _, _| {
                                    mgr_install.install_rust_analyzer();
                                }),
                        );
                    }
                    row.into_any_element()
                }
                LspServerStatus::Error(ref msg) => {
                    let mgr_retry = lsp_manager.clone();
                    let tip = format!("{msg}\n{lsp_tip}");
                    div()
                        .id("ide-status-lsp")
                        .flex_none()
                        .child(
                            Button::new("ide-status-lsp-retry-btn")
                                .ghost()
                                .xsmall()
                                .text_color(theme.danger)
                                .label("LSP: Error (Retry)")
                                .tooltip(tip)
                                .on_click(move |_, _, _| {
                                    mgr_retry.retry(kind.clone());
                                }),
                        )
                        .into_any_element()
                }
                LspServerStatus::Stopped => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child("LSP: Idle")
                    .into_any_element(),
            },
            None => div()
                .id("ide-status-lsp")
                .flex_none()
                .whitespace_nowrap()
                .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                .child(lsp_summary)
                .into_any_element(),
        };
        let right_tip = format!(
            "Workspace summary: {plugin_count} loaded plugin(s) · Active theme: {theme_label}"
        );
        let global_status = global_status
            .child(v_divider(&theme))
            .child(lsp_status_el)
            .child(v_divider(&theme))
            .child(
                div()
                    .id("ide-status-right")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(right_tip.clone()).build(w, cx))
                    .child(right_summary),
            );

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.bg_base)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let active_st = this.active_studio();
                let (has_ctx_menu, has_open_prompt) = {
                    let s = active_st.read(cx);
                    (
                        s.active_context_menu.is_some(),
                        s.pending_open_project.is_some(),
                    )
                };
                if has_open_prompt && ev.keystroke.key == "escape" {
                    active_st.update(cx, |s, cx| s.cancel_open_project(cx));
                    cx.stop_propagation();
                    return;
                }
                if has_ctx_menu {
                    match ev.keystroke.key.as_str() {
                        "escape" => {
                            active_st.update(cx, |s, cx| s.close_context_menu(cx));
                            cx.stop_propagation();
                            return;
                        }
                        "down" => {
                            active_st.update(cx, |s, cx| {
                                if let Some(ref mut cm) = s.active_context_menu {
                                    cm.move_focus(1);
                                    s.notify_chrome(cx);
                                }
                            });
                            cx.stop_propagation();
                            return;
                        }
                        "up" => {
                            active_st.update(cx, |s, cx| {
                                if let Some(ref mut cm) = s.active_context_menu {
                                    cm.move_focus(-1);
                                    s.notify_chrome(cx);
                                }
                            });
                            cx.stop_propagation();
                            return;
                        }
                        "enter" => {
                            let act = active_st.update(cx, |s, cx| {
                                let act = s
                                    .active_context_menu
                                    .as_ref()
                                    .and_then(|cm| cm.active_action());
                                s.close_context_menu(cx);
                                act
                            });
                            if let Some(cb) = act {
                                cb(window, cx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        _ => {}
                    }
                }
                if this.run_config_menu_open && ev.keystroke.key == "escape" {
                    this.run_config_menu_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }));

        if top_layout.project_tabs_visible {
            root = root.child(self.render_project_tabs(&theme, top_layout, window, cx));
        }
        root = root.child(topbar).child(middle).child(global_status);

        if self.run_config_menu_open {
            let vp = window.viewport_size();
            let vp_w = f32::from(vp.width).max(320.0);
            let popover_w = 300.0_f32;
            let (popover_left, popover_top) =
                if let Some(b) = *self.run_config_btn_bounds.borrow() {
                    let left = (f32::from(b.right()) - popover_w)
                        .clamp(8.0, (vp_w - popover_w - 8.0).max(8.0));
                    let top = f32::from(b.bottom()) + 4.0;
                    (left, top)
                } else {
                    let fallback_top = if top_layout.project_tabs_visible {
                        INTEGRATED_TITLEBAR_HEIGHT * 2.0 + 4.0
                    } else {
                        INTEGRATED_TITLEBAR_HEIGHT + 4.0
                    };
                    ((vp_w - popover_w - 130.0).max(8.0), fallback_top)
                };

            let mut menu = div()
                .id("ide-run-config-popover")
                .occlude()
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .absolute()
                .left(px(popover_left))
                .top(px(popover_top))
                .w(px(popover_w))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border_active_stack)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(3.0))
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child("RUN CONFIGURATIONS"),
                );

            for cfg in &run_configs.configs {
                let is_active = active_cfg_id.as_deref() == Some(cfg.id.as_str());
                let kind_badge = match cfg.kind {
                    RunConfigKind::Shell { .. } => "Shell",
                    RunConfigKind::Debug { .. } => "Debug",
                    RunConfigKind::DebugPlugin { .. } => "Plugin",
                    RunConfigKind::Compound { .. } => "Compound",
                };
                let cfg_id = cfg.id.clone();
                let st_pick = active_studio.clone();
                let label = if is_active {
                    format!("✓ {} [{kind_badge}]", cfg.name)
                } else {
                    format!("{} [{kind_badge}]", cfg.name)
                };
                let cfg_tip = format!("Select run configuration `{}` [{kind_badge}]", cfg.name);
                let mut item_btn =
                    Button::new(SharedString::from(format!("ide-run-cfg-item-{}", cfg.id)))
                        .xsmall()
                        .w_full()
                        .label(label)
                        .tooltip(cfg_tip);
                item_btn = if is_active {
                    item_btn.outline()
                } else {
                    item_btn.ghost()
                };
                menu = menu.child(item_btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.run_config_menu_open = false;
                    st_pick.update(cx, |s, cx| s.set_active_run_config(&cfg_id, cx));
                    cx.notify();
                })));
            }

            let st_edit = active_studio.clone();
            menu = menu
                .child(div().w_full().h(px(1.0)).my(px(2.0)).bg(theme.border))
                .child(
                    Button::new("ide-run-cfg-edit")
                        .xsmall()
                        .ghost()
                        .w_full()
                        .icon(IconName::Settings)
                        .label("Edit Configurations…")
                        .tooltip("Open Run/Debug Configurations in Settings")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_config_menu_open = false;
                            st_edit.update(cx, |s, cx| s.open_run_configurations(cx));
                            cx.notify();
                        })),
                );

            root = root
                .child(
                    div()
                        .id("ide-run-config-backdrop")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_scroll(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.run_config_menu_open = false;
                                cx.notify();
                            }),
                        ),
                )
                .child(menu);
        }

        if let Some(target_dir) = pending_open_project {
            let folder_name = target_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("project")
                .to_string();
            let folder_full = target_dir.display().to_string();
            let st_cancel_bg = active_studio.clone();
            let st_cancel_btn = active_studio.clone();
            let st_same = active_studio.clone();
            let dir_same = target_dir.clone();
            let st_new_win = active_studio.clone();
            let dir_new_win = target_dir.clone();
            let st_new_tab = active_studio.clone();
            let dir_new_tab = target_dir;

            let card = modal_shell(460.0, &theme)
                .id("open-project-modal")
                .test_support()
                .p(px(PAD_L))
                .flex()
                .flex_col()
                .gap(px(GAP_M))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("Open Project"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(format!(
                                    "How would you like to open \"{folder_name}\"?"
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child(folder_full),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(
                            "Opening in This Window closes the current project's tabs and resets layout.",
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(GAP_S))
                        .child(
                            Button::new("open-project-cancel")
                                .xsmall()
                                .ghost()
                                .label("Cancel")
                                .tooltip("Keep current project open")
                                .on_click(move |_, _, cx| {
                                    st_cancel_btn.update(cx, |s, cx| s.cancel_open_project(cx));
                                }),
                        )
                        .child(
                            Button::new("open-project-new-tab")
                                .xsmall()
                                .outline()
                                .label("New Tab")
                                .tooltip("Open project as a top tab in this window")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    st_new_tab.update(cx, |s, cx| s.cancel_open_project(cx));
                                    let session =
                                        create_project_session(Some(dir_new_tab.clone()), cx);
                                    this.add_project_session(session, true, window, cx);
                                })),
                        )
                        .child(
                            Button::new("open-project-new-window")
                                .xsmall()
                                .outline()
                                .label("New Window")
                                .tooltip("Open project in a new TulStudio window")
                                .on_click(move |_, _, cx| {
                                    st_new_win.update(cx, |s, cx| s.cancel_open_project(cx));
                                    let session =
                                        create_project_session(Some(dir_new_win.clone()), cx);
                                    open_project_window(session, cx);
                                }),
                        )
                        .child(
                            Button::new("open-project-same-window")
                                .xsmall()
                                .primary()
                                .label("This Window")
                                .tooltip("Replace current project tabs and layout with this project")
                                .on_click(move |_, _, cx| {
                                    st_same.update(cx, |s, cx| {
                                        s.set_project_root(dir_same.clone(), cx);
                                    });
                                }),
                        ),
                );

            root = root.child(
                modal_backdrop("open-project-modal-backdrop")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        st_cancel_bg.update(cx, |s, cx| s.cancel_open_project(cx));
                    })
                    .child(card),
            );
        }

        if palette_open {
            root = root.child(active_palette);
        }
        if let Some(ctx_menu) = active_context_menu {
            let vp = window.viewport_size();
            let vp_w = f32::from(vp.width).max(200.0);
            let vp_h = f32::from(vp.height).max(200.0);
            let st_close = active_studio;
            let on_close = std::rc::Rc::new(move |_w: &mut Window, cx: &mut gpui_kit::App| {
                st_close.update(cx, |s, cx| s.close_context_menu(cx));
            });
            root = root.child(tul_ui::render_context_menu(
                &ctx_menu,
                (vp_w, vp_h),
                &theme,
                on_close,
            ));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_chrome_layout_single_project_macos_windowed_and_fullscreen() {
        let windowed = compute_top_chrome_layout(1, true, false);
        assert!(!windowed.project_tabs_visible);
        assert!(!windowed.project_tabs_owns_titlebar);
        assert!(windowed.topbar_owns_titlebar);
        assert_eq!(windowed.project_tabs_height, 34.0);
        assert_eq!(windowed.topbar_left_pad, 78.0);

        let fullscreen = compute_top_chrome_layout(1, true, true);
        assert!(!fullscreen.project_tabs_visible);
        assert!(fullscreen.topbar_owns_titlebar);
        assert_eq!(fullscreen.topbar_left_pad, 12.0);
    }

    #[test]
    fn top_chrome_layout_multi_project_promotes_project_tabs_to_titlebar() {
        let windowed = compute_top_chrome_layout(2, true, false);
        assert!(windowed.project_tabs_visible);
        assert!(windowed.project_tabs_owns_titlebar);
        assert!(!windowed.topbar_owns_titlebar);
        assert_eq!(windowed.project_tabs_height, 34.0);
        assert_eq!(windowed.project_tabs_left_pad, 78.0);
        assert_eq!(windowed.topbar_left_pad, 10.0);

        let fullscreen = compute_top_chrome_layout(3, true, true);
        assert!(fullscreen.project_tabs_visible);
        assert!(fullscreen.project_tabs_owns_titlebar);
        assert!(!fullscreen.topbar_owns_titlebar);
        assert_eq!(fullscreen.project_tabs_left_pad, 12.0);
        assert_eq!(fullscreen.topbar_left_pad, 10.0);
    }

    #[test]
    fn top_chrome_layout_non_macos_uses_standard_padding() {
        let single = compute_top_chrome_layout(1, false, false);
        assert!(!single.project_tabs_visible);
        assert!(single.topbar_owns_titlebar);
        assert_eq!(single.topbar_left_pad, 10.0);

        let multi = compute_top_chrome_layout(2, false, false);
        assert!(multi.project_tabs_visible);
        assert!(multi.project_tabs_owns_titlebar);
        assert!(!multi.topbar_owns_titlebar);
        assert_eq!(multi.project_tabs_left_pad, 6.0);
        assert_eq!(multi.topbar_left_pad, 10.0);
    }

    #[test]
    fn topbar_search_layout_uses_menu_bar_and_compact_search_only_on_linux() {
        assert_eq!(
            compute_topbar_search_layout(true),
            TopbarSearchLayout::MenuBarWithCompactSearch
        );
        assert_eq!(
            compute_topbar_search_layout(false),
            TopbarSearchLayout::WideCenterButton
        );
    }

    #[cfg(target_os = "linux")]
    #[gpui_kit::test]
    fn linux_topbar_renders_app_menu_bar_and_compact_search_and_reloads_menus(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{size, Menu, MenuItem};
        use tul_core::{ItemConfig, LayoutConfig, LayoutSettings};
        use tul_gpui::register_keybindings;

        use crate::studio::commands::{
            apply_studio_keybindings_and_menus, snapshot_base_keybindings, OpenCommandPalette,
        };
        use crate::studio::menus::{apply_studio_menus, build_studio_menus_with_context};
        use crate::studio::window_manager::StudioAppRegistry;

        struct DummyPanel;
        impl Render for DummyPanel {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child("dummy")
            }
        }

        let (workspace, studio, settings) = cx.update(|cx| {
            gpui_kit::init(cx);
            StudioAppRegistry::init(cx);
            register_keybindings(cx);
            snapshot_base_keybindings(cx);

            let studio = cx.new(StudioState::new);
            let settings = studio.read(cx).settings.clone();
            apply_studio_keybindings_and_menus(&settings, cx);

            let workspace = cx.new(|_| {
                WorkspaceModel::new(LayoutSettings {
                    only_resize_active_tabs: true,
                    enable_minimize: true,
                    enable_popout: true,
                    has_headers: true,
                })
            });
            studio.update(cx, |s, _| {
                s.workspace = Some(workspace.downgrade());
            });
            workspace.update(cx, |ws, cx| {
                ws.set_theme(settings.theme_id(), cx);
                ws.register_component("dummy", move |_ctx, _w, cx| {
                    cx.new(|_| DummyPanel).into()
                });
                let _ = ws.load_layout(
                    LayoutConfig::from_root(ItemConfig::stack(vec![
                        ItemConfig::component("dummy", "Dummy"),
                    ])),
                    cx,
                );
            });

            let menu_names: Vec<String> = gpui_kit::base::GlobalState::global(cx)
                .app_menus()
                .iter()
                .map(|m| m.name.to_string())
                .collect();
            for expected in ["TulStudio", "File", "Edit", "View", "Help"] {
                assert!(
                    menu_names.iter().any(|n| n == expected),
                    "expected `{expected}` in Linux AppMenuBar menus: {menu_names:?}"
                );
            }
            (workspace, studio, settings)
        });

        let ws_for_win = workspace.clone();
        let st_for_win = studio.clone();
        let window = cx.open_window(size(px(1440.0), px(900.0)), move |window, cx| {
            let view = cx.new(|cx| {
                StudioRootView::new(ws_for_win.clone(), st_for_win.clone(), window, cx)
            });
            StudioAppRegistry::register_window(window.window_handle(), view.downgrade(), cx);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let handle: gpui_kit::AnyWindowHandle = window.into();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("ide-topbar-menu-bar").is_some(),
                "Linux topbar must render ide-topbar-menu-bar"
            );
            assert!(
                window.try_find("ide-topbar-palette").is_some(),
                "Linux topbar must keep ide-topbar-palette"
            );

            let mut updated_menus: Vec<Menu> = build_studio_menus_with_context(&settings, &[], &[]);
            updated_menus.push(
                Menu::new("Extra").items([MenuItem::action("Palette", OpenCommandPalette)]),
            );
            apply_studio_menus(updated_menus, cx);
            assert!(
                gpui_kit::base::GlobalState::global(cx)
                    .app_menus()
                    .iter()
                    .any(|m| m.name.as_ref() == "Extra"),
                "apply_studio_menus must sync updated menus into GlobalState::app_menus"
            );
            window.render_frame(cx);
        })
        .expect("render Linux topbar with AppMenuBar and reload menus");
    }
}
