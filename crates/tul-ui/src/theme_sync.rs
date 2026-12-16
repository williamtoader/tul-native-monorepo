use gpui_kit::component::{Theme as KitTheme, ThemeMode};
use gpui_kit::{rgb, App, Hsla, Rgba};
use tul_gpui::ThemeId;

/// Synchronize GPUI Kit's global component theme with the active `tul_gpui::ThemeId`.
pub fn sync_kit_theme(theme_id: ThemeId, cx: &mut App) {
    let mode = if theme_id.is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    KitTheme::change(mode, None, cx);
}

/// Choose a high-contrast dark or light foreground color for a given background `Hsla`.
pub fn contrast_text_color(color: Hsla) -> Hsla {
    let rgba: Rgba = color.into();
    if 0.299 * rgba.r + 0.587 * rgba.g + 0.114 * rgba.b > 0.6 {
        rgb(0x111827).into()
    } else {
        rgb(0xffffff).into()
    }
}

/// Drop-in alias for `contrast_text_color`.
pub fn contrast_check_color(color: Hsla) -> Hsla {
    contrast_text_color(color)
}
