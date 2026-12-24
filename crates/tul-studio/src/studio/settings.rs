use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tul_gpui::ThemeId;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioSettings {
    pub theme: String,
    pub plugin_theme_id: Option<String>,
    pub editor_font_family: Option<String>,
    pub editor_font_size: f32,
    pub editor_line_height: f32,
    pub highlight_active_line: bool,
    pub terminal_font_family: String,
    pub terminal_font_size: f32,
    pub default_tab_size: usize,
    pub hard_tabs: bool,
    pub soft_wrap: bool,
    pub line_numbers: bool,
    pub folding: bool,
    pub indent_guides: bool,
    pub auto_close_brackets: bool,
    pub smart_indent: bool,
    pub auto_completions: bool,
    pub lsp_enabled: bool,
    pub buffer_word_completions: bool,
    pub debug_stop_on_entry: bool,
    pub auto_open_debugger: bool,
    pub mermaid_use_cli_fallback: bool,
    pub mermaid_cli_path: Option<String>,
    pub disabled_plugins: BTreeSet<String>,
    pub keybindings: BTreeMap<String, String>,
    pub recent_projects: Vec<PathBuf>,
    pub recent_files: Vec<PathBuf>,
}

impl Default for StudioSettings {
    fn default() -> Self {
        Self {
            theme: theme_id_to_slug(ThemeId::Orbit).to_string(),
            plugin_theme_id: None,
            editor_font_family: None,
            editor_font_size: 13.0,
            editor_line_height: 1.45,
            highlight_active_line: true,
            terminal_font_family: "Meslo LG S for Powerline".to_string(),
            terminal_font_size: 12.5,
            default_tab_size: 4,
            hard_tabs: false,
            soft_wrap: false,
            line_numbers: true,
            folding: true,
            indent_guides: true,
            auto_close_brackets: true,
            smart_indent: true,
            auto_completions: true,
            lsp_enabled: true,
            buffer_word_completions: true,
            debug_stop_on_entry: false,
            auto_open_debugger: true,
            mermaid_use_cli_fallback: false,
            mermaid_cli_path: None,
            disabled_plugins: BTreeSet::new(),
            keybindings: BTreeMap::new(),
            recent_projects: Vec::new(),
            recent_files: Vec::new(),
        }
    }
}

pub fn theme_id_to_slug(id: ThemeId) -> &'static str {
    match id {
        ThemeId::Orbit => "orbit",
        ThemeId::Executive => "executive",
        ThemeId::Nordic => "nordic",
        ThemeId::Cyber => "cyber",
        ThemeId::Light => "light",
        ThemeId::Retro => "retro",
    }
}

pub fn theme_id_from_slug(slug: &str) -> ThemeId {
    match slug.trim().to_ascii_lowercase().as_str() {
        "executive" => ThemeId::Executive,
        "nordic" => ThemeId::Nordic,
        "cyber" => ThemeId::Cyber,
        "light" => ThemeId::Light,
        "retro" => ThemeId::Retro,
        _ => ThemeId::Orbit,
    }
}

impl StudioSettings {
    pub fn theme_id(&self) -> ThemeId {
        theme_id_from_slug(&self.theme)
    }

    pub fn set_theme_id(&mut self, id: ThemeId) {
        self.theme = theme_id_to_slug(id).to_string();
    }

    pub fn clamped_font_size(&self) -> f32 {
        self.editor_font_size.clamp(10.0, 24.0)
    }

    pub fn clamped_editor_line_height(&self) -> f32 {
        self.editor_line_height.clamp(1.1, 2.2)
    }

    pub fn clamped_terminal_font_size(&self) -> f32 {
        self.terminal_font_size.clamp(9.0, 24.0)
    }

