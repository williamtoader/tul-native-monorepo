use tul_core::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, SizeSpec, TabPosition,
};

pub fn paint_studio_layout() -> LayoutConfig {
    LayoutConfig {
        settings: Some(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        }),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("toolstrip", "Tools").with_closeable(false),
            ])
            .with_size(SizeSpec::Px(56.0))
            .with_min_width(DimensionConstraint::Px(56.0))
            .with_tab_position(TabPosition::Headless)
            .with_controls(false, false, false, false)
            .with_prevent_empty_closure(true)
            .with_disable_tab_drop(true),
            ItemConfig::stack(vec![
                ItemConfig::component("canvas", "Untitled 1"),
            ])
            .with_size(SizeSpec::Weight(70.0))
            .with_min_width(DimensionConstraint::Px(360.0))
            .with_controls(false, true, false, true)
            .with_prevent_empty_closure(true),
            ItemConfig::column(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("colors", "Colors").with_closeable(false),
                ])
                .with_size(SizeSpec::Weight(48.0))
                .with_controls(true, true, false, true)
                .with_prevent_empty_closure(true),
                ItemConfig::stack(vec![
                    ItemConfig::component("layers", "Layers").with_closeable(false),
                    ItemConfig::component("history", "History").with_closeable(false),
                ])
                .with_size(SizeSpec::Weight(52.0))
                .with_controls(true, true, false, true)
                .with_prevent_empty_closure(true),
            ])
            .with_size(SizeSpec::Px(296.0))
            .with_min_width(DimensionConstraint::Px(240.0)),
        ])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tul_core::LayoutEngine;

    #[test]
    fn headless_toolstrip_stack_disables_tab_drop() {
        let mut engine = LayoutEngine::new(LayoutSettings::default());
        engine.load_layout(paint_studio_layout()).unwrap();

        let headless_stacks: Vec<_> = engine
            .get_all_stacks()
            .into_iter()
            .filter_map(|id| engine.node(&id).and_then(|n| n.as_stack()).cloned())
            .filter(|s| s.tab_position == TabPosition::Headless)
            .collect();
        assert_eq!(headless_stacks.len(), 1);
        assert!(
            headless_stacks[0].disable_tab_drop,
            "headless tools sidebar stack must disable tab drops"
        );
    }
}
