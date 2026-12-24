use std::collections::HashSet;

use gpui_kit::component::select::{SearchableVec, Select, SelectItem, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, Sizable as _};
use gpui_kit::{
    div, px, App, AppContext, ElementId, Entity, IntoElement, ParentElement, SharedString, Styled,
    Window,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPickerItem {
    pub value: String,
    pub label: SharedString,
    pub preview_family: SharedString,
    pub is_installed: bool,
    pub badge: Option<SharedString>,
}

impl SelectItem for FontPickerItem {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }

    fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.label.to_ascii_lowercase().contains(&q)
            || self.value.to_ascii_lowercase().contains(&q)
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut name_el = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(12.0));
        if self.is_installed {
            name_el = name_el.font_family(self.preview_family.clone());
        }
        let name_el = name_el.child(self.label.clone());

        let mut row = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(name_el);
        if let Some(ref badge) = self.badge {
            row = row.child(
                div()
                    .flex_none()
                    .text_size(px(10.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(badge.clone()),
            );
        }
        row
    }
}

fn is_nerd_or_powerline_font(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("powerline") || lower.contains("nerd") || lower.ends_with(" nf")
}

/// Build sorted, deduplicated [`FontPickerItem`] entries plus the initial selected [`IndexPath`].
pub fn build_font_picker_items(
    installed_fonts: &[String],
    current_value: Option<&str>,
    theme_default_label: Option<&str>,
) -> (Vec<FontPickerItem>, Option<IndexPath>) {
    let mut seen = HashSet::new();
    let mut sorted = Vec::new();
    for font in installed_fonts {
        let trimmed = font.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if seen.insert(key) {
            sorted.push(trimmed.to_string());
        }
    }
    sorted.sort_by_key(|a| a.to_ascii_lowercase());

    let mut items = Vec::with_capacity(sorted.len() + 2);
    if let Some(default_fam) = theme_default_label.map(str::trim).filter(|s| !s.is_empty()) {
        let default_installed = sorted.iter().any(|f| f.eq_ignore_ascii_case(default_fam));
        items.push(FontPickerItem {
            value: String::new(),
            label: SharedString::from(format!("Theme Default ({default_fam})")),
            preview_family: SharedString::from(default_fam.to_string()),
            is_installed: default_installed,
            badge: Some("Default".into()),
        });
    }

    let trimmed_current = current_value.map(str::trim).filter(|s| !s.is_empty());
    if let Some(cur) = trimmed_current
        && !sorted.iter().any(|f| f.eq_ignore_ascii_case(cur))
    {
        items.push(FontPickerItem {
            value: cur.to_string(),
            label: SharedString::from(cur.to_string()),
            preview_family: SharedString::from(cur.to_string()),
            is_installed: false,
            badge: Some("Not Installed".into()),
        });
    }

    for font in sorted {
        let badge = if is_nerd_or_powerline_font(&font) {
            Some("Nerd/PL".into())
        } else {
            None
        };
        let shared = SharedString::from(font.clone());
        items.push(FontPickerItem {
            value: font,
            label: shared.clone(),
            preview_family: shared,
            is_installed: true,
            badge,
        });
    }

    let selected_row = match trimmed_current {
        None if theme_default_label.is_some() => Some(0),
        None => None,
        Some(cur) => items
            .iter()
            .position(|item| item.value.eq_ignore_ascii_case(cur)),
    };

    (items, selected_row.map(|row| IndexPath::default().row(row)))
}

/// Create a searchable `SelectState` populated with installed system fonts.
pub fn new_font_picker_state(
    installed_fonts: &[String],
    current_value: Option<&str>,
    theme_default_label: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<SearchableVec<FontPickerItem>>> {
    let (items, selected_ix) =
        build_font_picker_items(installed_fonts, current_value, theme_default_label);
    cx.new(|cx| SelectState::new(SearchableVec::new(items), selected_ix, window, cx).searchable(true))
}

/// Render a compact searchable font picker dropdown.
pub fn render_font_picker(
    id: impl Into<ElementId>,
    state: &Entity<SelectState<SearchableVec<FontPickerItem>>>,
    placeholder: impl Into<SharedString>,
) -> Select<SearchableVec<FontPickerItem>> {
    Select::new(state)
        .id(id)
        .xsmall()
        .placeholder(placeholder)
        .search_placeholder("Search installed fonts…")
        .menu_width(px(280.0))
        .menu_max_h(px(300.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_sorted_deduped_items_with_theme_default_and_selection() {
        let installed = vec![
            "Ubuntu Mono".to_string(),
            "DejaVu Sans Mono".to_string(),
            "dejavu sans mono".to_string(),
            "JetBrainsMono Nerd Font".to_string(),
        ];

        let (items, ix) = build_font_picker_items(&installed, None, Some("Ubuntu Mono"));
        assert_eq!(ix, Some(IndexPath::default().row(0)));
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].value, "");
        assert!(items[0].is_installed);
        assert_eq!(items[1].value, "DejaVu Sans Mono");
        assert_eq!(items[2].value, "JetBrainsMono Nerd Font");
        assert_eq!(items[2].badge.as_deref(), Some("Nerd/PL"));
        assert_eq!(items[3].value, "Ubuntu Mono");

        let (items2, ix2) =
            build_font_picker_items(&installed, Some("ubuntu mono"), Some("Ubuntu Mono"));
        assert_eq!(ix2, Some(IndexPath::default().row(3)));
        assert_eq!(items2[3].value, "Ubuntu Mono");
    }

    #[test]
    fn preserves_uninstalled_custom_font_as_non_installed_entry() {
        let installed = vec!["DejaVu Sans Mono".to_string()];
        let (items, ix) = build_font_picker_items(&installed, Some("MissingCustomFont"), None);
        assert_eq!(ix, Some(IndexPath::default().row(0)));
        assert_eq!(items[0].value, "MissingCustomFont");
        assert!(!items[0].is_installed);
        assert_eq!(items[0].badge.as_deref(), Some("Not Installed"));
        assert_eq!(items[1].value, "DejaVu Sans Mono");
        assert!(items[1].is_installed);
    }

    #[test]
    fn font_picker_item_matches_case_insensitively() {
        let item = FontPickerItem {
            value: "JetBrains Mono".to_string(),
            label: "JetBrains Mono".into(),
            preview_family: "JetBrains Mono".into(),
            is_installed: true,
            badge: None,
        };
        assert!(item.matches(""));
        assert!(item.matches("jet"));
        assert!(item.matches("MONO"));
        assert!(!item.matches("fira"));
    }
}
