use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Hsla, RenderImage, Rgba};
use tul_core::TabPosition;

pub const TAB_TEXT_CROSS_AXIS: f32 = 18.0;
pub const TAB_FONT_SIZE: f32 = 12.5;
const TAB_MAX_TEXT_LEN_VERTICAL: f32 = 160.0;
const TAB_MAX_TEXT_LEN_HORIZONTAL: f32 = 200.0;
const TAB_LABEL_CACHE_LIMIT: usize = 512;

#[derive(Clone)]
pub struct CachedTabLabel {
    pub width: f32,
    pub height: f32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub image: Arc<RenderImage>,
}

type TabLabelKey = (String, String, u16, i16, u16, u32);
type TabLabelCache = HashMap<TabLabelKey, CachedTabLabel>;

thread_local! {
    static TAB_LABEL_IMAGE_CACHE: RefCell<TabLabelCache> =
        RefCell::new(HashMap::new());
}

pub fn tab_label_rotation_deg(is_vertical: bool, tab_pos: TabPosition) -> i16 {
    if !is_vertical {
        0
    } else if tab_pos == TabPosition::Right {
        90
    } else {
        -90
    }
}

fn pack_rgba_u32(color: Hsla) -> (u8, u8, u8, u8, u32) {
    let rgba: Rgba = color.into();
    let r = (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (rgba.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let packed = u32::from_be_bytes([r, g, b, a]);
    (r, g, b, a, packed)
}

pub fn get_or_build_tab_label_image(
    title: &str,
    font_family: &str,
    weight_num: u16,
    is_vertical: bool,
    tab_pos: TabPosition,
    scale_factor: f32,
    fg: Hsla,
    cx: &mut App,
) -> CachedTabLabel {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let scale_x100 = (scale * 100.0).round().clamp(50.0, 800.0) as u16;
    let rotate_deg = tab_label_rotation_deg(is_vertical, tab_pos);
    let (_, _, _, _, packed_fg) = pack_rgba_u32(fg);
    let key = (
        title.to_string(),
        font_family.to_string(),
        weight_num,
        rotate_deg,
        scale_x100,
        packed_fg,
    );

    if let Some(cached) = TAB_LABEL_IMAGE_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return cached;
    }

    let max_len = if is_vertical {
        TAB_MAX_TEXT_LEN_VERTICAL
    } else {
        TAB_MAX_TEXT_LEN_HORIZONTAL
    };
    let built = build_tab_label_image(
        title,
        font_family,
        weight_num,
        rotate_deg,
        max_len,
        scale,
        fg,
        cx,
    );

    let evicted = TAB_LABEL_IMAGE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        let drained = if map.len() >= TAB_LABEL_CACHE_LIMIT {
            map.drain().map(|(_, v)| v.image).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        map.insert(key, built.clone());
        drained
    });
    for img in evicted {
        cx.drop_image(img, None);
    }

    built
}

fn raster_mask_to_bgra(mask: &[u8], fg: Hsla) -> Vec<u8> {
    let (r, g, b, a, _) = pack_rgba_u32(fg);
    let mut bgra = Vec::with_capacity(mask.len() * 4);
    for &mask_a in mask {
        if mask_a == 0 || a == 0 {
            // Keep foreground RGB with alpha=0 so linear sampling never bleeds dark fringes.
            bgra.extend_from_slice(&[b, g, r, 0]);
        } else {
            let out_a = ((mask_a as u16 * a as u16 + 127) / 255) as u8;
            // GPUI RenderImage expects straight-alpha BGRA bytes.
            bgra.extend_from_slice(&[b, g, r, out_a]);
        }
    }
    bgra
}

#[cfg(target_os = "macos")]
fn build_tab_label_image(
    title: &str,
    font_family: &str,
    weight_num: u16,
    rotate_deg: i16,
    max_len: f32,
    scale: f32,
    fg: Hsla,
    _cx: &App,
) -> CachedTabLabel {
    let (width, height, mask) =
        rasterize_coretext_mask(title, font_family, weight_num, rotate_deg, max_len, scale, fg);
    let bw = (width * scale).round().max(1.0) as u32;
    let bh = (height * scale).round().max(1.0) as u32;
    let bgra = raster_mask_to_bgra(&mask, fg);

    let img = image::RgbaImage::from_raw(bw, bh, bgra)
        .unwrap_or_else(|| image::RgbaImage::new(1, 1));
    CachedTabLabel {
        width,
        height,
        pixel_width: bw,
        pixel_height: bh,
        image: Arc::new(RenderImage::new(vec![image::Frame::new(img)])),
    }
}

