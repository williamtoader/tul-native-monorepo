use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, rgba, AppContext, Context, CursorStyle, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, Theme as TulTheme, ThemeId};

use crate::studio::commands::{
    all_commands, effective_shortcut, find_command, find_keybinding_conflicts,
    format_shortcut_display, is_customized, keystroke_to_binding_string,
};
use crate::studio::lsp::{LspKind, LspServerStatus};
use crate::studio::panels::{
    panel_toolbar, section_heading, segmented_item, segmented_track,
};
use crate::studio::settings::StudioSettings;
use crate::studio::state::StudioState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCategory {
    All,
    Appearance,
    Editor,
    Completions,
    Keybindings,
    Debugger,
    Plugins,
}

impl SettingsCategory {
    const ALL: &'static [Self] = &[
        Self::All,
        Self::Appearance,
        Self::Editor,
        Self::Completions,
        Self::Debugger,
        Self::Plugins,
        Self::Keybindings,
    ];

    fn id_suffix(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Appearance => "appearance",
            Self::Editor => "editor",
            Self::Completions => "completions",
            Self::Keybindings => "keybindings",
            Self::Debugger => "debugger",
            Self::Plugins => "plugins",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
            Self::Completions => "LSP",
            Self::Keybindings => "Keybindings",
            Self::Debugger => "Debug & Run",
            Self::Plugins => "Plugins",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::All => IconName::Settings,
            Self::Appearance => IconName::Palette,
            Self::Editor => IconName::Code,
            Self::Completions => IconName::Sparkles,
            Self::Keybindings => IconName::Keyboard,
            Self::Debugger => IconName::Bug,
            Self::Plugins => IconName::Blocks,
        }
    }
}

pub struct SettingsPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    active_category: SettingsCategory,
    keybinding_search: Entity<InputState>,
    recording_command_id: Option<&'static str>,
    editing_command_id: Option<&'static str>,
    edit_shortcut_input: Entity<InputState>,
    terminal_font_input: Entity<InputState>,
    installed_terminal_fonts: Vec<String>,
    all_installed_fonts: Vec<String>,
    edit_error: Option<String>,
    editing_run_cfg_id: Option<String>,
    run_cfg_kind: String,
    run_cfg_name_input: Entity<InputState>,
    run_cfg_target_input: Entity<InputState>,
    run_cfg_args_input: Entity<InputState>,
    run_cfg_before_input: Entity<InputState>,
    last_category_seq: u64,
    scroll_handle: gpui_kit::ScrollHandle,
    focus_handle: FocusHandle,
}

