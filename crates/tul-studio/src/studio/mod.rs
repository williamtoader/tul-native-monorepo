pub mod commands;
pub mod debugger;
pub mod diff_engine;
pub mod layout;
pub mod local_history;
pub mod lsp;
pub mod markdown;
pub mod menus;
pub mod mermaid;
pub mod panels;
pub mod project_state;
pub mod root;
pub mod run_configs;
pub mod search;
pub mod settings;
pub mod state;
pub mod terminal;
pub mod tooltip;
pub mod transport;
pub mod window_manager;

pub use commands::{
    apply_studio_keybindings_and_menus, apply_studio_keybindings_and_menus_with_context,
};
pub use layout::studio_default_layout;
pub use menus::{bind_studio_menu_handlers, register_studio_keybindings_and_menus};
pub use root::StudioRootView;
pub use settings::StudioSettings;
pub use state::{EditorCommand, ScriptMode, StudioState, TargetPreset, VIEWPORT_PRESETS};
pub use window_manager::{
    create_project_session, open_project_window, ProjectSession, StudioAppRegistry,
};