#[cfg(target_os = "macos")]
fn ct_weight_for_css(weight_num: u16) -> f64 {
    match weight_num {
        0..=349 => -0.4,
        350..=449 => 0.0,
        450..=549 => 0.23,
        550..=649 => 0.30,
        _ => 0.40,
    }
}

#[cfg(target_os = "macos")]
fn resolve_ct_font(requested_family: &str, weight_num: u16, pt_size: f64) -> core_text::font::CTFont {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_text::font::{
        kCTFontEmphasizedSystemFontType, kCTFontSystemFontType, new_ui_font_for_language,
    };
    use core_text::font_descriptor::{
        kCTFontFamilyNameAttribute, kCTFontTraitsAttribute, kCTFontWeightTrait, new_from_attributes,
    };

    let ct_weight = ct_weight_for_css(weight_num);
    let make_font = |family: &str| {
        let family_key = unsafe { CFString::wrap_under_get_rule(kCTFontFamilyNameAttribute) };
        let traits_key = unsafe { CFString::wrap_under_get_rule(kCTFontTraitsAttribute) };
        let weight_key = unsafe { CFString::wrap_under_get_rule(kCTFontWeightTrait) };

        let family_val: CFType = CFString::new(family).as_CFType();
        let weight_val: CFType = CFNumber::from(ct_weight).as_CFType();
        let traits_dict = CFDictionary::from_CFType_pairs(&[(weight_key, weight_val)]);
        let attrs = CFDictionary::from_CFType_pairs(&[
            (family_key, family_val),
            (traits_key, traits_dict.as_CFType()),
        ]);
        let desc = new_from_attributes(&attrs);
        core_text::font::new_from_descriptor(&desc, pt_size)
    };

    // Exact match when the requested family is actually installed (e.g. Menlo, Courier New, Inter).
    if !matches!(requested_family, ".SystemUIFont" | ".AppleSystemUIFont") {
        let req_font = make_font(requested_family);
        if req_font.family_name().eq_ignore_ascii_case(requested_family) {
            return req_font;
        }
    }

    // Prefer macOS's native variable optical-size San Francisco UI font so 400 vs 600
    // render crisply without chunky static Helvetica fallback.
    let ui_type = if weight_num >= 550 {
        kCTFontEmphasizedSystemFontType
    } else {
        kCTFontSystemFontType
    };
    new_ui_font_for_language(ui_type, pt_size, None)
}