impl SettingsPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let chrome_domain = studio.read(cx).chrome_domain.clone();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();

        let keybinding_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings, plugins, run configs, keybindings…")
        });
        cx.subscribe(&keybinding_search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();

        let edit_shortcut_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("e.g. secondary-shift-p, ctrl-space, f8")
        });
        cx.subscribe(&edit_shortcut_input, |this: &mut Self, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let val = state.read(cx).value().to_string();
                this.commit_manual_edit(val, cx);
            }
        })
        .detach();

        let all_installed_fonts = cx.text_system().all_font_names();
        let installed_terminal_fonts =
            StudioSettings::discover_terminal_font_presets(&all_installed_fonts);
        let current_term_font = StudioSettings::resolve_installed_terminal_font(
            &studio.read(cx).settings.terminal_font_family,
            &all_installed_fonts,
        );
        let terminal_font_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("e.g. Meslo LG S for Powerline");
            st.set_value(current_term_font, window, cx);
            st
        });
        let st_term_font_enter = studio.clone();
        cx.subscribe(&terminal_font_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let val = state.read(cx).value().trim().to_string();
                if !val.is_empty() {
                    st_term_font_enter.update(cx, |s, cx| {
                        s.update_settings(|cfg| cfg.terminal_font_family = val, cx);
                    });
                }
            }
        })
        .detach();

        let run_cfg_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Configuration name (e.g. Build & Run)"));
        let run_cfg_target_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Program / Binary path / Comma-separated child IDs")
        });
        let run_cfg_args_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Space-separated args (optional)")
        });
        let run_cfg_before_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Before launch IDs (comma-separated, optional)")
        });

        let (initial_category, initial_cat_seq) = {
            let s = studio.read(cx);
            let cat = if s.settings_requested_category.as_deref() == Some("debugger") {
                SettingsCategory::Debugger
            } else {
                SettingsCategory::All
            };
            (cat, s.settings_category_seq)
        };

        Self {
            ctx,
            studio,
            active_category: initial_category,
            keybinding_search,
            recording_command_id: None,
            editing_command_id: None,
            edit_shortcut_input,
            terminal_font_input,
            installed_terminal_fonts,
            all_installed_fonts,
            edit_error: None,
            editing_run_cfg_id: None,
            run_cfg_kind: "shell".to_string(),
            run_cfg_name_input,
            run_cfg_target_input,
            run_cfg_args_input,
            run_cfg_before_input,
            last_category_seq: initial_cat_seq,
            scroll_handle: gpui_kit::ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    fn load_run_cfg_into_form(
        &mut self,
        cfg: &crate::studio::run_configs::RunConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::studio::run_configs::RunConfigKind;
        self.editing_run_cfg_id = Some(cfg.id.clone());
        let (kind, target, args) = match &cfg.kind {
            RunConfigKind::Shell { program, args, .. } => {
                ("shell".to_string(), program.clone(), args.join(" "))
            }
            RunConfigKind::Debug { binary, args, .. } => {
                ("debug".to_string(), binary.clone(), args.join(" "))
            }
            RunConfigKind::DebugPlugin { plugin_id, mode, .. } => {
                ("debug_plugin".to_string(), plugin_id.clone(), mode.clone())
            }
            RunConfigKind::Compound { configs, .. } => {
                ("compound".to_string(), configs.join(", "), String::new())
            }
        };
        self.run_cfg_kind = kind;
        let before = cfg.before_launch.join(", ");
        let name = cfg.name.clone();
        self.run_cfg_name_input
            .update(cx, |st, cx| st.set_value(name, window, cx));
        self.run_cfg_target_input
            .update(cx, |st, cx| st.set_value(target, window, cx));
        self.run_cfg_args_input
            .update(cx, |st, cx| st.set_value(args, window, cx));
        self.run_cfg_before_input
            .update(cx, |st, cx| st.set_value(before, window, cx));
        cx.notify();
    }

    fn clear_run_cfg_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_run_cfg_id = None;
        self.run_cfg_kind = "shell".to_string();
        self.run_cfg_name_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.run_cfg_target_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.run_cfg_args_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.run_cfg_before_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        cx.notify();
    }

    fn save_run_cfg_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::studio::run_configs::{RunConfig, RunConfigKind};
        let name = self.run_cfg_name_input.read(cx).value().trim().to_string();
        let target = self
            .run_cfg_target_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let args_raw = self.run_cfg_args_input.read(cx).value().trim().to_string();
        let before_raw = self
            .run_cfg_before_input
            .read(cx)
            .value()
            .trim()
            .to_string();

        if name.is_empty() || target.is_empty() {
            return;
        }

        let id = self.editing_run_cfg_id.clone().unwrap_or_else(|| {
            let slug: String = name
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            slug.trim_matches('-').to_string()
        });
        if id.is_empty() {
            return;
        }

        let args: Vec<String> = args_raw
            .split_whitespace()
            .map(ToString::to_string)
            .collect();
        let before_launch: Vec<String> = before_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let kind = match self.run_cfg_kind.as_str() {
            "debug" => RunConfigKind::Debug {
                binary: target,
                args,
                cwd: None,
                stop_on_entry: false,
            },
            "compound" => RunConfigKind::Compound {
                configs: target
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                parallel: false,
            },
            _ => RunConfigKind::Shell {
                program: target,
                args,
                cwd: None,
                env: std::collections::BTreeMap::new(),
            },
        };

        let cfg = RunConfig {
            id,
            name,
            kind,
            before_launch,
        };
        self.studio
            .update(cx, |s, cx| s.upsert_run_config(cfg, cx));
        self.clear_run_cfg_form(window, cx);
    }

    fn commit_manual_edit(&mut self, raw: String, cx: &mut Context<Self>) {
        let Some(cmd_id) = self.editing_command_id else {
            return;
        };
        let res = self
            .studio
            .update(cx, |s, cx| s.set_custom_keybinding(cmd_id, raw, cx));
        match res {
            Ok(()) => {
                self.editing_command_id = None;
                self.edit_error = None;
            }
            Err(err) => {
                self.edit_error = Some(err);
            }
        }
        cx.notify();
    }

    fn setting_switch_row(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        checked: bool,
        theme: &TulTheme,
        on_toggle: impl Fn(bool, &mut StudioState, &mut Context<StudioState>) + 'static,
    ) -> impl IntoElement {
        let studio = self.studio.clone();
        div()
            .flex_none()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(description),
                    ),
            )
            .child(
                div().flex_none().child(
                    Switch::new(id)
                        .label(title)
                        .checked(checked)
                        .on_change(move |val, _window, cx| {
                            let next = *val;
                            studio.update(cx, |s, cx| on_toggle(next, s, cx));
                        }),
                ),
            )
    }

    fn render_appearance(
        &self,
        settings: &StudioSettings,
        theme: &TulTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current_theme = settings.theme_id();
        let font_size = settings.clamped_font_size();
        let (plugin_themes, active_plugin_theme_id) = {
            let s = self.studio.read(cx);
            let list: Vec<(String, tul_plugin_abi::ThemeContribution)> = s
                .plugin_manager
                .lock()
                .map(|g| {
                    g.all_themes()
                        .into_iter()
                        .map(|(pid, t)| (pid.to_string(), t.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let active_id = s.active_plugin_theme.as_ref().map(|t| t.id.clone());
            (list, active_id)
        };

        let mut cards = div()
            .flex_none()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0));

        for &tid in &ThemeId::ALL {
            let preview = TulTheme::from_id(tid);
            let active = active_plugin_theme_id.is_none() && tid == current_theme;
            let studio = self.studio.clone();
            cards = cards.child(
                div()
                    .id(SharedString::from(format!("settings-theme-{}", tid.css_class())))
                    .flex_none()
                    .w(px(190.0))
                    .p(px(10.0))
                    .rounded(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(preview.bg_base)
                    .border_1()
                    .border_color(if active { theme.accent } else { theme.border })
                    .on_click(move |_, _, cx| {
                        studio.update(cx, |s, cx| s.apply_theme(tid, cx));
                    })
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .rounded(px(3.0))
                                            .bg(preview.bg_panel)
                                            .border_1()
                                            .border_color(preview.border),
                                    )
                                    .child(
                                        div()
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .rounded(px(3.0))
                                            .bg(preview.accent),
                                    )
                                    .child(
                                        div()
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .rounded(px(3.0))
                                            .bg(preview.text_primary),
                                    ),
                            )
                            .child(if active {
                                Tag::info().outline().child("Active")
                            } else {
                                Tag::secondary().outline().child("Select")
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(preview.text_primary)
                            .child(tid.display_name()),
                    ),
            );
        }

        let st_dec = self.studio.clone();
        let st_inc = self.studio.clone();
        let st_rst = self.studio.clone();

        let mut appearance = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(section_heading("COLOR THEME", theme))
                    .child(cards),
            );

        if !plugin_themes.is_empty() {
            let mut plugin_cards = div()
                .flex_none()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0));

            for (pid, contrib) in plugin_themes {
                let preview = crate::studio::panels::theme_from_contribution(&contrib);
                let active = active_plugin_theme_id.as_deref() == Some(contrib.id.as_str());
                let studio = self.studio.clone();
                let contrib_click = contrib.clone();
                plugin_cards = plugin_cards.child(
                    div()
                        .id(SharedString::from(format!(
                            "settings-plugin-theme-{}",
                            contrib.id
                        )))
                        .flex_none()
                        .w(px(190.0))
                        .p(px(10.0))
                        .rounded(px(7.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(preview.bg_base)
                        .border_1()
                        .border_color(if active { theme.accent } else { theme.border })
                        .on_click(move |_, _, cx| {
                            studio.update(cx, |s, cx| s.apply_plugin_theme(&contrib_click, cx));
                        })
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(12.0))
                                                .rounded(px(3.0))
                                                .bg(preview.bg_panel)
                                                .border_1()
                                                .border_color(preview.border),
                                        )
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(12.0))
                                                .rounded(px(3.0))
                                                .bg(preview.accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(12.0))
                                                .rounded(px(3.0))
                                                .bg(preview.text_primary),
                                        ),
                                )
                                .child(if active {
                                    Tag::info().outline().child("Active")
                                } else {
                                    Tag::secondary().outline().child("Select")
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(preview.text_primary)
                                        .child(contrib.name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(preview.text_secondary)
                                        .child(pid),
                                ),
                        ),
                );
            }

            appearance = appearance.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(section_heading("PLUGIN THEMES", theme))
                    .child(plugin_cards),
            );
        }

        appearance
            .child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child("Editor Font Size"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child("Applies immediately to File Editor and Script Editor."),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("settings-font-dec")
                                    .outline()
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label("-")
                                    .on_click(move |_, _, cx| {
                                        st_dec.update(cx, |s, cx| {
                                            s.update_settings(
                                                |cfg| {
                                                    cfg.editor_font_size =
                                                        (cfg.editor_font_size - 1.0).clamp(10.0, 24.0);
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .min_w(px(46.0))
                                    .text_center()
                                    .text_size(px(12.0))
                                    .font_family(theme.mono_font_family.clone())
                                    .child(format!("{font_size:.0} px")),
                            )
                            .child(
                                Button::new("settings-font-inc")
                                    .outline()
                                    .xsmall()
                                    .label("+")
                                    .on_click(move |_, _, cx| {
                                        st_inc.update(cx, |s, cx| {
                                            s.update_settings(
                                                |cfg| {
                                                    cfg.editor_font_size =
                                                        (cfg.editor_font_size + 1.0).clamp(10.0, 24.0);
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("settings-font-reset")
                                    .ghost()
                                    .xsmall()
                                    .label("Reset")
                                    .on_click(move |_, _, cx| {
                                        st_rst.update(cx, |s, cx| {
                                            s.update_settings(
                                                |cfg| cfg.editor_font_size = 13.0,
                                                cx,
                                            );
                                        });
                                    }),
                            ),
                    ),
            )
            .child(self.render_terminal_font_card(settings, theme))
            .child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Settings File"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.text_secondary)
                            .child(StudioSettings::default_path().display().to_string()),
                    ),
            )
    }

    fn render_editor(&self, settings: &StudioSettings, theme: &TulTheme) -> impl IntoElement {
        let mut tab_track = segmented_track(theme);
        for size in [2usize, 4, 8] {
            let st = self.studio.clone();
            let active = settings.default_tab_size == size;
            tab_track = tab_track.child(
                segmented_item(
                    SharedString::from(format!("settings-tab-size-{size}")),
                    format!("{size}"),
                    None,
                    active,
                )
                .min_w(px(22.0))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.update_settings(|cfg| cfg.default_tab_size = size, cx);
                    });
                }),
            );
        }

        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("EDITOR PREFERENCES", theme))
            .child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Tab Size"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child("Number of spaces per indentation stop."),
                            ),
                    )
                    .child(tab_track),
            )
            .child(self.setting_switch_row(
                "settings-sw-hard-tabs",
                "Indent Using Hard Tabs",
                "Insert tab characters (`\\t`) instead of spaces when pressing Tab.",
                settings.hard_tabs,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.hard_tabs = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-soft-wrap",
                "Soft Wrap Lines",
                "Wrap long source lines at the editor viewport boundary.",
                settings.soft_wrap,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.soft_wrap = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-line-numbers",
                "Show Line Numbers",
                "Display line numbers and breakpoint gutter column.",
                settings.line_numbers,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.line_numbers = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-folding",
                "Code Folding",
                "Show fold controls for blocks and functions in the gutter.",
                settings.folding,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.folding = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-indent-guides",
                "Indent Guides",
                "Render subtle vertical indentation guide lines.",
                settings.indent_guides,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.indent_guides = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-auto-close",
                "Auto-Close Brackets & Quotes",
                "Automatically insert matching `)`, `]`, `}`, and quote pairs.",
                settings.auto_close_brackets,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.auto_close_brackets = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-smart-indent",
                "Smart Auto-Indentation",
                "Maintain and adjust indentation automatically on new lines.",
                settings.smart_indent,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.smart_indent = v, cx),
            ))
    }

    fn lsp_status_card(
        &self,
        kind: LspKind,
        status: LspServerStatus,
        theme: &TulTheme,
    ) -> impl IntoElement {
        let st_retry = self.studio.clone();
        let st_install = self.studio.clone();
        let (badge, detail) = match status {
            LspServerStatus::Ready(name) => (
                Tag::success().outline().child(format!("Ready · {name}")),
                "Connected and streaming diagnostics and completions.".to_string(),
            ),
            LspServerStatus::Starting => (
                Tag::info().outline().child("Starting…"),
                "Initializing language server workspace index.".to_string(),
            ),
            LspServerStatus::Unavailable(msg) => (
                Tag::warning().outline().child("Fallback Mode"),
                msg,
            ),
            LspServerStatus::Error(msg) => (
                Tag::danger().outline().child("Error"),
                msg,
            ),
            LspServerStatus::Stopped => (
                Tag::secondary().outline().child("Idle"),
                "Starts automatically when a matching file is opened.".to_string(),
            ),
        };

        let kind_retry = kind.clone();
        let mut actions = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                Button::new(SharedString::from(format!(
                    "settings-lsp-retry-{}",
                    kind.label()
                )))
                .outline()
                .xsmall()
                .icon(IconName::RefreshCw)
                .label("Restart")
                .on_click(move |_, _, cx| {
                    st_retry
                        .read(cx)
                        .lsp_manager
                        .clone()
                        .retry(kind_retry.clone());
                }),
            );

        if kind == LspKind::Rust {
            actions = actions.child(
                Button::new("settings-lsp-install-ra")
                    .ghost()
                    .xsmall()
                    .label("Install rust-analyzer")
                    .on_click(move |_, _, cx| {
                        st_install
                            .read(cx)
                            .lsp_manager
                            .clone()
                            .install_rust_analyzer();
                    }),
            );
        }

        div()
            .flex_none()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(kind.label().to_string()),
                            )
                            .child(badge),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(detail),
                    ),
            )
            .child(actions)
    }

    fn render_completions(
        &self,
        settings: &StudioSettings,
        rust_status: LspServerStatus,
        ts_status: LspServerStatus,
        go_status: LspServerStatus,
        theme: &TulTheme,
    ) -> impl IntoElement {
        let manual_shortcut = find_command("editor.trigger_completions")
            .and_then(|c| effective_shortcut(c, settings))
            .map(|s| format_shortcut_display(&s))
            .unwrap_or_else(|| "Unbound".to_string());

        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("CODE COMPLETIONS", theme))
            .child(self.setting_switch_row(
                "settings-sw-auto-comp",
                "Auto-Trigger Completions While Typing",
                "Open suggestion popup automatically on identifier characters, `.`, and `::`.",
                settings.auto_completions,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.auto_completions = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-lsp-enabled",
                "External Language Server Completions (LSP)",
                "Query rust-analyzer and typescript-language-server alongside built-in intelligence.",
                settings.lsp_enabled,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.lsp_enabled = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-buf-words",
                "Buffer-Word Completions",
                "Include identifiers from the open file across Rust, TypeScript, JSON, TOML, Markdown, and plain text.",
                settings.buffer_word_completions,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.buffer_word_completions = v, cx),
            ))
            .child(
                div()
                    .flex_none()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child(format!(
                        "Manual trigger shortcut: {manual_shortcut} (customizable in Keybindings)"
                    )),
            )
            .child(div().flex_none().pt(px(4.0)).child(section_heading("LANGUAGE SERVERS", theme)))
            .child(self.lsp_status_card(LspKind::Rust, rust_status, theme))
            .child(self.lsp_status_card(LspKind::TypeScript, ts_status, theme))
            .child(self.lsp_status_card(LspKind::Go, go_status, theme))
    }

    fn render_keybindings(
        &self,
        settings: &StudioSettings,
        theme: &TulTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self
            .keybinding_search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let conflicts: HashMap<String, Vec<&'static str>> = find_keybinding_conflicts(settings);
        let st_reset_all = self.studio.clone();

        let filtered: Vec<_> = all_commands()
            .iter()
            .filter(|spec| {
                if query.is_empty() {
                    return true;
                }
                let eff = effective_shortcut(spec, settings).unwrap_or_default();
                let disp = if eff.is_empty() {
                    "unbound".to_string()
                } else {
                    format_shortcut_display(&eff).to_ascii_lowercase()
                };
                spec.title.to_ascii_lowercase().contains(&query)
                    || spec.id.to_ascii_lowercase().contains(&query)
                    || spec.category.label().to_ascii_lowercase().contains(&query)
                    || eff.to_ascii_lowercase().contains(&query)
                    || disp.contains(&query)
            })
            .collect();

        let mut container = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("CUSTOM KEYBINDINGS", theme))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        Tag::secondary()
                            .outline()
                            .child(format!("{} commands", filtered.len())),
                    )
                    .child(
                        Button::new("settings-kb-reset-all")
                            .outline()
                            .xsmall()
                            .icon(IconName::RotateCcw)
                            .label("Reset All Keybindings")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.recording_command_id = None;
                                this.editing_command_id = None;
                                this.edit_error = None;
                                st_reset_all.update(cx, |s, cx| s.reset_all_keybindings(cx));
                            })),
                    ),
            );

        if !conflicts.is_empty() {
            container = container.child(
                div()
                    .flex_none()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(rgba(0xf59e0b1a))
                    .border_1()
                    .border_color(rgba(0xf59e0b55))
                    .text_size(px(11.5))
                    .text_color(rgb(0xfbbf24))
                    .child(format!(
                        "⚠ {} command(s) share conflicting shortcuts with another command in the same context.",
                        conflicts.len()
                    )),
            );
        }

        for (idx, spec) in filtered.into_iter().enumerate() {
            let eff = effective_shortcut(spec, settings);
            let customized = is_customized(spec, settings);
            let conflict_list = conflicts.get(spec.id);
            let is_recording = self.recording_command_id == Some(spec.id);
            let is_editing = self.editing_command_id == Some(spec.id);
            let cmd_id = spec.id;

            let shortcut_pill = if is_recording {
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(theme.accent)
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.bg_base)
                    .child("Press keys (Esc cancel, ⌫ unbind)…")
            } else if let Some(ref sc) = eff {
                let is_conflict = conflict_list.is_some();
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(theme.bg_base)
                    .border_1()
                    .border_color(if is_conflict {
                        rgb(0xf59e0b).into()
                    } else if customized {
                        theme.accent
                    } else {
                        theme.border
                    })
                    .text_size(px(11.0))
                    .font_family(theme.mono_font_family.clone())
                    .text_color(if is_conflict {
                        rgb(0xfbbf24).into()
                    } else {
                        theme.text_primary
                    })
                    .child(format_shortcut_display(sc))
            } else {
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(theme.bg_base)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(11.0))
                    .text_color(theme.text_secondary)
                    .child("Unbound")
            };

            let st_unbind = self.studio.clone();
            let st_reset = self.studio.clone();
            let current_raw = eff.clone().unwrap_or_default();

            let mut row = div()
                .id(SharedString::from(format!("settings-kb-row-{idx}")))
                .flex_none()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(if conflict_list.is_some() {
                    rgba(0xf59e0b66).into()
                } else {
                    theme.border
                })
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(Tag::secondary().outline().child(spec.category.label()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text_primary)
                                                .child(spec.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_family(theme.mono_font_family.clone())
                                                .text_color(theme.text_secondary)
                                                .child(spec.id),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(shortcut_pill)
                                .child(
                                    if is_recording {
                                        Button::new(SharedString::from(format!("kb-rec-{idx}")))
                                            .primary()
                                            .xsmall()
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.recording_command_id = None;
                                                cx.notify();
                                            }))
                                    } else {
                                        Button::new(SharedString::from(format!("kb-rec-{idx}")))
                                            .outline()
                                            .xsmall()
                                            .label("Record")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.editing_command_id = None;
                                                this.edit_error = None;
                                                this.recording_command_id = Some(cmd_id);
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }))
                                    },
                                )
                                .child(
                                    Button::new(SharedString::from(format!("kb-edit-{idx}")))
                                        .ghost()
                                        .xsmall()
                                        .label("Edit")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.recording_command_id = None;
                                            this.edit_error = None;
                                            if this.editing_command_id == Some(cmd_id) {
                                                this.editing_command_id = None;
                                            } else {
                                                this.editing_command_id = Some(cmd_id);
                                                let seed = current_raw.clone();
                                                this.edit_shortcut_input.update(cx, |inp, cx| {
                                                    inp.set_value(seed, window, cx);
                                                    inp.focus(window, cx);
                                                });
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("kb-unbind-{idx}")))
                                        .ghost()
                                        .xsmall()
                                        .label("Unbind")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.recording_command_id = None;
                                            this.editing_command_id = None;
                                            st_unbind.update(cx, |s, cx| {
                                                let _ = s.set_custom_keybinding(
                                                    cmd_id,
                                                    String::new(),
                                                    cx,
                                                );
                                            });
                                        })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("kb-reset-{idx}")))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::RotateCcw)
                                        .tooltip("Restore default keybinding")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.recording_command_id = None;
                                            this.editing_command_id = None;
                                            st_reset.update(cx, |s, cx| s.reset_keybinding(cmd_id, cx));
                                        })),
                                ),
                        ),
                );

            if let Some(other_ids) = conflict_list {
                row = row.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(0xfbbf24))
                        .child(format!("Conflicts with: {}", other_ids.join(", "))),
                );
            }

            if is_editing {
                let edit_bar = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.edit_shortcut_input).xsmall()))
                    .child(
                        Button::new(SharedString::from(format!("kb-save-{idx}")))
                            .primary()
                            .xsmall()
                            .label("Save")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let val = this.edit_shortcut_input.read(cx).value().to_string();
                                this.commit_manual_edit(val, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("kb-cancel-{idx}")))
                            .ghost()
                            .xsmall()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editing_command_id = None;
                                this.edit_error = None;
                                cx.notify();
                            })),
                    );
                row = row.child(edit_bar);
                if let Some(ref err) = self.edit_error {
                    row = row.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(0xfca5a5))
                            .child(err.clone()),
                    );
                }
            }

            container = container.child(row);
        }

        container
    }

    fn render_debugger(&self, settings: &StudioSettings, theme: &TulTheme) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("DEBUGGER DEFAULTS", theme))
            .child(self.setting_switch_row(
                "settings-sw-stop-entry",
                "Stop on Entry by Default",
                "Automatically pause at program entry when starting a new Rust debug session.",
                settings.debug_stop_on_entry,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.debug_stop_on_entry = v, cx),
            ))
            .child(self.setting_switch_row(
                "settings-sw-auto-open-dbg",
                "Auto-Open Debugger Panel on Launch",
                "Focus the Debugger panel whenever starting or launching a target under lldb-dap.",
                settings.auto_open_debugger,
                theme,
                |v, s, cx| s.update_settings(|cfg| cfg.auto_open_debugger = v, cx),
            ))
    }

    fn render_plugins(&self, theme: &TulTheme, cx: &mut Context<Self>) -> impl IntoElement {
        let pm = self.studio.read(cx).plugin_manager.clone();
        let (manifests, errors) = {
            let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
            let manifests: Vec<_> = guard
                .plugins
                .values()
                .map(|p| p.manifest().clone())
                .collect();
            let errors: Vec<(String, String)> = guard
                .load_errors
                .iter()
                .map(|(p, e)| (p.display().to_string(), e.clone()))
                .collect();
            (manifests, errors)
        };

        let st_reload_all = self.studio.clone();
        let mut container = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(section_heading("LOADED WASM PLUGINS", theme))
                    .child(
                        Button::new("settings-plugins-reload-all")
                            .xsmall()
                            .outline()
                            .icon(IconName::RotateCcw)
                            .label("Reload All")
                            .on_click(move |_, _, cx| {
                                st_reload_all.update(cx, |s, cx| {
                                    let _ = s.reload_plugins(None, false, cx);
                                });
                            }),
                    ),
            );

        if manifests.is_empty() && errors.is_empty() {
            container = container.child(
                div()
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child("No WASM plugins found in ./plugins/ (or TUL_PLUGINS_DIR)."),
            );
        }

        for m in manifests {
            let mut perms = Vec::new();
            if m.permissions.themes {
                perms.push("themes".to_string());
            }
            if m.permissions.settings {
                perms.push("settings".to_string());
            }
            if m.permissions.menus {
                perms.push("menus".to_string());
            }
            if m.permissions.panels {
                perms.push("panels".to_string());
            }
            if !m.permissions.tool_runners.is_empty() {
                perms.push(format!("tools:[{}]", m.permissions.tool_runners.join(",")));
            }

            let mut card = div()
                .flex_none()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(format!("{} v{}", m.name, m.version)),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(perms.join(" • ")),
                        ),
                );

            let mut actions_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
            {
                let pid = m.id.clone();
                let st = self.studio.clone();
                actions_row = actions_row.child(
                    Button::new(SharedString::from(format!(
                        "settings-plugin-debug-native-{pid}"
                    )))
                    .xsmall()
                    .outline()
                    .label("Debug Native")
                    .tooltip("Build native debug binary and start Tier 2 debug proxy")
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.build_and_debug_native_plugin(&pid, cx);
                        });
                    }),
                );
                let pid_sb = m.id.clone();
                let st_sb = self.studio.clone();
                actions_row = actions_row.child(
                    Button::new(SharedString::from(format!(
                        "settings-plugin-debug-sandbox-{pid_sb}"
                    )))
                    .xsmall()
                    .outline()
                    .label("Debug Native (Sandbox)")
                    .tooltip("Build native debug binary and debug against a separate Sandbox IDE Host")
                    .on_click(move |_, _, cx| {
                        st_sb.update(cx, |s, cx| {
                            s.build_and_debug_native_plugin_in_sandbox(&pid_sb, cx);
                        });
                    }),
                );
            }
            if !m.themes.is_empty() || !m.panels.is_empty() {
                for th in m.themes {
                    let th_clone = th.clone();
                    let st = self.studio.clone();
                    actions_row = actions_row.child(
                        Button::new(SharedString::from(format!("plugin-theme-{}-{}", m.id, th.id)))
                            .xsmall()
                            .outline()
                            .label(format!("Apply Theme: {}", th.name))
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.apply_plugin_theme(&th_clone, cx));
                            }),
                    );
                }
                for pan in m.panels {
                    let pid = m.id.clone();
                    let pan_id = pan.id.clone();
                    let pan_title = pan.title.clone();
                    let st = self.studio.clone();
                    actions_row = actions_row.child(
                        Button::new(SharedString::from(format!("plugin-open-{pid}-{pan_id}")))
                            .xsmall()
                            .primary()
                            .label(format!("Open {}", pan.title))
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.open_plugin_panel(&pid, &pan_id, &pan_title, cx));
                            }),
                    );
                }
                let pid_reload = m.id.clone();
                let st_reload = self.studio.clone();
                actions_row = actions_row.child(
                    Button::new(SharedString::from(format!("plugin-reload-{pid_reload}")))
                        .xsmall()
                        .outline()
                        .icon(IconName::RotateCcw)
                        .label("Reload")
                        .on_click(move |_, _, cx| {
                            st_reload.update(cx, |s, cx| {
                                let _ = s.reload_plugins(Some(&pid_reload), false, cx);
                            });
                        }),
                );
                card = card.child(actions_row);
            }

            container = container.child(card);
        }

        for (path, err) in errors {
            container = container.child(
                div()
                    .flex_none()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(rgb(0xef4444))
                    .text_size(px(11.0))
                    .text_color(rgb(0xfca5a5))
                    .child(format!("{path}: {err}")),
            );
        }

        container
    }

    fn render_terminal_font_card(&self, settings: &StudioSettings, theme: &TulTheme) -> impl IntoElement {
        let term_size = settings.clamped_terminal_font_size();
        let resolved_font = StudioSettings::resolve_installed_terminal_font(
            &settings.terminal_font_family,
            &self.all_installed_fonts,
        );
        let st_dec = self.studio.clone();
        let st_inc = self.studio.clone();

        let mut preset_row = div().flex().flex_row().flex_wrap().gap(px(4.0));
        for font in &self.installed_terminal_fonts {
            let active = resolved_font.eq_ignore_ascii_case(font);
            let st_preset = self.studio.clone();
            let font_input = self.terminal_font_input.clone();
            let font_owned = font.clone();
            let btn = Button::new(SharedString::from(format!(
                "settings-term-font-preset-{}",
                font.to_ascii_lowercase().replace(' ', "-")
            )))
            .xsmall()
            .label(font.clone());
            let btn = if active { btn.primary() } else { btn.ghost() };
            preset_row = preset_row.child(btn.on_click(move |_, window, cx| {
                let f = font_owned.clone();
                let f_input = f.clone();
                st_preset.update(cx, |s, cx| {
                    s.update_settings(|cfg| cfg.terminal_font_family = f, cx);
                });
                font_input.update(cx, |inp, cx| inp.set_value(f_input, window, cx));
            }));
        }

        div()
            .flex_none()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child("Terminal Font (Powerlevel10k / Nerd Fonts)"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child(format!(
                                        "Active: {resolved_font} @ {term_size:.1} px"
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("settings-term-font-dec")
                                    .outline()
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label("-")
                                    .on_click(move |_, _, cx| {
                                        st_dec.update(cx, |s, cx| {
                                            s.update_settings(
                                                |cfg| {
                                                    cfg.terminal_font_size =
                                                        (cfg.terminal_font_size - 0.5).clamp(9.0, 24.0);
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .min_w(px(50.0))
                                    .text_center()
                                    .text_size(px(12.0))
                                    .font_family(theme.mono_font_family.clone())
                                    .child(format!("{term_size:.1} px")),
                            )
                            .child(
                                Button::new("settings-term-font-inc")
                                    .outline()
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label("+")
                                    .on_click(move |_, _, cx| {
                                        st_inc.update(cx, |s, cx| {
                                            s.update_settings(
                                                |cfg| {
                                                    cfg.terminal_font_size =
                                                        (cfg.terminal_font_size + 0.5).clamp(9.0, 24.0);
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            ),
                    ),
            )
            .child(preset_row)
            .child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(rgb(0x0b0f17))
                    .font_family(SharedString::from(resolved_font.clone()))
                    .text_size(px(term_size))
                    .text_color(rgb(0xe2e8f0))
                    .child("   main   ~/tul-rust  ✓ "),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.terminal_font_input).xsmall()),
                    )
                    .child({
                        let font_input = self.terminal_font_input.clone();
                        let st_apply = self.studio.clone();
                        Button::new("settings-term-font-apply")
                            .outline()
                            .xsmall()
                            .label("Apply Font")
                            .on_click(move |_, _, cx| {
                                let val = font_input.read(cx).value().trim().to_string();
                                if !val.is_empty() {
                                    st_apply.update(cx, |s, cx| {
                                        s.update_settings(|cfg| cfg.terminal_font_family = val, cx);
                                    });
                                }
                            })
                    }),
            )
    }

    fn render_run_configs(&self, theme: &TulTheme, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::studio::run_configs::RunConfigKind;
        let (configs, active_id) = {
            let s = self.studio.read(cx);
            (
                s.run_configs.configs.clone(),
                s.run_configs.active_id.clone(),
            )
        };
        let st_reload = self.studio.clone();
        let mut container = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(section_heading("RUN & COMPOUND CONFIGURATIONS", theme))
                    .child(
                        Button::new("settings-run-cfg-reload")
                            .xsmall()
                            .outline()
                            .icon(IconName::RotateCcw)
                            .label("Reload")
                            .on_click(move |_, _, cx| {
                                st_reload.update(cx, |s, cx| s.reload_run_configs(cx));
                            }),
                    ),
            );

        let is_editing = self.editing_run_cfg_id.is_some();
        let kind_pills = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .children(["shell", "debug", "compound"].into_iter().map(|k| {
                let selected = self.run_cfg_kind == k;
                let label = match k {
                    "debug" => "Debug",
                    "compound" => "Compound",
                    _ => "Shell",
                };
                let mut btn = Button::new(SharedString::from(format!("settings-run-cfg-kind-{k}")))
                    .xsmall()
                    .label(label);
                btn = if selected { btn.primary() } else { btn.outline() };
                btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.run_cfg_kind = k.to_string();
                    cx.notify();
                }))
            }));

        let form_card = div()
            .w_full()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(if is_editing {
                                "Edit Run Configuration"
                            } else {
                                "Add Run Configuration"
                            }),
                    )
                    .child(kind_pills),
            )
            .child(Input::new(&self.run_cfg_name_input).xsmall())
            .child(Input::new(&self.run_cfg_target_input).xsmall())
            .child(Input::new(&self.run_cfg_args_input).xsmall())
            .child(Input::new(&self.run_cfg_before_input).xsmall())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Button::new("settings-run-cfg-save")
                            .xsmall()
                            .primary()
                            .label(if is_editing {
                                "Update Configuration"
                            } else {
                                "Save Configuration"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_run_cfg_form(window, cx);
                            })),
                    )
                    .child(
                        Button::new("settings-run-cfg-clear")
                            .xsmall()
                            .ghost()
                            .label("Clear")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_run_cfg_form(window, cx);
                            })),
                    ),
            );

        container = container.child(form_card);

        for cfg in configs {
            let is_active = active_id.as_deref() == Some(cfg.id.as_str());
            let (kind_label, summary) = match &cfg.kind {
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
                    ("Compound", format!("configs: {}", configs.join(", ")))
                }
            };
            let before_info = if cfg.before_launch.is_empty() {
                String::new()
            } else {
                format!(" · before: {}", cfg.before_launch.join(", "))
            };
            let st_active = self.studio.clone();
            let st_run = self.studio.clone();
            let st_del = self.studio.clone();
            let cfg_id_active = cfg.id.clone();
            let cfg_id_run = cfg.id.clone();
            let cfg_id_del = cfg.id.clone();
            let cfg_for_edit = cfg.clone();

            container = container.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(if is_active {
                        theme.bg_tab_active
                    } else {
                        theme.bg_panel
                    })
                    .border_1()
                    .border_color(if is_active {
                        theme.accent
                    } else {
                        theme.border
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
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
                                    .gap(px(6.0))
                                    .child(Tag::secondary().outline().child(kind_label))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_primary)
                                            .truncate()
                                            .child(format!("{} ({})", cfg.name, cfg.id)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(theme.text_secondary)
                                    .truncate()
                                    .child(format!("{summary}{before_info}")),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new(SharedString::from(format!(
                                    "settings-run-cfg-active-{}",
                                    cfg.id
                                )))
                                .xsmall()
                                .outline()
                                .label(if is_active { "Active" } else { "Select" })
                                .on_click(move |_, _, cx| {
                                    st_active.update(cx, |s, cx| {
                                        s.set_active_run_config(&cfg_id_active, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "settings-run-cfg-edit-{}",
                                    cfg.id
                                )))
                                .xsmall()
                                .ghost()
                                .label("Edit")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.load_run_cfg_into_form(&cfg_for_edit, window, cx);
                                })),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "settings-run-cfg-run-{}",
                                    cfg.id
                                )))
                                .xsmall()
                                .primary()
                                .label("Run")
                                .on_click(move |_, _, cx| {
                                    st_run.update(cx, |s, cx| {
                                        let _ = s.run_configuration(&cfg_id_run, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "settings-run-cfg-del-{}",
                                    cfg.id
                                )))
                                .xsmall()
                                .danger()
                                .outline()
                                .label("Delete")
                                .on_click(move |_, _, cx| {
                                    st_del.update(cx, |s, cx| {
                                        s.delete_run_config(&cfg_id_del, cx);
                                    });
                                }),
                            ),
                    ),
            );
        }

        container
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (settings, rust_status, ts_status, go_status, req_cat, cat_seq) = {
            let s = self.studio.read(cx);
            (
                s.settings.clone(),
                s.lsp_rust_status.clone(),
                s.lsp_ts_status.clone(),
                s.lsp_go_status.clone(),
                s.settings_requested_category.clone(),
                s.settings_category_seq,
            )
        };
        if cat_seq != self.last_category_seq {
            self.last_category_seq = cat_seq;
            if req_cat.as_deref() == Some("debugger") {
                self.active_category = SettingsCategory::Debugger;
            }
        }
        let query = self
            .keybinding_search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();

        let st_reset_all = self.studio.clone();
        let top_bar = div()
            .flex_none()
            .w_full()
            .px(px(14.0))
            .py(px(8.0))
            .bg(theme.bg_panel)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                panel_toolbar(&theme)
                    .w_full()
                    .min_w_0()
                    .gap(px(10.0))
                    .child(section_heading("SETTINGS", &theme))
                    .child(
                        div()
                            .id("settings-kb-search")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.keybinding_search).xsmall()),
                    )
                    .child(
                        Button::new("settings-reset-all")
                            .outline()
                            .xsmall()
                            .icon(IconName::RotateCcw)
                            .label("Reset All Defaults")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.recording_command_id = None;
                                this.editing_command_id = None;
                                this.edit_error = None;
                                st_reset_all.update(cx, |s, cx| s.reset_all_settings(cx));
                            })),
                    ),
            )
            .child({
                let mut pills = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.0));
                for &cat in SettingsCategory::ALL {
                    let active = self.active_category == cat;
                    let btn = Button::new(SharedString::from(format!(
                        "settings-nav-{}",
                        cat.id_suffix()
                    )))
                    .xsmall()
                    .icon(cat.icon())
                    .label(cat.label());
                    let btn = if active { btn.primary() } else { btn.ghost() };
                    pills = pills.child(btn.on_click(cx.listener(move |this, _, _, cx| {
                        this.active_category = cat;
                        this.recording_command_id = None;
                        this.editing_command_id = None;
                        cx.notify();
                    })));
                }
                pills
            });

        let mut body = div()
            .w_full()
            .max_w(px(900.0))
            .flex()
            .flex_col()
            .gap(px(18.0));

        let matches_section = |keywords: &str| -> bool {
            query.is_empty() || keywords.to_ascii_lowercase().contains(&query)
        };

        let show_all = self.active_category == SettingsCategory::All;
        if (show_all
            && matches_section("appearance theme dark light ui font terminal powerlevel10k nerd meslo"))
            || self.active_category == SettingsCategory::Appearance
        {
            body = body.child(self.render_appearance(&settings, &theme, cx));
        }
        if (show_all && matches_section("editor font tab size wrap minimap line numbers"))
            || self.active_category == SettingsCategory::Editor
        {
            body = body.child(self.render_editor(&settings, &theme));
        }
        if (show_all && matches_section("completions lsp rust-analyzer typescript gopls go"))
            || self.active_category == SettingsCategory::Completions
        {
            body = body.child(self.render_completions(&settings, rust_status, ts_status, go_status, &theme));
        }
        if (show_all && matches_section("debugger lldb stop entry run compound config"))
            || self.active_category == SettingsCategory::Debugger
        {
            body = body.child(self.render_run_configs(&theme, cx));
            body = body.child(self.render_debugger(&settings, &theme));
        }
        if (show_all && matches_section("plugins wasm acp theme panel reload"))
            || self.active_category == SettingsCategory::Plugins
        {
            body = body.child(self.render_plugins(&theme, cx));
        }
        if show_all || self.active_category == SettingsCategory::Keybindings {
            body = body.child(self.render_keybindings(&settings, &theme, cx));
        }

        let content = div()
            .id("settings-content-scroll")
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .child(body);

        div()
            .id("settings-panel")
            .test_support()
            .size_full()
            .bg(theme.bg_base)
            .text_color(theme.text_primary)
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _window, cx| {
                let Some(cmd_id) = this.recording_command_id else {
                    return;
                };
                cx.stop_propagation();
                let mods = &ev.keystroke.modifiers;
                let no_mods =
                    !mods.control && !mods.alt && !mods.shift && !mods.platform && !mods.function;
                let key = ev.keystroke.key.as_str();
                if no_mods && key == "escape" {
                    this.recording_command_id = None;
                    cx.notify();
                    return;
                }
                if no_mods && (key == "backspace" || key == "delete") {
                    this.studio.update(cx, |s, cx| {
                        let _ = s.set_custom_keybinding(cmd_id, String::new(), cx);
                    });
                    this.recording_command_id = None;
                    cx.notify();
                    return;
                }
                if let Some(binding_str) = keystroke_to_binding_string(&ev.keystroke) {
                    this.studio.update(cx, |s, cx| {
                        let _ = s.set_custom_keybinding(cmd_id, binding_str, cx);
                    });
                    this.recording_command_id = None;
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .child(top_bar)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Bounds, Entity, IntoElement, Render, Styled, WindowBounds, WindowOptions, div, point,
        px, size,
    };
    use tul_core::{ItemConfig, LayoutConfig, LayoutSettings};
    use tul_gpui::{ThemeId, WorkspaceModel, register_keybindings};

    use super::*;
    use crate::studio::StudioRootView;
    use crate::studio::commands::{OpenSettings, snapshot_base_keybindings};
    use crate::studio::menus::bind_studio_menu_handlers;
    use crate::studio::panels::sync_kit_theme;

    struct DummyPanel;

    impl Render for DummyPanel {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut Context<Self>,
        ) -> impl IntoElement {
            div().size_full().child("dummy")
        }
    }

    #[gpui_kit::test]
    fn settings_panel_renders_all_categories_and_palette_without_panicking(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let settings_panel: Arc<Mutex<Option<Entity<SettingsPanel>>>> = Arc::new(Mutex::new(None));
        let panel_slot = settings_panel.clone();

        let (window, studio) = cx.update(|cx| {
            gpui_kit::init(cx);
            register_keybindings(cx);
            snapshot_base_keybindings(cx);

            let studio = cx.new(StudioState::new);
            let initial_settings = studio.read(cx).settings.clone();
            let initial_theme = initial_settings.theme_id();
            sync_kit_theme(initial_theme, cx);
            crate::studio::apply_studio_keybindings_and_menus(&initial_settings, cx);
            bind_studio_menu_handlers(studio.clone(), cx);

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
                ws.set_theme(initial_theme, cx);
                ws.register_component("dummy", move |_ctx, _w, cx| {
                    cx.new(|_| DummyPanel).into()
                });
                let s = studio.clone();
                let slot = panel_slot.clone();
                ws.register_component("settings", move |ctx, w, cx| {
                    let st = s.clone();
                    let entity = cx.new(|cx| SettingsPanel::new(ctx, st, w, cx));
                    *slot.lock().expect("lock settings panel slot") = Some(entity.clone());
                    entity.into()
                });
                let _ = ws.load_layout(
                    LayoutConfig::from_root(ItemConfig::stack(vec![
                        ItemConfig::component("dummy", "Dummy"),
                    ])),
                    cx,
                );
            });

            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(0.0), px(0.0)),
                            size(px(1440.0), px(900.0)),
                        ))),
                        focus: true,
                        show: true,
                        ..Default::default()
                    },
                    |window, cx| {
                        let view = cx.new(|cx| {
                            StudioRootView::new(workspace.clone(), studio.clone(), window, cx)
                        });
                        cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
                    },
                )
                .expect("open headless studio window");
            (window, studio)
        });

        let handle: gpui_kit::AnyWindowHandle = window.into();

        // Render initial frame, dispatch OpenSettings action, and render SettingsPanel.
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_action(Box::new(OpenSettings), cx);
            window.render_frame(cx);
        })
        .expect("render initial frame and open settings");

        let panel = settings_panel
            .lock()
            .expect("lock settings panel slot")
            .clone()
            .expect("OpenSettings should construct SettingsPanel");

        // Render every Settings category plus Command Palette and deferred menu/keybinding sync.
        cx.update_window(handle, |_, window, cx| {
            for &cat in SettingsCategory::ALL {
                panel.update(cx, |p, cx| {
                    p.active_category = cat;
                    p.recording_command_id = None;
                    p.editing_command_id = None;
                    cx.notify();
                });
                window.render_frame(cx);
            }

            // Exercise keybinding recording & deferred refresh without overwriting user settings.json.
            panel.update(cx, |p, cx| {
                p.active_category = SettingsCategory::Keybindings;
                p.recording_command_id = Some("studio.open_settings");
                cx.notify();
            });
            window.render_frame(cx);

            studio.update(cx, |s, cx| {
                s.settings.set_theme_id(ThemeId::Cyber);
                s.settings
                    .keybindings
                    .insert("studio.open_settings".to_string(), "cmd-shift-,".to_string());
                s.schedule_menu_refresh(cx);
                s.schedule_keybindings_and_menus_refresh(cx);
                s.open_command_palette(cx);
                cx.notify();
            });
            window.render_frame(cx);
        })
        .expect("render all settings categories and command palette");

        // Drain immediate async tasks (including deferred menu/keybinding updates).
        cx.executor().run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            studio.update(cx, |s, cx| {
                s.close_command_palette(cx);
            });
            window.render_frame(cx);
        })
        .expect("render frame after closing command palette");
    }
}
