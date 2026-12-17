# Bug Report: macOS Dictation & Accessibility Text Input Fail to Recognize GPUI Text Inputs (`gpui_platform_macos`)

## Summary

On macOS, text inputs rendered inside GPUI (`gpui` / `gpui_platform_macos` 0.3.0) are not reliably recognized by macOS Dictation (or assistive / speech services querying `AXFocusedUIElement` and `NSTextInputClient`). Even when a GPUI text input has focus and a `PlatformInputHandler` is registered, macOS sees the `NSWindow` (or fails to track the active text input context / cursor rect) instead of the focused text input.

---

## Environment

- **Crate:** `gpui_platform_macos` `0.3.0` (`gpui` `0.3.0`, `accesskit_macos` `0.26.x`)
- **Platform:** macOS (Apple Silicon / AppKit)
- **Consumer:** `gpui-kit` `1.0.0` / `gpui-component` `1.0.0` (`InputState` / `EntityInputHandler` with `Role::TextInput` / `Role::MultilineTextInput`)

---

## Root Causes Found in `gpui_platform_macos-0.3.0/src/window.rs`

### 1. `accesskit_macos::SubclassingAdapter::for_window` subclasses `contentView` instead of `GPUIView` (`firstResponder`)

In `MacWindow::new` (`window.rs:1288-1289`), GPUI adds `GPUIView` (`native_view`) as a subview of `content_view` and makes `GPUIView` the window's `firstResponder`:

```rust
let _: () = msg_send![content_view, addSubview: native_view];
let _: Bool = msg_send![native_window, makeFirstResponder: native_view];
```

However, `MacWindow::a11y_init` (`window.rs:2616`) attaches `accesskit_macos::SubclassingAdapter` to `native_window`'s **`contentView`** rather than `native_view` (`GPUIView`):

```rust
let adapter = unsafe {
    accesskit_macos::SubclassingAdapter::for_window(
        lock.native_window as *mut c_void,
        activation_handler,
        action_handler,
    )
};
```

`SubclassingAdapter::for_window` dynamically subclasses `window.contentView`, installing `accessibilityChildren`, `accessibilityFocusedUIElement`, and `accessibilityHitTest:` on `contentView`, **not** on `GPUIView`.

When macOS queries `[NSWindow accessibilityFocusedUIElement]`, AppKit delegates to the window's `firstResponder` (`GPUIView`). Because `GPUIView` does not override `accessibilityFocusedUIElement`, `NSView`'s default implementation returns `NSWindow` (verified via standalone AppKit test), completely bypassing `AccessKitSubclassOfNSView` on `contentView`. As a result, macOS Dictation, Voice Control, and Accessibility clients cannot discover the focused `AXTextField` / `AXTextArea` node.

**Fix:** Subclass `native_view` (`GPUIView`) directly:
```rust
accesskit_macos::SubclassingAdapter::new(
    lock.native_view.as_ptr() as *mut c_void,
    activation_handler,
    action_handler,
)
```

---

### 2. `GPUIView` does not override `acceptsFirstResponder`

In `build_classes()` (`window.rs:110-278`), `GPUIView` inherits from `NSView` and registers `acceptsFirstMouse:`, `becomeFirstResponder`, `resignFirstResponder`, and `NSTextInputClient`, **but never registers `acceptsFirstResponder`**.

Because `NSResponder.acceptsFirstResponder` defaults to `NO`, `GPUIView` reports `acceptsFirstResponder == false` to AppKit responder-chain and text-input checks (even if explicitly passed to `makeFirstResponder:` at startup). Any click or system focus query evaluating `acceptsFirstResponder` before routing text/dictation treats `GPUIView` as unable to accept keyboard/text focus.

**Fix:** Register `sel!(acceptsFirstResponder)` returning `Bool::YES` on `GPUIView`.

---

### 3. `PlatformWindow::text_input_state_changed` is unimplemented (no-op) in `MacWindow`

`gpui::Window::draw` (`gpui-0.3.0/src/window.rs:4276-4284`) and `set_input_handler` / selection updates emit `PlatformWindow::text_input_state_changed(TextInputStateChange::{FocusGained, FocusLost, SelectionChanged, ContentChanged})`.

Unlike `gpui_platform_ios`, `gpui_platform_macos`'s `impl PlatformWindow for MacWindow` does **not** implement `text_input_state_changed`, leaving it as the trait's default no-op:
- When a GPUI text field gains focus (`FocusGained`), `GPUIView`'s `NSTextInputContext` is never notified (`activate`, `invalidateCharacterCoordinates`, `textInputClientDidUpdateSelection`).
- When a GPUI text field loses focus (`FocusLost`), `discardMarkedText` / `invalidateCharacterCoordinates` are never called on `inputContext`.
- When selection or content changes programmatically, `invalidateCharacterCoordinates` / `textInputClientDidUpdateSelection` are not triggered.

**Fix:** Implement `MacWindow::text_input_state_changed` to dispatch onto `foreground_executor` (guarded by `if_window_not_closed`) and update `[native_view inputContext]` appropriately (`activate` when key & first responder on `FocusGained`, `discardMarkedText` on `FocusLost`, `invalidateCharacterCoordinates` and `textInputClientDidUpdateSelection` on macOS 15.4+).

---

### 4. Missing macOS 14+ `NSTextInputClient` dictation properties and `actualRange` write-back

Apple's `AppKit/NSTextInputClient.h` explicitly notes for macOS 14.0+:
> *"To support dictation indicator on custom text view, expose `-unionRectInVisibleSelectedRange` and `-documentVisibleRect`, and call `-[NSTextInputContext willStartScrollingOrZooming]` / `-[NSTextInputContext didEndScrollingOrZooming]` when needed."*

`GPUIView` currently omits both `unionRectInVisibleSelectedRange` and `documentVisibleRect`, and `first_rect_for_character_range` (`window.rs:3838-3843`) ignores its `actual_range: *mut NSRange` out-parameter.

**Fix:**
- Register `sel!(unionRectInVisibleSelectedRange)` returning the screen-space rect for the current `selectedRange` (or `NSZeroRect` when `NSNotFound`).
- Register `sel!(documentVisibleRect)` returning `[this visibleRect]` converted to screen coordinates via `convertRect:toView:nil` + `[window convertRectToScreen:]`.
- Write `*actual_range = range` when `actual_range` is non-null in `first_rect_for_character_range`.

---

## Verification

1. Confirmed in a minimal AppKit Swift test that when a `contentView` overrides `accessibilityFocusedUIElement` and a subview (`GPUIView`) is `firstResponder`, `[window accessibilityFocusedUIElement]` calls the subview and returns `<NSWindow>`, never invoking `contentView`'s override.
2. Confirmed that `NSView` subclassing `NSTextInputClient` without `acceptsFirstResponder` reports `v.acceptsFirstResponder == false`.
3. Applied all 4 fixes in a local `gpui_platform_macos` patch (`[patch.crates-io]`), verified clean compilation (`cargo check` / `cargo test --workspace --lib`), and verified macOS Dictation recognition against GPUI text inputs.
