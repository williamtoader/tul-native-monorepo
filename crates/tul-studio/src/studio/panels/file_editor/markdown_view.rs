use super::*;

#[derive(Clone, Debug)]
pub(super) struct MermaidLightboxState {
    key: MermaidRenderKey,
    title: String,
    zoom: f32,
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
    pub(super) mermaid_source_visible: HashSet<u64>,
    pub(super) mermaid_copied_hash: Option<u64>,
    pub(super) mermaid_lightbox: Option<MermaidLightboxState>,
}

impl FileEditorPanel {
    pub(super) fn clear_mermaid_cache(&mut self, cx: &mut App) {
        for (_, res) in self.md_preview_state.mermaid_cache.drain() {
            if let MermaidRenderResult::Ready { image, .. } = res {
                cx.drop_image(image, None);
            }
        }
        self.md_preview_state.mermaid_lru.clear();
        self.md_preview_state.mermaid_in_flight.clear();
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
                    if let Some(MermaidRenderResult::Ready { image, .. }) =
                        this.md_preview_state.mermaid_cache.insert(key, result)
                    {
                        cx.drop_image(image, None);
                    }
                    this.md_preview_state.mermaid_lru.retain(|k| *k != key);
                    this.md_preview_state.mermaid_lru.push_back(key);
                    while this.md_preview_state.mermaid_lru.len() > 32 {
                        if let Some(old_key) = this.md_preview_state.mermaid_lru.pop_front()
                            && let Some(MermaidRenderResult::Ready { image, .. }) =
                                this.md_preview_state.mermaid_cache.remove(&old_key)
                        {
                            cx.drop_image(image, None);
                        }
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
                    let (idx, cached_res, show_source, copied) =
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
                            )
                        } else {
                            (0, None, false, false)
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

                    if let Some((svg_export, _, _)) = ready_info.clone() {
                        actions = actions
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
                                                this.md_preview_state.mermaid_lightbox =
                                                    Some(MermaidLightboxState {
                                                        key,
                                                        title: title_zoom.clone(),
                                                        zoom: 1.0,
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
                            Some(MermaidRenderResult::Ready {
                                image,
                                width,
                                height,
                                ..
                            }) => div()
                                .flex_none()
                                .w_full()
                                .p(px(12.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(
                                    img(image)
                                        .max_w_full()
                                        .w(px(width as f32))
                                        .h(px(height as f32))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .into_any_element(),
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
                        .w_full()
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
        let zoom_pct = (lb.zoom * 100.0).round() as i32;
        let body = match cached {
                Some(MermaidRenderResult::Ready {
                    image,
                    width,
                    height,
                    ..
                }) => div()
                    .id("md-mermaid-lightbox-scroll")
                    .test_support()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_scroll()
                    .p(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .child(
                                img(image)
                                    .w(px((width as f32) * lb.zoom))
                                    .h(px((height as f32) * lb.zoom))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .into_any_element(),
                _ => div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child("Diagram image unavailable")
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
                            this.md_preview_state.mermaid_lightbox = None;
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
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(ref mut m) =
                                                            this.md_preview_state.mermaid_lightbox
                                                        {
                                                            m.zoom = (m.zoom - 0.25).clamp(0.25, 4.0);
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
                                                    .tooltip("Reset Zoom (100%)")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(ref mut m) =
                                                            this.md_preview_state.mermaid_lightbox
                                                        {
                                                            m.zoom = 1.0;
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
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(ref mut m) =
                                                            this.md_preview_state.mermaid_lightbox
                                                        {
                                                            m.zoom = (m.zoom + 0.25).clamp(0.25, 4.0);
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
                                                        this.md_preview_state.mermaid_lightbox =
                                                            None;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(body)
                    )
        .into_any_element()
    }
}
