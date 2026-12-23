use super::*;
use gpui_kit::{EntityId, Hsla, RenderImage, WeakEntity};
use std::cell::Cell;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MermaidViewportTarget {
    Inline(u64),
    Lightbox,
}

#[derive(Clone)]
pub(super) struct MermaidViewportTile {
    pub(super) image: Arc<RenderImage>,
    pub(super) content_hash: u64,
    pub(super) theme_id: tul_gpui::ThemeId,
    pub(super) scale_factor_x100: u16,
    pub(super) zoom_x1000: i32,
    pub(super) pan_x10: i32,
    pub(super) pan_y10: i32,
    pub(super) vw: u32,
    pub(super) vh: u32,
}

#[derive(Clone)]
pub(super) struct MermaidViewportState {
    pub(super) zoom: f32,
    pub(super) pan_x: f32,
    pub(super) pan_y: f32,
    pub(super) fit_zoom: f32,
    pub(super) is_auto_fit: bool,
    pub(super) fit_initialized: bool,
    pub(super) last_fit_vw: f32,
    pub(super) last_fit_vh: f32,
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(super) drag_anchor: Option<(Point<Pixels>, f32, f32)>,
    pub(super) tile: Option<MermaidViewportTile>,
    pub(super) in_flight: bool,
    pub(super) needs_rerender: bool,
}

impl Default for MermaidViewportState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            fit_zoom: 1.0,
            is_auto_fit: true,
            fit_initialized: false,
            last_fit_vw: 0.0,
            last_fit_vh: 0.0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            drag_anchor: None,
            tile: None,
            in_flight: false,
            needs_rerender: false,
        }
    }
}

#[derive(Clone)]
pub(super) struct MermaidLightboxState {
    key: MermaidRenderKey,
    title: String,
    viewport: MermaidViewportState,
}

#[derive(Clone, Default)]
pub(super) struct MarkdownPreviewState {
    pub(super) prepared: PreparedMarkdown,
    pub(super) rendered_rev: u64,
    pub(super) pending_epoch: u64,
    pub(super) frontmatter_collapsed: bool,
    pub(super) last_source_scroll_y: f32,
    pub(super) link_notice: Option<String>,
    pub(super) mermaid_blocks: Vec<(u64, String)>,
    pub(super) mermaid_cache: HashMap<MermaidRenderKey, MermaidRenderResult>,
    pub(super) mermaid_lru: VecDeque<MermaidRenderKey>,
    pub(super) mermaid_in_flight: HashSet<MermaidRenderKey>,
    pub(super) mermaid_viewports: HashMap<u64, MermaidViewportState>,
    pub(super) mermaid_source_visible: HashSet<u64>,
    pub(super) mermaid_copied_hash: Option<u64>,
    pub(super) mermaid_lightbox: Option<MermaidLightboxState>,
}

impl FileEditorPanel {
    pub(super) fn close_mermaid_lightbox(&mut self, cx: &mut App) {
        if let Some(mut lb) = self.md_preview_state.mermaid_lightbox.take()
            && let Some(tile) = lb.viewport.tile.take()
        {
            cx.drop_image(tile.image, None);
        }
    }

    pub(super) fn clear_mermaid_cache(&mut self, cx: &mut App) {
        self.md_preview_state.mermaid_cache.clear();
        self.md_preview_state.mermaid_lru.clear();
        self.md_preview_state.mermaid_in_flight.clear();
        for (_, mut vp) in self.md_preview_state.mermaid_viewports.drain() {
            if let Some(tile) = vp.tile.take() {
                cx.drop_image(tile.image, None);
            }
        }
        self.close_mermaid_lightbox(cx);
    }

