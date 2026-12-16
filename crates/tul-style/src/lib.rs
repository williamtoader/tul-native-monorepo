pub mod cascade;
pub mod parser;
pub mod types;

pub use cascade::{StyleEngine, StyleNodeRef};
pub use parser::{Combinator, PseudoClass, Rule, Selector, SimpleSelector, StyleSheet};
pub use types::{
    Align, Color, ComputedStyle, Declaration, DisplayMode, FlexDir, Justify, Length, PseudoState,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_resolves_specificity_and_important() {
        let css = r##"
            /* Base button */
            button { background: #111111; color: #eeeeee; padding: 6px; }
            .primary { background: #222222; }
            #save-btn { background: #333333; }
            button.primary:hover { background: #444444; }
            .override { background: #555555 !important; }
        "##;
        let sheet = StyleSheet::parse(css).unwrap();
        let mut engine = StyleEngine::new();
        engine.add_stylesheet(sheet);

        let node = StyleNodeRef::new("button")
            .with_id("save-btn")
            .with_classes(&["primary", "override"])
            .with_pseudo(PseudoState {
                hover: true,
                ..Default::default()
            });
        let computed = engine.resolve(&[], &node, None);
        assert_eq!(computed.background, Some(Color::from_hex("#555555").unwrap()));
        assert_eq!(computed.color, Some(Color::from_hex("#eeeeee").unwrap()));
        assert_eq!(computed.padding, Some(6.0));
    }

    #[test]
    fn resolves_child_and_descendant_combinators() {
        let css = r##"
            panel button { padding: 4px; }
            toolbar > button { padding: 10px; }
        "##;
        let mut engine = StyleEngine::new();
        engine.add_stylesheet(StyleSheet::parse(css).unwrap());

        let panel = StyleNodeRef::new("panel");
        let toolbar = StyleNodeRef::new("toolbar");
        let btn = StyleNodeRef::new("button");

        let direct = engine.resolve(&[panel.clone(), toolbar.clone()], &btn, None);
        assert_eq!(direct.padding, Some(10.0));

        let nested = engine.resolve(&[toolbar, panel], &btn, None);
        assert_eq!(nested.padding, Some(4.0));
    }

    #[test]
    fn cascades_custom_vars_with_fallback_and_cycle_guard() {
        let css = r##"
            panel { --accent: #38bdf8; color: #f8fafc; --a: var(--b); --b: var(--a); }
            button { background: var(--accent, #000000); border-color: var(--missing, #123456); }
        "##;
        let mut engine = StyleEngine::new();
        engine.add_stylesheet(StyleSheet::parse(css).unwrap());

        let panel_node = StyleNodeRef::new("panel");
        let panel_style = engine.resolve(&[], &panel_node, None);
        let btn_node = StyleNodeRef::new("button");
        let btn_style = engine.resolve(&[panel_node], &btn_node, Some(&panel_style));

        assert_eq!(btn_style.background, Some(Color::from_hex("#38bdf8").unwrap()));
        assert_eq!(btn_style.border_color, Some(Color::from_hex("#123456").unwrap()));
        assert_eq!(btn_style.color, Some(Color::from_hex("#f8fafc").unwrap()));
    }

    #[test]
    fn invalidates_cache_on_var_or_stylesheet_change() {
        let css = r##"button { background: var(--bg); }"##;
        let mut engine = StyleEngine::new();
        engine.set_var("--bg", "#101010");
        engine.add_stylesheet(StyleSheet::parse(css).unwrap());

        let node = StyleNodeRef::new("button");
        let first = engine.resolve(&[], &node, None);
        let second = engine.resolve(&[], &node, None);
        assert_eq!(first.background, Some(Color::from_hex("#101010").unwrap()));
        assert_eq!(second.background, first.background);
        assert_eq!(engine.cache_stats(), (1, 1));

        engine.set_var("--bg", "#202020");
        let third = engine.resolve(&[], &node, None);
        assert_eq!(third.background, Some(Color::from_hex("#202020").unwrap()));
        assert_eq!(engine.cache_stats(), (1, 2));
    }
}
