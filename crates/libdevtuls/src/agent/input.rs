use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use gpui_kit::base::test_support::{snapshots, texts};
use gpui_kit::{
    point, px, size, AnyWindowHandle, App, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Window,
};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::ImageEncoder as _;

use crate::locator::{evaluate_query, LocatorQuery};
use crate::protocol::{
    AgentResponse, ElementInfo, ModifiersDto, MouseButtonDto, RectDto, RpcError, TextInfo,
    UiSnapshot, WindowInfo,
};

use super::overlay::{element_id_to_string, is_internal_overlay_path};

pub(super) fn window_index_for(window: &Window, cx: &App) -> usize {
    let target = window.window_handle().window_id();
    cx.windows()
        .iter()
        .position(|h| h.window_id() == target)
        .unwrap_or(0)
}

pub(super) fn window_info_of(window: &Window, index: usize, is_active: bool) -> WindowInfo {
    let vp = window.viewport_size();
    let wb = window.bounds();
    WindowInfo {
        window_id: window.window_handle().window_id().as_u64(),
        index,
        width: f32::from(vp.width),
        height: f32::from(vp.height),
        origin_x: f32::from(wb.origin.x),
        origin_y: f32::from(wb.origin.y),
        is_active,
    }
}

pub(super) fn snapshot_from_current_frame(window: &Window, window_index: usize, is_active: bool) -> UiSnapshot {
    let raw_elements = snapshots(window);
    let raw_texts = texts(window);

    let mut texts_dto = Vec::with_capacity(raw_texts.len());
    let mut raw_text_pairs = Vec::with_capacity(raw_texts.len());
    for t in raw_texts {
        let str_path: Vec<String> = t.path().iter().map(element_id_to_string).collect();
        if is_internal_overlay_path(&str_path) {
            continue;
        }
        let b = t.bounds();
        let dto = TextInfo {
            path: str_path,
            text: t.text().to_string(),
            bounds: RectDto::new(
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ),
            visible: t.visible(),
            is_alternative: t.is_alternative(),
        };
        raw_text_pairs.push((t, dto.clone()));
        texts_dto.push(dto);
    }

    let mut elements_dto = Vec::with_capacity(raw_elements.len());
    for el in raw_elements {
        let str_path: Vec<String> = el.path().iter().map(element_id_to_string).collect();
        if is_internal_overlay_path(&str_path) {
            continue;
        }
        let id = str_path.last().cloned().unwrap_or_default();
        let b = el.bounds();
        let focused = if format!("{el:?}").contains("focused: <binding missed>") {
            None
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| el.focused()))
                .ok()
                .flatten()
        };

        let mut joined_parts: Vec<String> = Vec::new();
        for (raw_t, dto_t) in &raw_text_pairs {
            if !dto_t.is_alternative
                && raw_t.path().starts_with(el.path())
                && !dto_t.text.is_empty()
                && joined_parts.last() != Some(&dto_t.text)
            {
                joined_parts.push(dto_t.text.clone());
            }
        }
        let aggregated_text = if joined_parts.is_empty() {
            None
        } else {
            Some(joined_parts.join(" "))
        };

        elements_dto.push(ElementInfo {
            path: str_path,
            id,
            role: el.role().map(|r| format!("{r:?}")),
            label: el.label().map(str::to_string),
            description: el.description().map(str::to_string),
            placeholder: el.placeholder().map(str::to_string),
            value: el.value().map(str::to_string),
            text: aggregated_text,
            bounds: RectDto::new(
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ),
            visible: el.visible(),
            focused,
            disabled: el.disabled(),
            checked: el.checked(),
            indeterminate: el.indeterminate(),
            selected: el.selected(),
            expanded: el.expanded(),
        });
    }

    elements_dto.sort_by(|a, b| {
        a.bounds
            .y
            .total_cmp(&b.bounds.y)
            .then_with(|| a.bounds.x.total_cmp(&b.bounds.x))
            .then_with(|| a.path.len().cmp(&b.path.len()))
    });

    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);

    UiSnapshot {
        window: window_info_of(window, window_index, is_active),
        elements: elements_dto,
        texts: texts_dto,
        timestamp_ms,
    }
}

pub(super) fn resolve_window(
    window_index: Option<usize>,
    cx: &App,
) -> Result<(usize, AnyWindowHandle, bool), RpcError> {
    let windows = cx.windows();
    if windows.is_empty() {
        return Err(RpcError::new("no_window", "target app has no open windows"));
    }
    let idx = window_index.unwrap_or(0);
    let handle = windows
        .get(idx)
        .copied()
        .ok_or_else(|| RpcError::new("no_window", format!("window index {idx} out of range")))?;
    let active_id = cx.active_window().map(|w| w.window_id());
    let is_active = active_id == Some(handle.window_id());
    Ok((idx, handle, is_active))
}

pub(super) fn render_window_frame(window: &mut Window, cx: &mut App) {
    window.refresh();
    window.draw(cx).clear(cx);
}

