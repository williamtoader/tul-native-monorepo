# Research & Architecture Reference: Crisp 1:1 Retina Tab Title Font Rendering (`T-188`)

**Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Tasks**: [tasks.md](./tasks.md)

**Implementation**:
- [tab_text.rs](../../crates/tul-gpui/src/views/tab_text.rs)
- [stack.rs](../../crates/tul-gpui/src/views/stack.rs)
- [model.rs](../../crates/tul-gpui/src/model.rs) (`hovered_tab` / `set_hovered_tab`)
- [Cargo.toml](../../crates/tul-gpui/Cargo.toml) (`image`, macOS-only `core-foundation`, `core-graphics`, `core-text`)

---

## 1. Timeline & Root Causes

### Phase 1 — Original Split Pipeline (GPUI text vs. SVG text)
- Horizontal tabs rendered via GPUI's native `TextSystem`, while vertical tabs rendered via `svg()` (`resvg` / `usvg` / `tiny_skia`).
- On macOS, themes requesting `"Inter"` (not installed or embedded in `AllAssets`) behaved differently in the two engines:
  - **GPUI `TextSystem::resolve_font_uncached`** (`gpui-0.3.0/src/text_system.rs:578-624`) fell back to `gpui::font("Helvetica")` with **`FontWeight::NORMAL` (400)**, dropping the requested `500`/`600` weight entirely.
  - **`usvg` / `fontdb`** preserved `font-weight` during fallback to `Helvetica.ttc`, resolving `500 -> 400` (Regular) and `600 -> 700` (Bold).
- As a result, active vertical tabs rendered Bold while active horizontal tabs rendered Regular.

### Phase 2 — Unified GPUI `svg()` Pipeline (Fuzzy on Retina)
- Unifying both orientations onto GPUI's `svg()` element fixed weight parity, but looked **fuzzy on Retina displays**:
  1. **4× Oversampling + Bilinear Downsampling**: GPUI's `paint_animated_svg` (`gpui-0.3.0/src/window.rs:5854-5887`) multiplies `ScaledPixels` (`logical * scale_factor`) by `SMOOTH_SVG_SCALE_FACTOR = 2.0`. On a 2× Retina display, a `96×18` logical label is rasterized at `384×72` and then downsampled 2× onto the screen using Metal's single-tap `mag_filter::linear` / `min_filter::linear` sampler with **no mipmaps**, softening thin `12.5px` glyph stems.
  2. **Unhinted Outline Rasterization**: `resvg`/`tiny_skia` rasterizes raw vector outlines without native macOS CoreText/CoreGraphics hinting or optical sizing.

### Phase 3 — Initial CoreText `RenderImage` (Still Bloated & Soft in Retina Pixel Inspection)
Inspecting Retina screenshots (`778×74` horizontal and `82×546` vertical) revealed four remaining causes of fuzziness/bloat:

1. **CoreGraphics LCD Font-Smoothing Dilation on Alpha-Only Bitmaps**
   - Enabling `ctx.set_should_smooth_fonts(true)` with `ctx.set_gray_fill_color(luminance, 1.0)` on a `kCGImageAlphaOnly` bitmap (`CGImageAlphaInfo = 7`) dilated every horizontal and vertical stem by 1–2 pixels with a soft gray bloom.
2. **Unsnapped Subpixel Coordinates (Two Places)**
   - Fractional `x_pad` and `baseline_y` inside `CGContext` caused horizontal stems and baselines to straddle two physical pixel rows, leaving full-width gray fringes.
   - Calling `window.paint_image(bounds, bounds, ...)` with raw Taffy `bounds` allowed `snap_bounds(bounds).size` to differ from `(pixel_width, pixel_height)` by ±1 device pixel when `bounds.origin` was fractional, triggering Metal linear resampling across the whole label.
3. **Black RGB on Transparent Pixels**
   - Storing `[0, 0, 0, 0]` for empty texels risks dark-halo bleeding whenever any texture coordinate is linearly interpolated.
4. **Heavy Static Fallback Weights**
   - Falling back to `Helvetica Neue` at `500` (Medium) for inactive tabs and `600 -> 0.36` (Bold) for active tabs produced overly thick, cramped letterforms compared to macOS's native variable optical-size San Francisco UI font.

---

## 2. Final Unified 1:1 Physical-Pixel Architecture

### Core Pipeline (`crates/tul-gpui/src/views/tab_text.rs`)
All tab titles (horizontal `0°`, left vertical `-90°`, right vertical `+90°`) go through ONE cached 1:1 device-pixel `RenderImage` pipeline:

- **Logical constants**:
  - `TAB_TEXT_CROSS_AXIS = 18.0`
  - `TAB_FONT_SIZE = 12.5`
  - `TAB_MAX_TEXT_LEN_VERTICAL = 160.0`
  - `TAB_MAX_TEXT_LEN_HORIZONTAL = 200.0`
  - `TAB_LABEL_CACHE_LIMIT = 512`
- **Cache key**: `(title, font_family, weight_num, rotate_deg, scale_x100, packed_rgba_u32)`
- **Cached value**: `CachedTabLabel { width, height, pixel_width, pixel_height, image: Arc<RenderImage> }`
- **GPU resource cleanup (Constitution Article V)**: On eviction (`map.len() >= TAB_LABEL_CACHE_LIMIT`), drained `RenderImage`s are explicitly released via `cx.drop_image(img, None)`.