    pub(super) fn ensure_mermaid_renders(
        &mut self,
        theme: &tul_gpui::Theme,
        scale_factor: f32,
        cli_fallback: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.md_preview_state.mermaid_blocks.is_empty() {
            return;
        }
        let scale = scale_factor.clamp(1.0, 3.0);
        let scale_factor_x100 = (scale * 100.0).round() as u16;
        let palette = MermaidPalette::from_theme(theme);

        for (hash, source) in self.md_preview_state.mermaid_blocks.clone() {
            let key = MermaidRenderKey {
                content_hash: hash,
                theme_id: theme.id,
                scale_factor_x100,
            };
            if self.md_preview_state.mermaid_cache.contains_key(&key)
                || self.md_preview_state.mermaid_in_flight.contains(&key)
            {
                continue;
            }
            self.md_preview_state.mermaid_in_flight.insert(key);
            let pal = palette.clone();
            let cli = cli_fallback.clone();
            cx.spawn(async move |weak, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        render_mermaid_block(&source, &pal, scale, cli.as_deref())
                    })
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    this.md_preview_state.mermaid_in_flight.remove(&key);
                    this.md_preview_state.mermaid_cache.insert(key, result);
                    if let Some(vp) = this.md_preview_state.mermaid_viewports.get_mut(&key.content_hash)
                        && let Some(tile) = vp.tile.take()
                    {
                        cx.drop_image(tile.image, None);
                    }
                    this.md_preview_state.mermaid_lru.retain(|k| *k != key);
                    this.md_preview_state.mermaid_lru.push_back(key);
                    while this.md_preview_state.mermaid_lru.len() > 32 {
                        if let Some(old_key) = this.md_preview_state.mermaid_lru.pop_front() {
                            this.md_preview_state.mermaid_cache.remove(&old_key);
                            if let Some(vp) = this
                                .md_preview_state
                                .mermaid_viewports
                                .get_mut(&old_key.content_hash)
                                && vp
                                    .tile
                                    .as_ref()
                                    .is_some_and(|t| t.theme_id == old_key.theme_id)
                                && let Some(tile) = vp.tile.take()
                            {
                                cx.drop_image(tile.image, None);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn mermaid_viewport_mut(
        &mut self,
        target: MermaidViewportTarget,
    ) -> Option<&mut MermaidViewportState> {
        match target {
            MermaidViewportTarget::Inline(hash) => {
                Some(self.md_preview_state.mermaid_viewports.entry(hash).or_default())
            }
            MermaidViewportTarget::Lightbox => self
                .md_preview_state
                .mermaid_lightbox
                .as_mut()
                .map(|lb| &mut lb.viewport),
        }
    }

    fn mermaid_fallback_size(target: MermaidViewportTarget, diag_h: u32) -> (f32, f32, f32) {
        match target {
            MermaidViewportTarget::Inline(_) => (640.0, (diag_h as f32).clamp(220.0, 480.0), 1.0),
            MermaidViewportTarget::Lightbox => (960.0, 680.0, 2.5),
        }
    }

    fn clamp_mermaid_pan(
        vp: &mut MermaidViewportState,
        vw: f32,
        vh: f32,
        diag_w: u32,
        diag_h: u32,
    ) {
        let dw = (diag_w.max(1) as f32) * vp.zoom;
        let dh = (diag_h.max(1) as f32) * vp.zoom;
        let vis_x = 40.0_f32.min(dw * 0.5).min(vw * 0.5);
        let vis_y = 40.0_f32.min(dh * 0.5).min(vh * 0.5);
        vp.pan_x = vp.pan_x.clamp(vis_x - dw, vw - vis_x);
        vp.pan_y = vp.pan_y.clamp(vis_y - dh, vh - vis_y);
    }

    pub(super) fn mermaid_viewport_fit(
        &mut self,
        target: MermaidViewportTarget,
        diag_w: u32,
        diag_h: u32,
    ) {
        let (fb_w, fb_h, max_fit) = Self::mermaid_fallback_size(target, diag_h);
        if let Some(vp) = self.mermaid_viewport_mut(target) {
            let b = vp.bounds.get();
            let vw = if f32::from(b.size.width) > 8.0 {
                f32::from(b.size.width)
            } else {
                fb_w
            };
            let vh = if f32::from(b.size.height) > 8.0 {
                f32::from(b.size.height)
            } else {
                fb_h
            };
            let dw = (diag_w.max(1)) as f32;
            let dh = (diag_h.max(1)) as f32;
            let fit_zoom = (((vw - 24.0).max(40.0) / dw).min((vh - 24.0).max(40.0) / dh))
                .clamp(0.15, max_fit);
            vp.fit_zoom = fit_zoom;
            vp.zoom = fit_zoom;
            vp.pan_x = (vw - dw * fit_zoom) * 0.5;
            vp.pan_y = (vh - dh * fit_zoom) * 0.5;
            vp.is_auto_fit = true;
            vp.fit_initialized = true;
        }
    }

    pub(super) fn mermaid_viewport_zoom_at(
        &mut self,
        target: MermaidViewportTarget,
        factor: f32,
        anchor: Option<(f32, f32)>,
        diag_w: u32,
        diag_h: u32,
    ) {
        let (fb_w, fb_h, _) = Self::mermaid_fallback_size(target, diag_h);
        if let Some(vp) = self.mermaid_viewport_mut(target) {
            let b = vp.bounds.get();
            let vw = if f32::from(b.size.width) > 8.0 {
                f32::from(b.size.width)
            } else {
                fb_w
            };
            let vh = if f32::from(b.size.height) > 8.0 {
                f32::from(b.size.height)
            } else {
                fb_h
            };
            let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
            let old_zoom = vp.zoom.max(0.05);
            let new_zoom = (old_zoom * factor).clamp(0.15, 10.0);
            let ratio = new_zoom / old_zoom;
            vp.pan_x = ax - (ax - vp.pan_x) * ratio;
            vp.pan_y = ay - (ay - vp.pan_y) * ratio;
            vp.zoom = new_zoom;
            vp.is_auto_fit = false;
            vp.fit_initialized = true;
            Self::clamp_mermaid_pan(vp, vw, vh, diag_w, diag_h);
        }
    }

    pub(super) fn mermaid_viewport_pan_by(
        &mut self,
        target: MermaidViewportTarget,
        dx: f32,
        dy: f32,
        diag_w: u32,
        diag_h: u32,
    ) {
        let (fb_w, fb_h, _) = Self::mermaid_fallback_size(target, diag_h);
        if let Some(vp) = self.mermaid_viewport_mut(target) {
            let b = vp.bounds.get();
            let vw = if f32::from(b.size.width) > 8.0 {
                f32::from(b.size.width)
            } else {
                fb_w
            };
            let vh = if f32::from(b.size.height) > 8.0 {
                f32::from(b.size.height)
            } else {
                fb_h
            };
            vp.pan_x += dx;
            vp.pan_y += dy;
            vp.is_auto_fit = false;
            vp.fit_initialized = true;
            Self::clamp_mermaid_pan(vp, vw, vh, diag_w, diag_h);
        }
    }

    pub(super) fn ensure_mermaid_viewport_tiles(
        &mut self,
        theme: &tul_gpui::Theme,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let scale_factor = scale_factor.clamp(1.0, 3.0);
        let scale_factor_x100 = (scale_factor * 100.0).round() as u16;
        let theme_id = theme.id;

        let mut targets: Vec<(MermaidViewportTarget, MermaidRenderKey)> = self
            .md_preview_state
            .mermaid_blocks
            .iter()
            .map(|(hash, _)| {
                (
                    MermaidViewportTarget::Inline(*hash),
                    MermaidRenderKey {
                        content_hash: *hash,
                        theme_id,
                        scale_factor_x100,
                    },
                )
            })
            .collect();
        if let Some(ref lb) = self.md_preview_state.mermaid_lightbox {
            targets.push((MermaidViewportTarget::Lightbox, lb.key));
        }

        for (target, key) in targets {
            let Some(MermaidRenderResult::Ready {
                tree,
                width,
                height,
                ..
            }) = self.md_preview_state.mermaid_cache.get(&key).cloned()
            else {
                continue;
            };

            let (fallback_vw, fallback_vh, max_fit) = Self::mermaid_fallback_size(target, height);
            let Some(vp) = self.mermaid_viewport_mut(target) else {
                continue;
            };

            let b = vp.bounds.get();
            let measured_vw = f32::from(b.size.width);
            let measured_vh = f32::from(b.size.height);
            let has_measured = measured_vw > 8.0 && measured_vh > 8.0;
            let vw = if has_measured {
                measured_vw
            } else {
                fallback_vw
            };
            let vh = if has_measured {
                measured_vh
            } else {
                fallback_vh
            };

            let diag_w = (width.max(1)) as f32;
            let diag_h = (height.max(1)) as f32;
            let fit_zoom = (((vw - 24.0).max(40.0) / diag_w).min((vh - 24.0).max(40.0) / diag_h))
                .clamp(0.15, max_fit);
            vp.fit_zoom = fit_zoom;

            if !vp.fit_initialized
                || (vp.is_auto_fit
                    && has_measured
                    && ((vp.last_fit_vw - vw).abs() > 2.0
                        || (vp.last_fit_vh - vh).abs() > 2.0))
            {
                vp.zoom = fit_zoom;
                vp.pan_x = (vw - diag_w * fit_zoom) * 0.5;
                vp.pan_y = (vh - diag_h * fit_zoom) * 0.5;
                if has_measured {
                    vp.fit_initialized = true;
                    vp.last_fit_vw = vw;
                    vp.last_fit_vh = vh;
                }
            }

            let vw_u32 = vw.round().max(1.0) as u32;
            let vh_u32 = vh.round().max(1.0) as u32;
            let zoom = vp.zoom;
            let pan_x = vp.pan_x;
            let pan_y = vp.pan_y;
            let zoom_x1000 = (zoom * 1000.0).round() as i32;
            let pan_x10 = (pan_x * 10.0).round() as i32;
            let pan_y10 = (pan_y * 10.0).round() as i32;

            let matches_tile = vp.tile.as_ref().is_some_and(|t| {
                t.content_hash == key.content_hash
                    && t.theme_id == key.theme_id
                    && t.scale_factor_x100 == scale_factor_x100
                    && t.zoom_x1000 == zoom_x1000
                    && t.pan_x10 == pan_x10
                    && t.pan_y10 == pan_y10
                    && t.vw == vw_u32
                    && t.vh == vh_u32
            });
            if matches_tile {
                continue;
            }

            if vp.in_flight {
                vp.needs_rerender = true;
                continue;
            }

            vp.in_flight = true;
            vp.needs_rerender = false;

            cx.spawn(async move |weak, cx| {
                let rendered = cx
                    .background_executor()
                    .spawn(async move {
                        render_svg_viewport_to_render_image(
                            &tree,
                            vw_u32,
                            vh_u32,
                            scale_factor,
                            zoom,
                            pan_x,
                            pan_y,
                        )
                    })
                    .await;

                let _ = weak.update(cx, |this, cx| {
                    let vp_opt = match target {
                        MermaidViewportTarget::Inline(h) => {
                            this.md_preview_state.mermaid_viewports.get_mut(&h)
                        }
                        MermaidViewportTarget::Lightbox => this
                            .md_preview_state
                            .mermaid_lightbox
                            .as_mut()
                            .filter(|lb| lb.key == key)
                            .map(|lb| &mut lb.viewport),
                    };
                    if let Some(vp) = vp_opt {
                        vp.in_flight = false;
                        if let Ok(image) = rendered {
                            let new_tile = MermaidViewportTile {
                                image,
                                content_hash: key.content_hash,
                                theme_id: key.theme_id,
                                scale_factor_x100,
                                zoom_x1000,
                                pan_x10,
                                pan_y10,
                                vw: vw_u32,
                                vh: vh_u32,
                            };
                            if let Some(old_tile) = vp.tile.replace(new_tile) {
                                cx.drop_image(old_tile.image, None);
                            }
                        }
                        vp.needs_rerender = false;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn export_mermaid_diagram(
        &mut self,
        svg: String,
        idx: usize,
        default_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let suggested = format!("diagram-{idx}.svg");
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(mut path))) = rx.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("svg");
            }
            let is_png = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"));
            let write_res = cx
                .background_executor()
                .spawn(async move {
                    if is_png {
                        let bytes = rasterize_svg_to_png_bytes(&svg, 2.0)?;
                        std::fs::write(&path, bytes)
                            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                    } else {
                        std::fs::write(&path, svg)
                            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                    }
                    Ok::<PathBuf, String>(path)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.md_preview_state.link_notice = Some(match write_res {
                    Ok(p) => format!("Exported Mermaid diagram to {}", p.display()),
                    Err(e) => e,
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn schedule_markdown_refresh(
        &mut self,
        text: String,
        rev: u64,
        debounce_ms: u64,
        cx: &mut Context<Self>,
    ) {
        self.md_preview_state.pending_epoch += 1;
        let epoch = self.md_preview_state.pending_epoch;
        cx.spawn(async move |weak, cx| {
            if debounce_ms > 0 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(debounce_ms))
                    .await;
            }
            let (prepared, mermaid_blocks) = cx
                .background_executor()
                .spawn(async move {
                    let prepared = prepare_markdown_preview(
                        &text,
                        DEFAULT_MAX_PREVIEW_BYTES,
                        DEFAULT_MAX_PREVIEW_LINES,
                    );
                    let blocks = extract_mermaid_blocks(&prepared.body);
                    (prepared, blocks)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.md_preview_state.pending_epoch != epoch {
                    return;
                }
                this.md_preview_state.prepared = prepared;
                this.md_preview_state.mermaid_blocks = mermaid_blocks;
                this.md_preview_state.rendered_rev = rev;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn set_markdown_mode(&mut self, mode: MarkdownPreviewMode, cx: &mut Context<Self>) {
        if !self.is_markdown {
            return;
        }
        self.md_mode = mode;
        if mode != MarkdownPreviewMode::Source
            && self.md_preview_state.rendered_rev != self.buffer_rev
        {
            let text = self.editor_state.read(cx).value().to_string();
            self.schedule_markdown_refresh(text, self.buffer_rev, 0, cx);
        }
        cx.notify();
    }

    pub(super) fn scroll_to_markdown_line(
        &mut self,
        line1: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_line0 = line1.saturating_sub(1);
        let total_lines = self
            .md_preview_state
            .prepared
            .total_lines
            .max(self.editor_state.read(cx).text().lines_len())
            .max(1);
        if self.md_mode != MarkdownPreviewMode::Preview {
            self.editor_state.update(cx, |ed, cx| {
                let max_line = ed.text().lines_len().saturating_sub(1) as u32;
                let pos = Position::new(target_line0.min(max_line), 0);
                ed.unfold_at(pos, cx);
                ed.set_cursor_position(pos, window, cx);
                ed.focus(window, cx);
            });
        }
        if self.md_mode != MarkdownPreviewMode::Source {
            let max_y = f32::from(self.md_preview_scroll_handle.max_offset().y);
            if max_y > 0.0 {
                let ratio = (target_line0 as f32 / total_lines as f32).clamp(0.0, 1.0);
                self.md_preview_scroll_handle
                    .set_offset(gpui_kit::point(px(0.0), px(-(ratio * max_y))));
            }
        }
        cx.notify();
    }

    pub(super) fn scroll_to_markdown_anchor(
        &mut self,
        slug: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_line = self
            .md_preview_state
            .prepared
            .headings
            .iter()
            .find(|h| h.slug.eq_ignore_ascii_case(slug) || slugify_heading(&h.title) == slug)
            .map(|h| h.line);
        if let Some(line1) = target_line {
            self.md_preview_state.link_notice = None;
            self.scroll_to_markdown_line(line1, window, cx);
        } else {
            self.md_preview_state.link_notice = Some(format!("Heading not found: #{slug}"));
            cx.notify();
        }
    }

    pub(super) fn render_markdown_preview(
        &self,
        theme: &tul_gpui::Theme,
        project_root: &std::path::Path,
        scale_factor_x100: u16,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let prepared = &self.md_preview_state.prepared;
        let is_mdx = self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mdx"));

        let mut scroll_col = div()
            .id("file-editor-md-preview")
            .test_support()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .track_scroll(&self.md_preview_scroll_handle)
            .px(px(24.0))
            .py(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0));

        if let Some(ref notice) = self.md_preview_state.link_notice {
            scroll_col = scroll_col.child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border_active_stack)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(theme.text_secondary)
                            .truncate()
                            .child(notice.clone()),
                    )
                    .child(
                        Button::new("md-link-notice-close")
                            .ghost()
                            .xsmall()
                            .min_w(px(22.0))
                            .label("×")
                            .tooltip("Dismiss")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.md_preview_state.link_notice = None;
                                cx.notify();
                            })),
                    ),
            );
        }

        if let Some(ref fm) = prepared.frontmatter
            && !fm.is_empty()
        {
            let collapsed = self.md_preview_state.frontmatter_collapsed;
            let mut card = div()
                .flex_none()
                .w_full()
                .rounded(px(6.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("md-frontmatter-toggle")
                        .test_support()
                        .flex_none()
                        .w_full()
                        .px(px(10.0))
                        .py(px(5.0))
                        .bg(theme.bg_header)
                        .border_b_1()
                        .when(collapsed, |d| d.border_b_0())
                        .border_color(theme.border)
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.md_preview_state.frontmatter_collapsed =
                                !this.md_preview_state.frontmatter_collapsed;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child(format!("Frontmatter ({})", fm.len())),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(theme.text_secondary)
                                .child(if collapsed { "Show" } else { "Hide" }),
                        ),
                );
            if !collapsed {
                let mut rows = div()
                    .flex_none()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0));
                for (k, v) in fm {
                    rows = rows.child(
                        div()
                            .flex_none()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .gap(px(8.0))
                            .when(!k.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.0))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.text_secondary)
                                        .child(format!("{k}:")),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_primary)
                                    .child(v.clone()),
                            ),
                    );
                }
                card = card.child(rows);
            }
            scroll_col = scroll_col.child(card);
        }

        if prepared.body.trim().is_empty() && prepared.frontmatter.is_none() {
            scroll_col = scroll_col.child(
                div()
                    .flex_none()
                    .w_full()
                    .py(px(24.0))
                    .text_size(px(12.5))
                    .text_color(theme.text_secondary)
                    .child("Empty Markdown document"),
            );
        } else {
            let weak_link = cx.entity().downgrade();
            let weak_mermaid = cx.entity().downgrade();
            let mermaid_entity = cx.entity_id();
            let studio_link = self.studio.clone();
            let doc_path = self.path.clone();
            let workspace_root = project_root.to_path_buf();
            let mermaid_theme = theme.clone();
            let mermaid_root = project_root.to_path_buf();
            let mut tv = TextView::markdown("file-editor-md-preview-text", prepared.body.clone())
                .selectable(true)
                .markdown_block_parser(|node, _| {
                    if let markdown_ast::Node::Code(code) = node
                        && code
                            .lang
                            .as_deref()
                            .is_some_and(|l| l.eq_ignore_ascii_case("mermaid"))
                    {
                        let hash = hash_mermaid_source(&code.value);
                        return Some(
                            MarkdownNode::new("mermaid", (hash, code.value.clone()))
                                .text(code.value.clone()),
                        );
                    }
                    None
                })
                .markdown_block_renderer("mermaid", move |node, _, cx| {
                    let Some((hash, src)) = node.data::<(u64, String)>().cloned() else {
                        return div().into_any_element();
                    };
                    let key = MermaidRenderKey {
                        content_hash: hash,
                        theme_id: mermaid_theme.id,
                        scale_factor_x100,
                    };
                    let (idx, cached_res, show_source, copied, vp_state) =
                        if let Some(panel) = weak_mermaid.upgrade() {
                            let p = panel.read(cx);
                            let idx = p
                                .md_preview_state
                                .mermaid_blocks
                                .iter()
                                .position(|(h, _)| *h == hash)
                                .unwrap_or(0);
                            (
                                idx,
                                p.md_preview_state.mermaid_cache.get(&key).cloned(),
                                p.md_preview_state.mermaid_source_visible.contains(&hash),
                                p.md_preview_state.mermaid_copied_hash == Some(hash),
                                p.md_preview_state.mermaid_viewports.get(&hash).cloned(),
                            )
                        } else {
                            (0, None, false, false, None)
                        };

                    let kind_label = classify_mermaid_header(&src)
                        .unwrap_or(MermaidDiagramKind::Unsupported("Mermaid".to_string()))
                        .badge();
                    let ready_info = match &cached_res {
                        Some(MermaidRenderResult::Ready {
                            svg,
                            width,
                            height,
                            ..
                        }) => Some((svg.clone(), *width, *height)),
                        _ => None,
                    };

                    let weak_toggle = weak_mermaid.clone();
                    let weak_copy = weak_mermaid.clone();
                    let weak_zoom = weak_mermaid.clone();
                    let weak_export = weak_mermaid.clone();
                    let src_copy = src.clone();
                    let title_zoom = format!("Mermaid · {kind_label}");
                    let export_root = mermaid_root.clone();

                    let mut header = div()
                        .flex_none()
                        .w_full()
                        .px(px(10.0))
                        .py(px(5.0))
                        .bg(mermaid_theme.bg_header)
                        .border_b_1()
                        .border_color(mermaid_theme.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(mermaid_theme.text_secondary)
                                .child(format!("Mermaid · {kind_label}")),
                        );

                    let mut actions = div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new(SharedString::from(format!(
                                "md-mermaid-toggle-source-{idx}"
                            )))
                            .xsmall()
                            .min_w(px(22.0))
                            .when(show_source, |b| b.primary())
                            .when(!show_source, |b| b.ghost())
                            .label(if show_source { "Diagram" } else { "Source" })
                            .tooltip("Toggle Mermaid Diagram / Source")
                            .on_click(move |_, _, cx| {
                                if let Some(panel) = weak_toggle.upgrade() {
                                    panel.update(cx, |this, cx| {
                                        if !this
                                            .md_preview_state
                                            .mermaid_source_visible
                                            .remove(&hash)
                                        {
                                            this.md_preview_state
                                                .mermaid_source_visible
                                                .insert(hash);
                                        }
                                        cx.notify();
                                    });
                                }
                            }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("md-mermaid-copy-{idx}")))
                                .ghost()
                                .xsmall()
                                .min_w(px(22.0))
                                .label(if copied { "Copied" } else { "Copy" })
                                .tooltip("Copy Mermaid Source")
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        src_copy.clone(),
                                    ));
                                    if let Some(panel) = weak_copy.upgrade() {
                                        panel.update(cx, |this, cx| {
                                            this.md_preview_state.mermaid_copied_hash = Some(hash);
                                            cx.notify();
                                        });
                                    }
                                }),
                        );

                    if let Some((svg_export, diag_w, diag_h)) = ready_info.clone() {
                        let inline_zoom_pct = vp_state
                            .as_ref()
                            .map_or(100, |v| (v.zoom * 100.0).round() as i32);
                        let weak_zoom_out = weak_mermaid.clone();
                        let weak_zoom_fit = weak_mermaid.clone();
                        let weak_zoom_in = weak_mermaid.clone();
                        actions = actions
                            .child(
                                Button::new(SharedString::from(format!(
                                    "md-mermaid-inline-zoom-out-{idx}"
                                )))
                                .ghost()
                                .xsmall()
                                .min_w(px(22.0))
                                .label("-")
                                .tooltip("Zoom Out Diagram")
                                .on_click(move |_, _, cx| {
                                    if let Some(panel) = weak_zoom_out.upgrade() {
                                        panel.update(cx, |this, cx| {
                                            this.mermaid_viewport_zoom_at(
                                                MermaidViewportTarget::Inline(hash),
                                                0.8,
                                                None,
                                                diag_w,
                                                diag_h,
                                            );
                                            cx.notify();
                                        });
                                    }
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "md-mermaid-inline-zoom-fit-{idx}"
                                )))
                                .ghost()
                                .xsmall()
                                .min_w(px(22.0))
                                .label(format!("{inline_zoom_pct}%"))
                                .tooltip("Fit Diagram to Card")
                                .on_click(move |_, _, cx| {
                                    if let Some(panel) = weak_zoom_fit.upgrade() {
                                        panel.update(cx, |this, cx| {
                                            this.mermaid_viewport_fit(
                                                MermaidViewportTarget::Inline(hash),
                                                diag_w,
                                                diag_h,
                                            );
                                            cx.notify();
                                        });
                                    }
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "md-mermaid-inline-zoom-in-{idx}"
                                )))
                                .ghost()
                                .xsmall()
                                .min_w(px(22.0))
                                .label("+")
                                .tooltip("Zoom In Diagram")
                                .on_click(move |_, _, cx| {
                                    if let Some(panel) = weak_zoom_in.upgrade() {
                                        panel.update(cx, |this, cx| {
                                            this.mermaid_viewport_zoom_at(
                                                MermaidViewportTarget::Inline(hash),
                                                1.25,
                                                None,
                                                diag_w,
                                                diag_h,
                                            );
                                            cx.notify();
                                        });
                                    }
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!("md-mermaid-zoom-{idx}")))
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label("Zoom")
                                    .tooltip("Open Diagram Lightbox")
                                    .on_click(move |_, _, cx| {
                                        if let Some(panel) = weak_zoom.upgrade() {
                                            panel.update(cx, |this, cx| {
                                                this.close_mermaid_lightbox(cx);
                                                this.md_preview_state.mermaid_lightbox =
                                                    Some(MermaidLightboxState {
                                                        key,
                                                        title: title_zoom.clone(),
                                                        viewport: MermaidViewportState::default(),
                                                    });
                                                cx.notify();
                                            });
                                        }
                                    }),
                            )
                            .child(
                                Button::new(SharedString::from(format!("md-mermaid-export-{idx}")))
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label("Export")
                                    .tooltip("Export Diagram as SVG or PNG")
                                    .on_click(move |_, _, cx| {
                                        if let Some(panel) = weak_export.upgrade() {
                                            let dir = export_root.clone();
                                            let svg_c = svg_export.clone();
                                            panel.update(cx, |this, cx| {
                                                this.export_mermaid_diagram(svg_c, idx, dir, cx);
                                            });
                                        }
                                    }),
                            );
                    }

                    header = header.child(actions);

                    let body_el = if show_source {
                        div()
                            .flex_none()
                            .w_full()
                            .p(px(12.0))
                            .font_family(mermaid_theme.mono_font_family.clone())
                            .text_size(px(11.5))
                            .text_color(mermaid_theme.text_primary)
                            .child(src.clone())
                            .into_any_element()
                    } else {
                        match cached_res {
                            Some(MermaidRenderResult::Ready { width, height, .. }) => {
                                let card_h = (height as f32).clamp(220.0, 480.0);
                                div()
                                    .flex_none()
                                    .w_full()
                                    .h(px(card_h))
                                    .overflow_hidden()
                                    .child(render_mermaid_viewport_el(
                                        SharedString::from(format!("md-mermaid-viewport-{idx}")),
                                        MermaidViewportTarget::Inline(hash),
                                        width,
                                        height,
                                        vp_state,
                                        weak_mermaid.clone(),
                                        mermaid_entity,
                                        false,
                                        mermaid_theme.text_secondary,
                                    ))
                                    .into_any_element()
                            }
                            Some(MermaidRenderResult::Error { message }) => div()
                                .flex_none()
                                .w_full()
                                .p(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xef44441f))
                                        .text_size(px(11.0))
                                        .text_color(mermaid_theme.danger)
                                        .child(message),
                                )
                                .child(
                                    div()
                                        .font_family(mermaid_theme.mono_font_family.clone())
                                        .text_size(px(11.5))
                                        .text_color(mermaid_theme.text_secondary)
                                        .child(src.clone()),
                                )
                                .into_any_element(),
                            Some(MermaidRenderResult::Unsupported { kind }) => div()
                                .flex_none()
                                .w_full()
                                .p(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(mermaid_theme.text_secondary)
                                        .child(format!("Unsupported Mermaid diagram type: {kind}")),
                                )
                                .child(
                                    div()
                                        .font_family(mermaid_theme.mono_font_family.clone())
                                        .text_size(px(11.5))
                                        .text_color(mermaid_theme.text_secondary)
                                        .child(src.clone()),
                                )
                                .into_any_element(),
                            None => div()
                                .flex_none()
                                .w_full()
                                .p(px(12.0))
                                .text_size(px(11.5))
                                .text_color(mermaid_theme.text_secondary)
                                .child("Rendering Mermaid diagram…")
                                .into_any_element(),
                        }
                    };

                    div()
                        .id(SharedString::from(format!("md-mermaid-card-{idx}")))
                        .test_support()
                        .flex_none()
                        .w_auto()
                        .px(px(50.0))
                        .rounded(px(6.0))
                        .bg(mermaid_theme.bg_panel)
                        .border_1()
                        .border_color(mermaid_theme.border)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(header)
                        .child(body_el)
                        .into_any_element()
                })
                .on_link_click(move |href, _, window, cx| {
                    match resolve_markdown_link(href.as_ref(), &doc_path, &workspace_root) {
                        MarkdownLinkTarget::WorkspaceFile { path, line } => {
                            if path.is_file() {
                                studio_link.update(cx, |s, cx| {
                                    s.open_file_in_workspace(
                                        path,
                                        line.map(|l| (l.saturating_sub(1), 0)),
                                        cx,
                                    );
                                });
                            } else {
                                let _ = weak_link.update(cx, |this, cx| {
                                    this.md_preview_state.link_notice =
                                        Some(format!("File not found: {}", path.display()));
                                    cx.notify();
                                });
                            }
                        }
                        MarkdownLinkTarget::Anchor(slug) => {
                            let _ = weak_link.update(cx, |this, cx| {
                                this.scroll_to_markdown_anchor(&slug, window, cx);
                            });
                        }
                        MarkdownLinkTarget::ExternalUrl(url) => {
                            cx.open_url(&url);
                        }
                        MarkdownLinkTarget::Blocked(reason) => {
                            let _ = weak_link.update(cx, |this, cx| {
                                this.md_preview_state.link_notice = Some(reason);
                                cx.notify();
                            });
                        }
                    }
                });
            if is_mdx {
                tv = tv.markdown_mdx();
            }
            scroll_col = scroll_col.child(
                div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .text_size(px(13.5))
                    .text_color(theme.text_primary)
                    .child(tv),
            );
        }

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_hidden()
            .bg(theme.bg_editor)
            .flex()
            .flex_col()
            .child(scroll_col)
            .into_any_element()
    }

    pub(super) fn render_mermaid_lightbox(
        &self,
        lb: MermaidLightboxState,
        theme: &tul_gpui::Theme,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let cached = self.md_preview_state.mermaid_cache.get(&lb.key).cloned();
        let zoom_pct = (lb.viewport.zoom * 100.0).round() as i32;
        let weak_panel = cx.entity().downgrade();
        let self_entity = cx.entity_id();
        let diag_dims = match &cached {
            Some(MermaidRenderResult::Ready { width, height, .. }) => Some((*width, *height)),
            _ => None,
        };
        let body = match cached {
            Some(MermaidRenderResult::Ready { width, height, .. }) => div()
                .id("md-mermaid-lightbox-scroll")
                .test_support()
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_hidden()
                .child(render_mermaid_viewport_el(
                    SharedString::from("md-mermaid-lightbox-viewport"),
                    MermaidViewportTarget::Lightbox,
                    width,
                    height,
                    Some(lb.viewport.clone()),
                    weak_panel,
                    self_entity,
                    true,
                    theme.text_secondary,
                ))
                .into_any_element(),
            _ => div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("Diagram unavailable")
                .into_any_element(),
        };

        div()
            .id("md-mermaid-lightbox")
            .test_support()
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .bg(rgba(0x000000aa))
            .p(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_mermaid_lightbox(cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("md-mermaid-lightbox-card")
                    .test_support()
                    .w_full()
                    .h_full()
                    .max_w(px(1100.0))
                    .max_h(px(800.0))
                    .rounded(px(8.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border_active_stack)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .px(px(12.0))
                            .py(px(8.0))
                            .bg(theme.bg_header)
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(lb.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        Button::new("md-mermaid-lightbox-zoom-out")
                                            .ghost()
                                            .xsmall()
                                            .min_w(px(22.0))
                                            .label("-")
                                            .tooltip("Zoom Out")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some((dw, dh)) = diag_dims {
                                                    this.mermaid_viewport_zoom_at(
                                                        MermaidViewportTarget::Lightbox,
                                                        0.8,
                                                        None,
                                                        dw,
                                                        dh,
                                                    );
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("md-mermaid-lightbox-zoom-reset")
                                            .ghost()
                                            .xsmall()
                                            .min_w(px(22.0))
                                            .label(format!("{zoom_pct}%"))
                                            .tooltip("Fit Diagram")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some((dw, dh)) = diag_dims {
                                                    this.mermaid_viewport_fit(
                                                        MermaidViewportTarget::Lightbox,
                                                        dw,
                                                        dh,
                                                    );
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("md-mermaid-lightbox-zoom-in")
                                            .ghost()
                                            .xsmall()
                                            .min_w(px(22.0))
                                            .label("+")
                                            .tooltip("Zoom In")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some((dw, dh)) = diag_dims {
                                                    this.mermaid_viewport_zoom_at(
                                                        MermaidViewportTarget::Lightbox,
                                                        1.25,
                                                        None,
                                                        dw,
                                                        dh,
                                                    );
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("md-mermaid-lightbox-close")
                                            .outline()
                                            .xsmall()
                                            .min_w(px(22.0))
                                            .label("Close")
                                            .tooltip("Close Lightbox (Esc)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.close_mermaid_lightbox(cx);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(body),
            )
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_mermaid_viewport_el(
    el_id: SharedString,
    target: MermaidViewportTarget,
    diag_w: u32,
    diag_h: u32,
    vp_state: Option<MermaidViewportState>,
    weak_panel: WeakEntity<FileEditorPanel>,
    self_entity: EntityId,
    is_lightbox: bool,
    muted_color: Hsla,
) -> gpui_kit::AnyElement {
    let vp = vp_state.unwrap_or_default();
    let is_dragging = vp.drag_anchor.is_some();
    let bounds_prepaint = Rc::clone(&vp.bounds);
    let bounds_pinch = Rc::clone(&vp.bounds);
    let bounds_scroll = Rc::clone(&vp.bounds);
    let (_, _, _) = FileEditorPanel::mermaid_fallback_size(target, diag_h);
    let fallback_vw = if is_lightbox { 960.0 } else { 640.0 };
    let fallback_vh = if is_lightbox {
        680.0
    } else {
        (diag_h as f32).clamp(220.0, 480.0)
    };
    let cursor = if is_dragging {
        CursorStyle::ClosedHand
    } else {
        CursorStyle::OpenHand
    };

    let weak_pinch = weak_panel.clone();
    let weak_scroll = weak_panel.clone();
    let weak_down = weak_panel.clone();
    let weak_move = weak_panel.clone();
    let weak_up = weak_panel.clone();
    let weak_up_out = weak_panel;

    let mut container = div()
        .id(el_id)
        .test_support()
        .relative()
        .size_full()
        .overflow_hidden()
        .cursor(cursor)
        .on_pinch(move |ev: &PinchEvent, _, cx| {
            if matches!(ev.phase, TouchPhase::Started | TouchPhase::Moved) {
                let factor = (1.0 + ev.delta).clamp(0.7, 1.4);
                if (factor - 1.0).abs() > 0.0005 {
                    let b = bounds_pinch.get();
                    let anchor = if f32::from(b.size.width) > 8.0 {
                        Some((
                            f32::from(ev.position.x - b.origin.x),
                            f32::from(ev.position.y - b.origin.y),
                        ))
                    } else {
                        None
                    };
                    if let Some(panel) = weak_pinch.upgrade() {
                        panel.update(cx, |this, cx| {
                            this.mermaid_viewport_zoom_at(target, factor, anchor, diag_w, diag_h);
                            cx.notify();
                        });
                    }
                }
            }
            cx.stop_propagation();
        })
        .on_scroll(move |ev: &ScrollEvent, _, cx| {
            let (dx, dy) = match ev.delta {
                ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                ScrollDelta::Lines(l) => (l.x * 24.0, l.y * 24.0),
            };
            let is_zoom = ev.modifiers.platform
                || ev.modifiers.control
                || matches!(ev.delta, ScrollDelta::Lines(_));
            let b = bounds_scroll.get();
            let vw = f32::from(b.size.width).max(fallback_vw);
            let vh = f32::from(b.size.height).max(fallback_vh);
            let anchor = if f32::from(b.size.width) > 8.0 {
                Some((
                    f32::from(ev.position.x - b.origin.x),
                    f32::from(ev.position.y - b.origin.y),
                ))
            } else {
                None
            };
            if is_zoom {
                let raw_dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y) * 0.004,
                    ScrollDelta::Lines(l) => l.y * 0.12,
                };
                let factor = (1.0 + raw_dy).clamp(0.75, 1.35);
                if let Some(panel) = weak_scroll.upgrade() {
                    panel.update(cx, |this, cx| {
                        this.mermaid_viewport_zoom_at(target, factor, anchor, diag_w, diag_h);
                        cx.notify();
                    });
                }
                cx.stop_propagation();
            } else if let Some(panel) = weak_scroll.upgrade() {
                let should_pan = if is_lightbox {
                    true
                } else {
                    let p = panel.read(cx);
                    let hash = match target {
                        MermaidViewportTarget::Inline(h) => h,
                        MermaidViewportTarget::Lightbox => 0,
                    };
                    p.md_preview_state
                        .mermaid_viewports
                        .get(&hash)
                        .is_some_and(|st| {
                            let zoomed = !st.is_auto_fit
                                && (st.zoom - st.fit_zoom).abs() > 0.02;
                            let overflows_h = (diag_w as f32) * st.zoom > vw + 2.0
                                && dx.abs() > dy.abs() * 0.5;
                            let overflows = (diag_w as f32) * st.zoom > vw + 2.0
                                || (diag_h as f32) * st.zoom > vh + 2.0;
                            zoomed || overflows_h || (overflows && dx.abs() > 0.5)
                        })
                };
                if should_pan {
                    panel.update(cx, |this, cx| {
                        this.mermaid_viewport_pan_by(target, dx, dy, diag_w, diag_h);
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
            }
        })
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
            if let Some(panel) = weak_down.upgrade() {
                panel.update(cx, |this, cx| {
                    if let Some(st) = this.mermaid_viewport_mut(target) {
                        st.drag_anchor = Some((ev.position, st.pan_x, st.pan_y));
                        st.is_auto_fit = false;
                        st.fit_initialized = true;
                        cx.notify();
                    }
                });
            }
            cx.stop_propagation();
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, _, cx| {
            if !is_dragging {
                return;
            }
            if let Some(panel) = weak_move.upgrade() {
                panel.update(cx, |this, cx| {
                    let (fb_w, fb_h, _) = FileEditorPanel::mermaid_fallback_size(target, diag_h);
                    if let Some(st) = this.mermaid_viewport_mut(target)
                        && let Some((start_pos, start_pan_x, start_pan_y)) = st.drag_anchor
                    {
                        let b = st.bounds.get();
                        let vw = if f32::from(b.size.width) > 8.0 {
                            f32::from(b.size.width)
                        } else {
                            fb_w
                        };
                        let vh = if f32::from(b.size.height) > 8.0 {
                            f32::from(b.size.height)
                        } else {
                            fb_h
                        };
                        st.pan_x = start_pan_x + f32::from(ev.position.x - start_pos.x);
                        st.pan_y = start_pan_y + f32::from(ev.position.y - start_pos.y);
                        FileEditorPanel::clamp_mermaid_pan(st, vw, vh, diag_w, diag_h);
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            if !is_dragging {
                return;
            }
            if let Some(panel) = weak_up.upgrade() {
                panel.update(cx, |this, cx| {
                    if let Some(st) = this.mermaid_viewport_mut(target)
                        && st.drag_anchor.take().is_some()
                    {
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            if !is_dragging {
                return;
            }
            if let Some(panel) = weak_up_out.upgrade() {
                panel.update(cx, |this, cx| {
                    if let Some(st) = this.mermaid_viewport_mut(target)
                        && st.drag_anchor.take().is_some()
                    {
                        cx.notify();
                    }
                });
            }
        });

    if let Some(ref tile) = vp.tile {
        let tile_zoom = ((tile.zoom_x1000 as f32) / 1000.0).max(0.01);
        let tile_pan_x = (tile.pan_x10 as f32) / 10.0;
        let tile_pan_y = (tile.pan_y10 as f32) / 10.0;
        let scale = (vp.zoom / tile_zoom).clamp(0.05, 20.0);
        let offset_x = vp.pan_x - tile_pan_x * scale;
        let offset_y = vp.pan_y - tile_pan_y * scale;
        let img_w = (tile.vw as f32) * scale;
        let img_h = (tile.vh as f32) * scale;
        container = container.child(
            div()
                .absolute()
                .left(px(offset_x))
                .top(px(offset_y))
                .w(px(img_w))
                .h(px(img_h))
                .child(img(tile.image.clone()).size_full().object_fit(ObjectFit::Fill)),
        );
    } else {
        container = container.child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .text_color(muted_color)
                .child("Rendering vector diagram…"),
        );
    }

    container
        .child(
            canvas(
                move |bounds, _, cx| {
                    let prev = bounds_prepaint.get();
                    bounds_prepaint.set(bounds);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let pw = f32::from(prev.size.width);
                    let ph = f32::from(prev.size.height);
                    if (w - pw).abs() > 0.5 || (h - ph).abs() > 0.5 {
                        cx.defer(move |cx| cx.notify(self_entity));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}
