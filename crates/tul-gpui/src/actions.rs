use gpui_kit::{actions, App, KeyBinding};

actions!(
    tul_gpui,
    [
        SaveLayout,
        CloseActiveTab,
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
        CancelOverlay,
    ]
);

pub fn register_keybindings(cx: &mut App) {
    let ctx = Some("TulWorkspace");
    cx.bind_keys([
        KeyBinding::new("cmd-s", SaveLayout, ctx),
        KeyBinding::new("ctrl-s", SaveLayout, ctx),
        KeyBinding::new("cmd-w", CloseActiveTab, ctx),
        KeyBinding::new("ctrl-w", CloseActiveTab, ctx),
        KeyBinding::new("alt-left", FocusLeft, ctx),
        KeyBinding::new("alt-right", FocusRight, ctx),
        KeyBinding::new("alt-up", FocusUp, ctx),
        KeyBinding::new("alt-down", FocusDown, ctx),
        KeyBinding::new("escape", CancelOverlay, ctx),
    ]);
}