### macOS Backend — Native CoreText + CoreGraphics
1. **Font resolution (`resolve_ct_font`)**:
   - If the requested family is installed (exact case-insensitive family name match, e.g., `"Menlo"`, `"Courier New"`, or user-installed `"Inter"`), use it directly with `kCTFontWeightTrait`.
   - If missing or `".SystemUIFont"` / `".AppleSystemUIFont"`, use macOS's native variable optical-size San Francisco UI font via `core_text::font::new_ui_font_for_language`:
     - Inactive (`weight_num < 550`): `kCTFontSystemFontType` (`400` Regular)
     - Active (`weight_num >= 550`): `kCTFontEmphasizedSystemFontType` (`600` Semibold)
2. **Crisp rasterization (`rasterize_coretext_mask`)**:
   - Allocate a 1-byte-per-pixel `kCGImageAlphaOnly` (`7`) bitmap at exact physical dimensions `(bw, bh) = ((w_logical * scale).round(), (h_logical * scale).round())`.
   - Enable antialiasing and subpixel positioning, **disable LCD font-smoothing dilation**:
     ```rust
     ctx.set_allows_font_smoothing(false);
     ctx.set_should_smooth_fonts(false);
     ctx.set_gray_fill_color(0.0, 1.0);
     ```
   - **Snap `x_pad` and `baseline_y` to exact physical device pixels**:
     ```rust
     let s = scale as f64;
     let x_pad = (((label_len as f64 - bounds.width) * 0.5).max(0.0) * s).round() / s;
     let baseline_y = ((((TAB_TEXT_CROSS_AXIS as f64 - (bounds.ascent - bounds.descent)) * 0.5)
         .max(bounds.descent))
         * s)
         .round()
         / s;
     ```
3. **CGContext Y-up rotation math**:
   - **Horizontal (`rotate_deg == 0`)**: `(label_len, TAB_TEXT_CROSS_AXIS)` — draw directly at `(x_pad, baseline_y)`.
   - **Left vertical (`rotate_deg == -90`, bottom-to-top, ascenders face left)**: `(TAB_TEXT_CROSS_AXIS, label_len)` — `translate(TAB_TEXT_CROSS_AXIS, 0.0)` then `rotate(+FRAC_PI_2)`.
   - **Right vertical (`rotate_deg == +90`, top-to-bottom, ascenders face right)**: `(TAB_TEXT_CROSS_AXIS, label_len)` — `translate(0.0, label_len)` then `rotate(-FRAC_PI_2)`.
4. **Fringe-free straight-alpha BGRA packing (`raster_mask_to_bgra`)**:
   - Empty pixels (`mask_a == 0 || a == 0`): **`[b, g, r, 0]`** (never `[0, 0, 0, 0]`).
   - Covered pixels: `[b, g, r, ((mask_a * a + 127) / 255)]`.

### Non-macOS Fallback
- Formats an SVG with explicit hex `fill` matching `fg` and rasterizes via `cx.svg_renderer().render_parsed(&parsed, SvgSize::ExactSize(Size::new(DevicePixels(bw), DevicePixels(bh))))` to bypass GPUI's `SMOOTH_SVG_SCALE_FACTOR = 2.0` blur and preserve exact 1:1 device pixels.

### 1:1 Painting & Hover (`crates/tul-gpui/src/views/stack.rs` & `model.rs`)
- Active tab uses weight `600`; inactive tab uses weight `400`.
- `WorkspaceModel::hovered_tab` tracks hovered **inactive** tabs so labels brighten to `theme.text_primary` on hover with zero re-renders on active tab hover.
- The `canvas` paint callback snaps `bounds.origin` to device pixels and paints with exact `(pixel_width / scale, pixel_height / scale)` size:
  ```rust
  let scale = window.scale_factor().max(1.0);
  let ox = (f32::from(bounds.origin.x) * scale).round() / scale;
  let oy = (f32::from(bounds.origin.y) * scale).round() / scale;
  let snapped = Bounds::new(
      point(px(ox), px(oy)),
      size(px(label_pw / scale), px(label_ph / scale)),
  );
  let _ = window.paint_image(snapped, snapped, Corners::default(), label_img.clone(), 0, false);
  ```
- Outer container retains `.test_text(title.clone())` so `libdevtuls` and `tul-ctl` continue to inspect tab titles identically across orientations.

---

## 3. Do-Not-Regress Invariants & Regression Tests

| Invariant | Regression Test (`crates/tul-gpui/src/views/tab_text.rs`) |
| :--- | :--- |
| Exact `1:1` bitmap dimensions for `1×` and `2×` Retina | `coretext_tab_label_renders_exact_retina_dimensions_for_1x_and_2x` |
| Left reads bottom-to-top (`-90°`), Right reads top-to-bottom (`+90°`) | `coretext_tab_label_rotation_orientation_is_correct_for_left_and_right` |
| Long titles truncate with `…`; `400` and `600` produce distinct rasters | `coretext_tab_label_truncates_long_titles_and_differentiates_weights` |
| Transparent pixels preserve foreground RGB `[b, g, r, 0]` | `coretext_tab_label_truncates_long_titles_and_differentiates_weights` |

### Quick Checklist Before Modifying Tab Text Rendering in the Future
1. Never use GPUI's `svg()` element for small text (`<= 14px`) on Retina — `SMOOTH_SVG_SCALE_FACTOR = 2.0` will blur it.
2. Never enable `set_should_smooth_fonts(true)` on `kCGImageAlphaOnly` bitmaps.
3. Always snap both CoreGraphics text positions (`x_pad`, `baseline_y`) and `window.paint_image` origin/size to exact `1.0 / scale_factor` device pixels.
4. Always store `[b, g, r, 0]` (not `[0, 0, 0, 0]`) for transparent pixels in `RenderImage` text masks.
5. Always call `cx.drop_image(...)` when evicting cached `RenderImage`s.
