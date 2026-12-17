pub mod context_menu;
pub mod controls;
pub mod layout;
pub mod lists;
pub mod overlay;
pub mod store;
pub mod style;
pub mod theme_sync;
pub mod tokens;

pub use context_menu::{
    compute_context_menu_origin, estimate_context_menu_size, render_context_menu, ContextMenuItem,
    ContextMenuState,
};
pub use controls::{
    badge_pill, empty_state, icon_button, kbd_shortcut, segmented_item, segmented_track,
};
pub use layout::{
    h_divider, inspector_row, panel_toolbar, section, section_heading, status_bar, v_divider,
};
pub use lists::{selectable_row, swatch_tile};
pub use overlay::{modal_backdrop, modal_shell, palette_shell};
pub use store::StoreEntity;
pub use style::{apply_theme_vars, hsla_to_hex, theme_vars, StyleExt};
pub use theme_sync::{contrast_check_color, contrast_text_color, sync_kit_theme};
pub use tokens::{
    Density, FONT_L, FONT_M, FONT_S, FONT_XS, GAP_L, GAP_M, GAP_S, GAP_XS, MIN_HIT_TARGET_PX,
    PAD, PAD_L, PAD_S, PRIMARY_HIT_TARGET_PX, RADIUS_LG, RADIUS_MD, RADIUS_SM,
};

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::rgb;

    #[test]
    fn density_tokens_respect_minimum_hit_targets() {
        assert!(Density::Compact.row_height() >= MIN_HIT_TARGET_PX);
        assert!(Density::Comfortable.row_height() > Density::Compact.row_height());
        assert!(PRIMARY_HIT_TARGET_PX >= MIN_HIT_TARGET_PX);
    }

    #[test]
    fn contrast_text_color_picks_dark_on_light_and_white_on_dark() {
        let light_bg: gpui_kit::Hsla = rgb(0xf8fafc).into();
        let dark_bg: gpui_kit::Hsla = rgb(0x0f172a).into();
        let dark_fg: gpui_kit::Rgba = contrast_text_color(light_bg).into();
        let light_fg: gpui_kit::Rgba = contrast_text_color(dark_bg).into();
        assert!(dark_fg.r < 0.2 && dark_fg.g < 0.2);
        assert!(light_fg.r > 0.9 && light_fg.g > 0.9 && light_fg.b > 0.9);
    }

    #[test]
    fn theme_vars_populates_core_css_tokens() {
        let theme = tul_gpui::Theme::from_id(tul_gpui::ThemeId::Orbit);
        let vars = theme_vars(&theme);
        assert!(vars.contains_key("--bg-base"));
        assert!(vars.contains_key("--accent"));
        assert!(vars.get("--accent").unwrap().starts_with('#'));
    }
}
