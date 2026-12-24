use serde_json::json;
use tul_core::{
    DimensionConstraint, ItemConfig, LayoutConfig, LayoutSettings, SizeSpec, TabPosition,
};

pub fn ide_preset() -> LayoutConfig {
    let mut cfg = LayoutConfig {
        settings: Some(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        }),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("sidebar", "Toolkit").with_closeable(false),
            ])
            .with_size(SizeSpec::Px(300.0))
            .with_min_width(DimensionConstraint::Px(300.0))
            .with_tab_position(TabPosition::Left)
            .with_controls(true, false, false, true)
            .with_prevent_empty_closure(true),
            ItemConfig::column(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("generic", "How to use").with_state(json!({
                        "name": "How to use the Demo",
                        "kind": "howto"
                    })),
                    ItemConfig::component("generic", "README.md").with_state(json!({
                        "name": "Welcome to TulNative Demo",
                        "kind": "readme"
                    })),
                    ItemConfig::component("editor", "main.js").with_state(json!({
                        "text": "// TulNative GPUI Editor\nconsole.log('IDE Mode');"
                    })),
                    ItemConfig::component("editor", "layout.json").with_state(json!({
                        "isLayoutEditor": true,
                        "text": ""
                    })),
                ])
                .with_size(SizeSpec::Weight(70.0))
                .with_controls(false, true, false, true)
                .with_prevent_empty_closure(true),
                ItemConfig::stack(vec![
                    ItemConfig::component("console", "Terminal").with_closeable(false),
                ])
                .with_size(SizeSpec::Weight(30.0))
                .with_tab_position(TabPosition::Bottom)
                .with_prevent_empty_closure(true),
            ])
            .with_size(SizeSpec::Weight(80.0)),
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "Assistant").with_state(json!({
                    "name": "Assistant"
                })),
                ItemConfig::component("datagrid", "Database").with_state(json!({
                    "name": "Database"
                })),
            ])
            .with_size(SizeSpec::Weight(20.0))
            .with_tab_position(TabPosition::Right)
            .with_minimized(true)
            .with_controls(true, true, false, true)
            .with_prevent_empty_closure(true),
        ])],
    };

    if let Ok(pretty) = serde_json::to_string_pretty(&cfg)
        && let Some(root) = cfg.content.first_mut()
        && let Some(mid_col) = root.content.get_mut(1)
        && let Some(editor_stack) = mid_col.content.first_mut()
        && let Some(layout_comp) = editor_stack.content.get_mut(3)
    {
        layout_comp.component_state = Some(json!({
            "isLayoutEditor": true,
            "text": pretty
        }));
    }

    cfg
}

pub fn dashboard_preset() -> LayoutConfig {
    LayoutConfig {
        settings: Some(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        }),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("generic", "Persistent Area").with_state(json!({
                    "name": "This area will NOT vanish even if you close all tabs."
                })),
            ])
            .with_size(SizeSpec::Weight(30.0))
            .with_prevent_empty_closure(true),
            ItemConfig::column(vec![
                ItemConfig::stack(vec![
                    ItemConfig::component("generic", "Stats").with_state(json!({
                        "name": "Stats"
                    })),
                ])
                .with_size(SizeSpec::Weight(50.0)),
                ItemConfig::row(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("datagrid", "Live Metrics"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                    ItemConfig::stack(vec![
                        ItemConfig::component("image", "Network Topology").with_state(json!({
                            "url": "https://images.unsplash.com/photo-1558494949-ef010cbdcc31?q=80&w=1200&auto=format"
                        })),
                    ])
                    .with_size(SizeSpec::Weight(50.0))
                    .with_tab_position(TabPosition::Right),
                ])
                .with_size(SizeSpec::Weight(50.0)),
                ItemConfig::row(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("console", "System Logs"),
                    ])
                    .with_size(SizeSpec::Weight(30.0)),
                    ItemConfig::stack(vec![
                        ItemConfig::component("datagrid", "User List"),
                    ])
                    .with_size(SizeSpec::Weight(70.0)),
                ])
                .with_size(SizeSpec::Weight(50.0)),
            ])
            .with_size(SizeSpec::Weight(70.0)),
        ])],
    }
}

pub fn grid_preset() -> LayoutConfig {
    LayoutConfig {
        settings: Some(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        }),
        content: vec![ItemConfig::row(vec![
            ItemConfig::stack(vec![
                ItemConfig::component("sidebar", "Toolkit"),
            ])
            .with_size(SizeSpec::Weight(20.0))
            .with_min_width(DimensionConstraint::Px(260.0))
            .with_tab_position(TabPosition::Left),
            ItemConfig::column(vec![ItemConfig::row(vec![
                ItemConfig::column(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("generic", "Headless Panel").with_state(json!({
                            "name": "Headless Panel",
                            "explanation": "This stack is headless. It has no tab bar or controls. Use the API to manage its content."
                        })),
                    ])
                    .with_size(SizeSpec::Weight(50.0))
                    .with_tab_position(TabPosition::Headless),
                    ItemConfig::stack(vec![
                        ItemConfig::component("image", "Panel 2"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                ])
                .with_size(SizeSpec::Weight(33.33)),
                ItemConfig::column(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("console", "Panel 3"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                    ItemConfig::stack(vec![
                        ItemConfig::component("editor", "Panel 4"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                ])
                .with_size(SizeSpec::Weight(33.33)),
                ItemConfig::column(vec![
                    ItemConfig::stack(vec![
                        ItemConfig::component("datagrid", "Panel 5"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                    ItemConfig::stack(vec![
                        ItemConfig::component("generic", "Panel 6"),
                    ])
                    .with_size(SizeSpec::Weight(50.0)),
                ])
                .with_size(SizeSpec::Weight(33.33)),
            ])])
            .with_size(SizeSpec::Weight(80.0)),
        ])],
    }
}