    pub fn record_recent_project(&mut self, path: PathBuf) {
        self.recent_projects.retain(|p| p != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(10);
    }

    pub fn record_recent_file(&mut self, path: PathBuf) {
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(12);
    }

    pub fn resolve_installed_editor_font(
        configured: Option<&str>,
        theme_mono: &str,
        available: &[String],
    ) -> String {
        let primary = configured
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(theme_mono);
        tul_gpui::resolve_mono_font(primary, available)
    }

    pub fn resolve_installed_terminal_font(configured: &str, available: &[String]) -> String {
        let fallback_default = tul_gpui::default_mono_font_fallback();
        let trimmed = configured.trim();
        if available.is_empty() {
            return if trimmed.is_empty() {
                fallback_default.to_string()
            } else {
                trimmed.to_string()
            };
        }
        if !trimmed.is_empty()
            && let Some(exact) = available.iter().find(|f| f.eq_ignore_ascii_case(trimmed))
        {
            return exact.clone();
        }
        const FALLBACKS: &[&str] = &[
            "MesloLGS NF",
            "Meslo LG S for Powerline",
            "Meslo LG M for Powerline",
            "Meslo LG L for Powerline",
            "JetBrainsMono Nerd Font",
            "JetBrainsMono NF",
            "Hack Nerd Font",
            "FiraCode Nerd Font",
            "CaskaydiaMono Nerd Font",
            "UbuntuMono Nerd Font",
            "DejaVuSansM Nerd Font",
            "Fira Mono for Powerline",
            "Source Code Pro for Powerline",
            "Roboto Mono for Powerline",
            "DejaVu Sans Mono for Powerline",
            "JetBrains Mono",
            "Fira Code",
            "Ubuntu Mono",
            "Adwaita Mono",
            "Noto Sans Mono",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Hack",
            "Source Code Pro",
            "IBM Plex Mono",
            "Cascadia Mono",
            "Droid Sans Mono",
            "Menlo",
            "Monaco",
            "Courier New",
        ];
        for cand in FALLBACKS {
            if let Some(found) = available.iter().find(|f| f.eq_ignore_ascii_case(cand)) {
                return found.clone();
            }
        }
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            fallback_default.to_string()
        }
    }

    pub fn discover_terminal_font_presets(available: &[String]) -> Vec<String> {
        let mut powerline_or_nerd = Vec::new();
        let mut standard_mono = Vec::new();
        for name in available {
            let lower = name.to_ascii_lowercase();
            let is_powerline = lower.contains("powerline")
                || lower.contains("nerd")
                || lower.ends_with(" nf")
                || lower.contains("meslo");
            if is_powerline {
                if !powerline_or_nerd.contains(name) {
                    powerline_or_nerd.push(name.clone());
                }
            } else if matches!(
                lower.as_str(),
                "menlo"
                    | "monaco"
                    | "hack"
                    | "sf mono"
                    | "jetbrains mono"
                    | "fira code"
                    | "dejavu sans mono"
                    | "ubuntu mono"
                    | "liberation mono"
                    | "noto sans mono"
                    | "adwaita mono"
                    | "source code pro"
                    | "ibm plex mono"
                    | "cascadia mono"
                    | "cascadia code"
                    | "droid sans mono"
                    | "inconsolata"
            ) && !standard_mono.contains(name)
            {
                standard_mono.push(name.clone());
            }
        }
        powerline_or_nerd.sort();
        standard_mono.sort();
        let mut out: Vec<String> = powerline_or_nerd.into_iter().take(8).collect();
        for s in standard_mono {
            if out.len() >= 10 {
                break;
            }
            out.push(s);
        }
        if out.is_empty() {
            if cfg!(target_os = "linux") {
                out = vec![
                    "DejaVu Sans Mono".into(),
                    "Ubuntu Mono".into(),
                    "Liberation Mono".into(),
                ];
            } else {
                out = vec![
                    "Meslo LG S for Powerline".into(),
                    "Menlo".into(),
                    "Monaco".into(),
                ];
            }
        }
        out
    }

    pub fn effective_tab_size(&self, _lang: &str) -> usize {
        self.default_tab_size.clamp(1, 8)
    }