pub(super) fn capture_window_snapshot(
    handle: AnyWindowHandle,
    idx: usize,
    is_active: bool,
    cx: &mut App,
) -> Result<UiSnapshot, RpcError> {
    handle
        .update(cx, |_, window, cx| {
            render_window_frame(window, cx);
            snapshot_from_current_frame(window, idx, is_active)
        })
        .map_err(|e| RpcError::new("window_error", e.to_string()))
}

pub(super) fn resolve_target(
    snapshot: &UiSnapshot,
    query: Option<&LocatorQuery>,
    point: Option<(f32, f32)>,
) -> Result<(Option<ElementInfo>, (f32, f32)), RpcError> {
    if let Some(q) = query {
        let matches = evaluate_query(snapshot, q);
        match matches.len() {
            0 => Err(RpcError::new(
                "not_found",
                format!("No element matched {}", q.to_rust_code()),
            )),
            1 => {
                let el = matches.into_iter().next().expect("len == 1");
                if !el.visible {
                    return Err(RpcError::new(
                        "not_visible",
                        format!("Matched element {} is not visible", q.to_rust_code()),
                    ));
                }
                let center = el.bounds.center();
                Ok((Some(el), center))
            }
            n => Err(RpcError::new(
                "strict_violation",
                format!(
                    "Locator {} matched {n} elements; narrow with .first(), .nth(), or .within()",
                    q.to_rust_code()
                ),
            )),
        }
    } else if let Some(pt) = point {
        Ok((None, pt))
    } else {
        Err(RpcError::new(
            "invalid_args",
            "Expected either a locator query or explicit coordinates",
        ))
    }
}

pub(super) fn to_gpui_button(b: MouseButtonDto) -> MouseButton {
    match b {
        MouseButtonDto::Left => MouseButton::Left,
        MouseButtonDto::Right => MouseButton::Right,
        MouseButtonDto::Middle => MouseButton::Middle,
    }
}

pub(super) fn to_gpui_modifiers(m: ModifiersDto) -> Modifiers {
    Modifiers {
        control: m.control,
        alt: m.alt,
        shift: m.shift,
        platform: m.platform,
        function: false,
    }
}

