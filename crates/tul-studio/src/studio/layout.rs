use tul_core::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, SizeSpec, TabPosition,
};

pub fn studio_default_layout() -> LayoutConfig {
    LayoutConfig {
        settings: Some(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        }),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("project_files", "Project").with_closeable(false),
                ItemConfig::component("search_replace", "Search").with_closeable(true),
                ItemConfig::component("launcher", "Sandbox").with_closeable(true),
            ])
            .with_size(SizeSpec::Px(260.0))
            .with_min_width(DimensionConstraint::Px(220.0))
            .with_tab_position(TabPosition::Left)
            .with_controls(true, false, false, true)
            .with_prevent_empty_closure(true)
            .with_disable_split(true),
            ItemConfig::column(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("welcome", "Welcome").with_closeable(true),
                ])
                .with_size(SizeSpec::Weight(68.0))
                .with_prevent_empty_closure(true),
                ItemConfig::stack(vec![
                    ItemConfig::component("terminal", "Terminal"),
                ])
                .with_size(SizeSpec::Weight(32.0))
                .with_tab_position(TabPosition::Bottom)
                .with_prevent_empty_closure(true),
            ])
            .with_size(SizeSpec::Weight(76.0)),
            ItemConfig::stack(vec![
                ItemConfig::component("inspector", "Inspector"),
                ItemConfig::component("state_inspector", "App State"),
            ])
            .with_size(SizeSpec::Weight(24.0))
            .with_min_width(DimensionConstraint::Px(280.0))
            .with_tab_position(TabPosition::Right)
            .with_minimized(true)
            .with_prevent_empty_closure(true)
            .with_disable_split(true),
        ])],
    }
}