    pub fn default_path() -> PathBuf {
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join("tul-studio")
                .join("settings.json");
        }
        if let Ok(profile) = std::env::var("USERPROFILE")
            && !profile.trim().is_empty()
        {
            return PathBuf::from(profile)
                .join(".config")
                .join("tul-studio")
                .join("settings.json");
        }
        std::env::temp_dir().join("tul-studio-settings.json")
    }

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub fn load_default() -> Self {
        Self::load_from_path(&Self::default_path())
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create settings directory: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &body).is_ok() && fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
        fs::write(path, body).map_err(|e| format!("Failed to write settings {}: {e}", path.display()))
    }

    pub fn save_default(&self) -> Result<(), String> {
        self.save_to_path(&Self::default_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = StudioSettings::default();
        assert_eq!(s.theme_id(), ThemeId::Orbit);
        assert_eq!(s.clamped_font_size(), 13.0);
        assert_eq!(s.effective_tab_size("rust"), 4);
        assert!(!s.hard_tabs);
        assert!(!s.soft_wrap);
        assert!(s.line_numbers);
        assert!(s.folding);
        assert!(s.indent_guides);
        assert!(s.auto_close_brackets);
        assert!(s.smart_indent);
        assert!(s.auto_completions);
        assert!(s.lsp_enabled);
        assert!(s.buffer_word_completions);
        assert!(!s.debug_stop_on_entry);
        assert!(s.auto_open_debugger);
        assert!(s.keybindings.is_empty());
    }

    #[test]
    fn theme_slug_round_trip_covers_all_themes() {
        for &tid in &ThemeId::ALL {
            let slug = theme_id_to_slug(tid);
            assert_eq!(theme_id_from_slug(slug), tid);
        }
        assert_eq!(theme_id_from_slug("unknown-theme"), ThemeId::Orbit);
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "tul-studio-settings-test-{}",
            std::process::id()
        ));
        let path = dir.join("settings.json");
        let _ = fs::remove_dir_all(&dir);

        let mut s = StudioSettings::default();
        s.set_theme_id(ThemeId::Cyber);
        s.plugin_theme_id = Some("tokyo-night-storm".to_string());
        s.editor_font_size = 15.5;
        s.default_tab_size = 2;
        s.soft_wrap = true;
        s.auto_completions = false;
        s.disabled_plugins.insert("go-lang-rs".to_string());
        s.keybindings
            .insert("studio.open_settings".to_string(), "cmd-alt-s".to_string());

        s.save_to_path(&path).expect("save_to_path must succeed");
        let loaded = StudioSettings::load_from_path(&path);
        assert_eq!(loaded, s);
        assert_eq!(loaded.theme_id(), ThemeId::Cyber);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_and_corrupt_json_fall_back_gracefully() {
        let dir = std::env::temp_dir().join(format!(
            "tul-studio-settings-fallback-{}",
            std::process::id()
        ));
        let path = dir.join("settings.json");
        let _ = fs::create_dir_all(&dir);

        fs::write(&path, r#"{"theme":"nordic","soft_wrap":true}"#).unwrap();
        let partial = StudioSettings::load_from_path(&path);
        assert_eq!(partial.theme_id(), ThemeId::Nordic);
        assert!(partial.soft_wrap);
        assert!(partial.line_numbers);

        fs::write(&path, "{not valid json").unwrap();
        let corrupt = StudioSettings::load_from_path(&path);
        assert_eq!(corrupt, StudioSettings::default());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn linux_terminal_and_editor_font_fallbacks_work() {
        let linux_fonts = vec![
            "DejaVu Sans".to_string(),
            "DejaVu Sans Mono".to_string(),
            "Ubuntu Mono".to_string(),
            "Noto Sans Mono".to_string(),
            "Liberation Mono".to_string(),
        ];
        assert_eq!(
            StudioSettings::resolve_installed_terminal_font("Meslo LG S for Powerline", &linux_fonts),
            "Ubuntu Mono"
        );
        assert_eq!(
            StudioSettings::resolve_installed_editor_font(None, "Menlo", &linux_fonts),
            "Ubuntu Mono"
        );
        assert_eq!(
            StudioSettings::resolve_installed_editor_font(
                Some("noto sans mono"),
                "Menlo",
                &linux_fonts
            ),
            "Noto Sans Mono"
        );
        let presets = StudioSettings::discover_terminal_font_presets(&linux_fonts);
        assert!(presets.contains(&"DejaVu Sans Mono".to_string()));
        assert!(presets.contains(&"Ubuntu Mono".to_string()));
        assert!(presets.contains(&"Liberation Mono".to_string()));
    }
}
