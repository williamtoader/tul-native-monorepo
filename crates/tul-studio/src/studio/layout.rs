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
                ItemConfig::component("launcher", "Sandbox").with_closeable(false),
            ])
            .with_size(SizeSpec::Px(300.0))
            .with_min_width(DimensionConstraint::Px(260.0))
            .with_tab_position(TabPosition::Left)
            .with_controls(true, false, false, true)
            .with_prevent_empty_closure(true),
            ItemConfig::column(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("preview", "Live Preview"),
                    ItemConfig::component("script_editor", "Test Script"),
                    ItemConfig::component("codegen", "Codegen"),
                ])
                .with_size(SizeSpec::Weight(62.0))
                .with_prevent_empty_closure(true),
                ItemConfig::stack(vec![
                    ItemConfig::component("trace", "Test Trace"),
                    ItemConfig::component("perf", "Performance"),
                    ItemConfig::component("console", "Console"),
                ])
                .with_size(SizeSpec::Weight(38.0))
                .with_prevent_empty_closure(true),
            ])
            .with_size(SizeSpec::Weight(64.0)),
            ItemConfig::stack(vec![
                ItemConfig::component("inspector", "Inspector"),
                ItemConfig::component("state_inspector", "App State"),
            ])
            .with_size(SizeSpec::Weight(36.0))
            .with_min_width(DimensionConstraint::Px(280.0))
            .with_prevent_empty_closure(true),
        ])],
    }
}