#[cfg(target_os = "macos")]
fn make_ct_line(text: &str, font: &core_text::font::CTFont) -> core_text::line::CTLine {
    use core_foundation::attributed_string::CFMutableAttributedString;
    use core_foundation::base::{CFRange, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::CFString;
    use core_text::string_attributes::{
        kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
    };

    let mut attr_str = CFMutableAttributedString::new();
    let cf_text = CFString::new(text);
    attr_str.replace_str(&cf_text, CFRange::init(0, 0));
    let full_range = CFRange::init(0, attr_str.char_len());
    unsafe {
        attr_str.set_attribute(full_range, kCTFontAttributeName, font);
        attr_str.set_attribute(
            full_range,
            kCTForegroundColorFromContextAttributeName,
            &CFBoolean::true_value(),
        );
    }
    core_text::line::CTLine::new_with_attributed_string(attr_str.as_concrete_TypeRef())
}

#[cfg(target_os = "macos")]
fn rasterize_coretext_mask(
    title: &str,
    font_family: &str,
    weight_num: u16,
    rotate_deg: i16,
    max_len: f32,
    scale: f32,
    fg: Hsla,
) -> (f32, f32, Vec<u8>) {
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::context::{CGContext, CGTextDrawingMode};
    const K_CG_IMAGE_ALPHA_ONLY: u32 = 7;

    let font = resolve_ct_font(font_family, weight_num, TAB_FONT_SIZE as f64);

    let mut line = make_ct_line(title, &font);
    let mut bounds = line.get_typographic_bounds();
    if bounds.width as f32 > max_len {
        let mut chars: Vec<char> = title.chars().collect();
        while chars.len() > 1 {
            chars.pop();
            let candidate = format!("{}…", chars.iter().collect::<String>());
            let cand_line = make_ct_line(&candidate, &font);
            let cand_bounds = cand_line.get_typographic_bounds();
            line = cand_line;
            bounds = cand_bounds;
            if bounds.width as f32 <= max_len {
                break;
            }
        }
    }

    let label_len = (bounds.width as f32 + 4.0).max(16.0).ceil();
    let (w_logical, h_logical) = if rotate_deg == 0 {
        (label_len, TAB_TEXT_CROSS_AXIS)
    } else {
        (TAB_TEXT_CROSS_AXIS, label_len)
    };

    let bw = (w_logical * scale).round().max(1.0) as usize;
    let bh = (h_logical * scale).round().max(1.0) as usize;
    let mut mask = vec![0u8; bw * bh];

    let ctx = CGContext::create_bitmap_context(
        Some(mask.as_mut_ptr() as *mut _),
        bw,
        bh,
        8,
        bw,
        &CGColorSpace::create_device_gray(),
        K_CG_IMAGE_ALPHA_ONLY,
    );

    ctx.scale(scale as f64, scale as f64);
    ctx.set_text_drawing_mode(CGTextDrawingMode::CGTextFill);
    ctx.set_allows_antialiasing(true);
    ctx.set_should_antialias(true);
    ctx.set_allows_font_subpixel_positioning(true);
    ctx.set_should_subpixel_position_fonts(true);
    ctx.set_allows_font_subpixel_quantization(false);
    ctx.set_should_subpixel_quantize_fonts(false);

    // Disable LCD font-smoothing dilation on alpha-only bitmaps to avoid bloated, fuzzy stems.
    ctx.set_allows_font_smoothing(false);
    ctx.set_should_smooth_fonts(false);
    ctx.set_gray_fill_color(0.0, 1.0);

    // Snap text origin and baseline to exact physical device pixels so stems don't straddle rows.
    let s = scale as f64;
    let x_pad = (((label_len as f64 - bounds.width) * 0.5).max(0.0) * s).round() / s;
    let baseline_y = ((((TAB_TEXT_CROSS_AXIS as f64 - (bounds.ascent - bounds.descent)) * 0.5)
        .max(bounds.descent))
        * s)
        .round()
        / s;

    if rotate_deg == 0 {
        ctx.set_text_position(x_pad, baseline_y);
        line.draw(&ctx);
    } else if rotate_deg < 0 {
        // Left vertical tab (-90° screen / +90° CG Y-up): reads bottom-to-top, ascenders face left.
        ctx.translate(TAB_TEXT_CROSS_AXIS as f64, 0.0);
        ctx.rotate(std::f64::consts::FRAC_PI_2);
        ctx.set_text_position(x_pad, baseline_y);
        line.draw(&ctx);
    } else {
        // Right vertical tab (+90° screen / -90° CG Y-up): reads top-to-bottom, ascenders face right.
        ctx.translate(0.0, label_len as f64);
        ctx.rotate(-std::f64::consts::FRAC_PI_2);
        ctx.set_text_position(x_pad, baseline_y);
        line.draw(&ctx);
    }

    (w_logical, h_logical, mask)
}

#[cfg(not(target_os = "macos"))]
fn svg_font_family_stack(theme_family: &str) -> String {
    if matches!(theme_family, ".SystemUIFont" | ".AppleSystemUIFont") {
        return "'System Font', '.SF NS', 'Helvetica Neue', 'Helvetica', 'Segoe UI', 'Ubuntu', 'Noto Sans', 'DejaVu Sans', 'Arial', sans-serif".to_string();
    }
    let safe_family = theme_family.replace('\'', "");
    format!(
        "'{safe_family}', 'Helvetica Neue', 'Helvetica', 'Segoe UI', 'Ubuntu', 'Adwaita Sans', 'Cantarell', 'Noto Sans', 'DejaVu Sans', 'Arial', sans-serif"
    )
}

#[cfg(not(target_os = "macos"))]
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn build_tab_label_image(
    title: &str,
    font_family: &str,
    weight_num: u16,
    rotate_deg: i16,
    max_len: f32,
    scale: f32,
    fg: Hsla,
    cx: &App,
) -> CachedTabLabel {
    use gpui_kit::{DevicePixels, Size, SvgSize, SvgTextFont};

    let renderer = cx.svg_renderer();
    let font_stack = svg_font_family_stack(font_family);
    let weight_str = match weight_num {
        0..=449 => "400",
        450..=549 => "500",
        550..=649 => "600",
        _ => "700",
    };
    let svg_font = SvgTextFont {
        family: &font_stack,
        size: TAB_FONT_SIZE,
        weight: weight_str,
        style: "normal",
    };

    let measure = |text: &str| -> f32 {
        renderer
            .measure_text_width(text, &svg_font)
            .unwrap_or_else(|_| (text.chars().count() as f32) * 7.2)
    };

    let mut display = title.to_string();
    let mut measured = measure(&display);
    if measured > max_len {
        let mut chars: Vec<char> = title.chars().collect();
        while chars.len() > 1 {
            chars.pop();
            let candidate = format!("{}…", chars.iter().collect::<String>());
            let w = measure(&candidate);
            display = candidate;
            measured = w;
            if w <= max_len {
                break;
            }
        }
    }

    let label_len = (measured + 4.0).max(16.0).ceil();
    let (w_logical, h_logical) = if rotate_deg == 0 {
        (label_len, TAB_TEXT_CROSS_AXIS)
    } else {
        (TAB_TEXT_CROSS_AXIS, label_len)
    };
    let (r, g, b, _, _) = pack_rgba_u32(fg);
    let hex_fill = format!("#{r:02x}{g:02x}{b:02x}");
    let escaped_family = xml_escape(&font_stack);
    let escaped_text = xml_escape(&display);
    let svg_str = if rotate_deg == 0 {
        let cx = label_len * 0.5;
        let cy = TAB_TEXT_CROSS_AXIS * 0.5;
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{label_len}" height="{TAB_TEXT_CROSS_AXIS}" viewBox="0 0 {label_len} {TAB_TEXT_CROSS_AXIS}"><text x="{cx}" y="{cy}" fill="{hex_fill}" font-family="{escaped_family}" font-weight="{weight_str}" font-size="{TAB_FONT_SIZE}" text-anchor="middle" dominant-baseline="central">{escaped_text}</text></svg>"##
        )
    } else {
        let cx = TAB_TEXT_CROSS_AXIS * 0.5;
        let cy = label_len * 0.5;
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{TAB_TEXT_CROSS_AXIS}" height="{label_len}" viewBox="0 0 {TAB_TEXT_CROSS_AXIS} {label_len}"><text x="{cx}" y="{cy}" fill="{hex_fill}" font-family="{escaped_family}" font-weight="{weight_str}" font-size="{TAB_FONT_SIZE}" text-anchor="middle" dominant-baseline="central" transform="rotate({rotate_deg} {cx} {cy})">{escaped_text}</text></svg>"##
        )
    };

    let bw = (w_logical * scale).round().max(1.0) as i32;
    let bh = (h_logical * scale).round().max(1.0) as i32;
    let image = renderer
        .parse_svg(svg_str.as_bytes())
        .and_then(|parsed| renderer.render_parsed(&parsed, SvgSize::ExactSize(Size::new(DevicePixels(bw), DevicePixels(bh)))))
        .unwrap_or_else(|_| Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))])));

    CachedTabLabel {
        width: w_logical,
        height: h_logical,
        pixel_width: bw as u32,
        pixel_height: bh as u32,
        image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn coretext_tab_label_renders_exact_retina_dimensions_for_1x_and_2x() {
        let fg: Hsla = gpui_kit::rgba(0xffffffff).into();
        let (w1, h1, m1) = rasterize_coretext_mask(
            "README.md",
            "Inter",
            600,
            0,
            TAB_MAX_TEXT_LEN_HORIZONTAL,
            1.0,
            fg,
        );
        let (w2, h2, m2) = rasterize_coretext_mask(
            "README.md",
            "Inter",
            600,
            0,
            TAB_MAX_TEXT_LEN_HORIZONTAL,
            2.0,
            fg,
        );
        assert_eq!((w1, h1), (w2, h2));
        assert_eq!(m1.len(), (w1.round() as usize) * (h1.round() as usize));
        assert_eq!(m2.len(), ((w2 * 2.0).round() as usize) * ((h2 * 2.0).round() as usize));
        assert!(m1.iter().any(|&a| a > 0));
        assert!(m2.iter().any(|&a| a > 0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn coretext_tab_label_rotation_orientation_is_correct_for_left_and_right() {
        let fg: Hsla = gpui_kit::rgba(0xffffffff).into();
        // Heavy leading block 'M' followed by trailing dots so pixel mass clearly lies at the start of text.
        let sample = "MMM........";

        // Left (-90°): reads bottom-to-top, so start ('MMM') has more ink in the BOTTOM half.
        let (wl, hl, ml) = rasterize_coretext_mask(
            sample,
            "Helvetica Neue",
            600,
            tab_label_rotation_deg(true, TabPosition::Left),
            TAB_MAX_TEXT_LEN_VERTICAL,
            1.0,
            fg,
        );
        let (bw, bh) = (wl.round() as usize, hl.round() as usize);
        let mid_y = bh / 2;
        let top_sum_l: u64 = ml[..mid_y * bw].iter().map(|&a| a as u64).sum();
        let bot_sum_l: u64 = ml[mid_y * bw..].iter().map(|&a| a as u64).sum();
        assert!(
            bot_sum_l > top_sum_l,
            "left vertical tab must read bottom-to-top (bottom ink {bot_sum_l} > top ink {top_sum_l})"
        );

        // Right (+90°): reads top-to-bottom, so start ('MMM') has more ink in the TOP half.
        let (wr, hr, mr) = rasterize_coretext_mask(
            sample,
            "Helvetica Neue",
            600,
            tab_label_rotation_deg(true, TabPosition::Right),
            TAB_MAX_TEXT_LEN_VERTICAL,
            1.0,
            fg,
        );
        let (bwr, bhr) = (wr.round() as usize, hr.round() as usize);
        let mid_yr = bhr / 2;
        let top_sum_r: u64 = mr[..mid_yr * bwr].iter().map(|&a| a as u64).sum();
        let bot_sum_r: u64 = mr[mid_yr * bwr..].iter().map(|&a| a as u64).sum();
        assert!(
            top_sum_r > bot_sum_r,
            "right vertical tab must read top-to-bottom (top ink {top_sum_r} > bottom ink {bot_sum_r})"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn coretext_tab_label_truncates_long_titles_and_differentiates_weights() {
        let fg: Hsla = gpui_kit::rgba(0xeef2ffff).into();
        let long = "ThisIsAnExtremelyLongTabTitleThatMustTruncateCleanlyWithAnEllipsis.rs";
        let (w, _h, m) = rasterize_coretext_mask(
            long,
            "Inter",
            600,
            0,
            TAB_MAX_TEXT_LEN_VERTICAL,
            1.0,
            fg,
        );
        assert!(w <= TAB_MAX_TEXT_LEN_VERTICAL + 5.0);
        assert!(m.iter().any(|&a| a > 0));

        let (_, _, m_reg) = rasterize_coretext_mask(
            "Inspector",
            "Inter",
            400,
            0,
            TAB_MAX_TEXT_LEN_HORIZONTAL,
            2.0,
            fg,
        );
        let (_, _, m_semi) = rasterize_coretext_mask(
            "Inspector",
            "Inter",
            600,
            0,
            TAB_MAX_TEXT_LEN_HORIZONTAL,
            2.0,
            fg,
        );
        let sum_reg: u64 = m_reg.iter().map(|&a| a as u64).sum();
        let sum_semi: u64 = m_semi.iter().map(|&a| a as u64).sum();
        assert_ne!(sum_reg, sum_semi, "400 and 600 weights must produce distinct rasters");

        // Transparent pixels must carry foreground RGB (BGRA) with alpha=0 to prevent dark fringes.
        let bgra = raster_mask_to_bgra(&[0, 255], fg);
        let (r, g, b, a, _) = pack_rgba_u32(fg);
        assert_eq!(&bgra[0..4], &[b, g, r, 0]);
        assert_eq!(&bgra[4..8], &[b, g, r, a]);
    }
}