pub(super) fn dispatch_key_string(window: &mut Window, key_str: &str, cx: &mut App) -> Result<(), RpcError> {
    let os = cx.platform_info().os;
    let ks = Keystroke::parse_with_os(key_str, os)
        .map_err(|e| RpcError::new("invalid_key", format!("Invalid keystroke {key_str:?}: {e}")))?;

    let ks = if matches!(ks.key.as_str(), "enter" | "tab") {
        window.dispatch_event(
            KeyDownEvent {
                keystroke: ks.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        ks
    } else {
        let ks = if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
            ks
        } else {
            ks.with_simulated_ime()
        };
        window.dispatch_keystroke(ks.clone(), cx);
        ks
    };
    window.dispatch_event(KeyUpEvent { keystroke: ks }.to_platform_input(), cx);
    render_window_frame(window, cx);
    Ok(())
}

pub(super) fn dispatch_text_chars(window: &mut Window, text: &str, cx: &mut App) {
    let os = cx.platform_info().os;
    for ch in text.chars() {
        let s = ch.to_string();
        let mut ks = if ch == ' ' {
            Keystroke {
                modifiers: Modifiers::default(),
                key: "space".to_string(),
                key_char: Some(s.clone()),
            }
        } else if ch == '\n' {
            Keystroke {
                modifiers: Modifiers::default(),
                key: "enter".to_string(),
                key_char: Some(s.clone()),
            }
        } else if ch == '-' {
            Keystroke {
                modifiers: Modifiers::default(),
                key: "-".to_string(),
                key_char: Some(s.clone()),
            }
        } else {
            Keystroke::parse_with_os(&s, os).unwrap_or_else(|_| Keystroke {
                modifiers: Modifiers::default(),
                key: s.clone(),
                key_char: None,
            })
        };
        ks.key_char = Some(s);
        window.dispatch_keystroke(ks, cx);
        render_window_frame(window, cx);
    }
}

pub(super) fn dispatch_click_sequence(
    window: &mut Window,
    x: f32,
    y: f32,
    button: MouseButton,
    click_count: usize,
    mods: Modifiers,
    cx: &mut App,
) {
    let pos = point(px(x), px(y));
    let prev_mods = window.modifiers();
    if prev_mods != mods {
        window.dispatch_event(
            ModifiersChangedEvent {
                modifiers: mods,
                capslock: window.capslock(),
            }
            .to_platform_input(),
            cx,
        );
        render_window_frame(window, cx);
    }

    window.dispatch_event(
        MouseMoveEvent {
            position: pos,
            pressed_button: None,
            modifiers: mods,
        }
        .to_platform_input(),
        cx,
    );
    render_window_frame(window, cx);

    for count in 1..=click_count.max(1) {
        window.dispatch_event(
            MouseDownEvent {
                button,
                position: pos,
                modifiers: mods,
                click_count: count,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        render_window_frame(window, cx);
        window.dispatch_event(
            MouseUpEvent {
                button,
                position: pos,
                modifiers: mods,
                click_count: count,
            }
            .to_platform_input(),
            cx,
        );
        render_window_frame(window, cx);
    }

    if prev_mods != mods {
        window.dispatch_event(
            ModifiersChangedEvent {
                modifiers: prev_mods,
                capslock: window.capslock(),
            }
            .to_platform_input(),
            cx,
        );
        render_window_frame(window, cx);
    }
    window.refresh();
}

pub(super) async fn handle_resize_async(
    window_index: Option<usize>,
    width: f32,
    height: f32,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<AgentResponse, RpcError> {
    let (idx, handle) = cx.update(|cx| {
        let (idx, handle, _) = resolve_window(window_index, cx)?;
        handle
            .update(cx, |_, window, cx| {
                window.resize(size(px(width), px(height)));
                render_window_frame(window, cx);
            })
            .map_err(|e| RpcError::new("window_error", e.to_string()))?;
        Ok::<_, RpcError>((idx, handle))
    })?;

    // Cocoa `setContentSize:` runs asynchronously on the main foreground executor.
    for _ in 0..10 {
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
        let settled = cx.update(|cx| {
            let active_id = cx.active_window().map(|w| w.window_id());
            let is_active = active_id == Some(handle.window_id());
            handle
                .update(cx, |_, window, cx| {
                    render_window_frame(window, cx);
                    window.refresh();
                    window_info_of(window, idx, is_active)
                })
                .map_err(|e| RpcError::new("window_error", e.to_string()))
        })?;

        if (settled.width - width).abs() <= 2.0 && (settled.height - height).abs() <= 2.0 {
            return Ok(AgentResponse::WindowResized(settled));
        }
    }

    cx.update(|cx| {
        let active_id = cx.active_window().map(|w| w.window_id());
        let is_active = active_id == Some(handle.window_id());
        let info = handle
            .update(cx, |_, window, cx| {
                render_window_frame(window, cx);
                window_info_of(window, idx, is_active)
            })
            .map_err(|e| RpcError::new("window_error", e.to_string()))?;
        Ok(AgentResponse::WindowResized(info))
    })
}

pub(super) async fn handle_screenshot_async(
    window_index: Option<usize>,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<AgentResponse, RpcError> {
    let rgba_img = cx.update(|cx| {
        let (_idx, handle, _) = resolve_window(window_index, cx)?;
        handle
            .update(cx, |_, window, cx| {
                render_window_frame(window, cx);
                window
                    .render_to_image()
                    .map_err(|e| RpcError::new("screenshot_failed", e.to_string()))
            })
            .map_err(|e| RpcError::new("window_error", e.to_string()))?
    })?;

    cx.background_executor()
        .spawn(async move {
            let (width, height) = rgba_img.dimensions();
            let mut png_bytes = Vec::new();
            PngEncoder::new_with_quality(
                &mut png_bytes,
                CompressionType::Fast,
                FilterType::NoFilter,
            )
            .write_image(
                    rgba_img.as_raw(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| RpcError::new("encode_failed", e.to_string()))?;
            let png_base64 = BASE64.encode(png_bytes);
            Ok(AgentResponse::Screenshot {
                width,
                height,
                png_base64,
            })
        })
        .await
}

pub fn capture_current_frame_snapshot(cx: &mut App) -> Result<UiSnapshot, RpcError> {
    let (idx, handle, is_active) = resolve_window(None, cx)?;
    handle
        .update(cx, |_, window, _| {
            snapshot_from_current_frame(window, idx, is_active)
        })
        .map_err(|e| RpcError::new("window_error", e.to_string()))
}

pub async fn capture_active_window_png(
    cx: &mut gpui_kit::AsyncApp,
) -> Result<(u32, u32, Vec<u8>), RpcError> {
    let rgba_img = cx.update(|cx| {
        let (_idx, handle, _) = resolve_window(None, cx)?;
        handle
            .update(cx, |_, window, cx| {
                render_window_frame(window, cx);
                window
                    .render_to_image()
                    .map_err(|e| RpcError::new("screenshot_failed", e.to_string()))
            })
            .map_err(|e| RpcError::new("window_error", e.to_string()))?
    })?;

    cx.background_executor()
        .spawn(async move {
            let (width, height) = rgba_img.dimensions();
            let mut png_bytes = Vec::new();
            PngEncoder::new_with_quality(
                &mut png_bytes,
                CompressionType::Fast,
                FilterType::NoFilter,
            )
            .write_image(
                rgba_img.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| RpcError::new("encode_failed", e.to_string()))?;
            Ok((width, height, png_bytes))
        })
        .await
}

