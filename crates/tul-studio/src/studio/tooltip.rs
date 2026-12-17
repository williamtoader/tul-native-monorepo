use gpui_kit::SharedString;

use crate::studio::commands::{effective_shortcut, find_command, format_shortcut_display};
use crate::studio::settings::StudioSettings;

pub fn command_shortcut_display(
    command_id: &str,
    settings: &StudioSettings,
) -> Option<SharedString> {
    let spec = find_command(command_id)?;
    let raw = effective_shortcut(spec, settings)?;
    let formatted = format_shortcut_display(&raw);
    if formatted.is_empty() {
        None
    } else {
        Some(formatted.into())
    }
}

pub fn tooltip_with_shortcut(
    description: &str,
    command_id: &str,
    settings: &StudioSettings,
) -> SharedString {
    match command_shortcut_display(command_id, settings) {
        Some(sc) => format!("{description} ({sc})").into(),
        None => description.to_string().into(),
    }
}

pub fn tooltip_destructive(
    action: &str,
    effect: &str,
    command_id: Option<&str>,
    settings: &StudioSettings,
) -> SharedString {
    let sc_suffix = command_id
        .and_then(|id| command_shortcut_display(id, settings))
        .map(|sc| format!(" ({sc})"))
        .unwrap_or_default();
    format!("{action}{sc_suffix} — {effect}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_with_shortcut_formats_bound_rebound_and_unbound() {
        let mut settings = StudioSettings::default();
        let save_tip = tooltip_with_shortcut("Save Active File", "file.save", &settings);
        if cfg!(target_os = "macos") {
            assert_eq!(save_tip.as_ref(), "Save Active File (⌘S)");
        } else {
            assert_eq!(save_tip.as_ref(), "Save Active File (Ctrl+S)");
        }

        // Custom override reflects dynamically
        settings
            .keybindings
            .insert("file.save".into(), "secondary-shift-s".into());
        let rebound_tip = tooltip_with_shortcut("Save Active File", "file.save", &settings);
        assert_ne!(rebound_tip.as_ref(), save_tip.as_ref());
        assert!(rebound_tip.starts_with("Save Active File ("));

        // Explicit unbind omits shortcut parentheses
        settings
            .keybindings
            .insert("file.save".into(), String::new());
        let unbound_tip = tooltip_with_shortcut("Save Active File", "file.save", &settings);
        assert_eq!(unbound_tip.as_ref(), "Save Active File");

        // Unknown command falls back cleanly
        let unknown_tip = tooltip_with_shortcut("Custom Action", "nonexistent.cmd", &settings);
        assert_eq!(unknown_tip.as_ref(), "Custom Action");
    }

    #[test]
    fn tooltip_destructive_includes_effect_and_optional_shortcut() {
        let settings = StudioSettings::default();
        let tip = tooltip_destructive(
            "Stop Sandbox",
            "terminates the running target process",
            Some("sandbox.stop"),
            &settings,
        );
        assert!(tip.contains("Stop Sandbox"));
        assert!(tip.contains("terminates the running target process"));
        let no_sc = tooltip_destructive("Clear Trace", "discards recorded events", None, &settings);
        assert_eq!(
            no_sc.as_ref(),
            "Clear Trace — discards recorded events"
        );
    }
}
