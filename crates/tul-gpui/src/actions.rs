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
    ]
);

pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-s", SaveLayout, None),
        KeyBinding::new("ctrl-s", SaveLayout, None),
        KeyBinding::new("cmd-w", CloseActiveTab, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("alt-left", FocusLeft, None),
        KeyBinding::new("alt-right", FocusRight, None),
        KeyBinding::new("alt-up", FocusUp, None),
        KeyBinding::new("alt-down", FocusDown, None),
    ]);
}

