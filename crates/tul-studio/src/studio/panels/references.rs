use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, Context, CursorStyle, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    Window,
};
use tul_gpui::ComponentContext;

use crate::studio::panels::{empty_state, panel_toolbar};
use crate::studio::state::{ReferenceFileGroup, ReferenceOccurrence, StudioState};

pub fn group_reference_locations(
    locations: Vec<(PathBuf, u32, u32)>,
    workspace_root: &Path,
) -> Vec<ReferenceFileGroup> {
    let mut by_file: BTreeMap<PathBuf, Vec<(u32, u32)>> = BTreeMap::new();
    for (p, line, col) in locations {
        by_file.entry(p).or_default().push((line, col));
    }

    let mut groups: Vec<ReferenceFileGroup> = by_file
        .into_iter()
        .map(|(path, mut coords)| {
            coords.sort();
            coords.dedup();
            let rel_path = path
                .strip_prefix(workspace_root)
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.display().to_string());
            let file_lines: Vec<String> = std::fs::read_to_string(&path)
                .ok()
                .map(|s| s.lines().map(|l| l.trim().to_string()).collect())
                .unwrap_or_default();
            let occurrences = coords
                .into_iter()
                .map(|(line, col)| {
                    let preview = file_lines
                        .get(line as usize)
                        .cloned()
                        .unwrap_or_default();
                    ReferenceOccurrence { line, col, preview }
                })
                .collect();
            ReferenceFileGroup {
                path,
                rel_path,
                occurrences,
            }
        })
        .collect();
    groups.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    groups
}

pub struct ReferencesPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    collapsed_files: HashSet<PathBuf>,
    last_rev: u64,
}

impl ReferencesPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor_domain = studio.read(cx).editor_domain.clone();
        cx.observe(&editor_domain, |_, _, cx| cx.notify()).detach();
        Self {
            ctx,
            studio,
            collapsed_files: HashSet::new(),
            last_rev: 0,
        }
    }

    fn refresh_references(&mut self, cx: &mut Context<Self>) {
        let (origin_path, origin_pos, lsp, root, symbol) = {
            let s = self.studio.read(cx);
            (
                s.references_state.origin_path.clone(),
                s.references_state.origin_pos,
                s.lsp_manager.clone(),
                s.project_root.clone(),
                s.references_state.symbol.clone(),
            )
        };
        let (Some(path), Some((line, col))) = (origin_path, origin_pos) else {
            return;
        };
        self.studio.update(cx, |s, cx| {
            s.references_state.loading = true;
            s.references_state.rev += 1;
            s.notify_editor(cx);
        });
        let studio = self.studio.clone();
        cx.spawn(async move |_weak, cx| {
            let groups = cx
                .background_executor()
                .spawn(async move {
                    let pos = lsp_types::Position::new(line, col);
                    let locs: Vec<(PathBuf, u32, u32)> = lsp
                        .references(&path, pos)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|loc| {
                            let p = crate::studio::lsp::uri_to_path(&loc.uri)?;
                            Some((p, loc.range.start.line, loc.range.start.character))
                        })
                        .collect();
                    group_reference_locations(locs, &root)
                })
                .await;
            let _ = studio.update(cx, |s, cx| {
                s.references_state.symbol = symbol;
                s.references_state.groups = groups;
                s.references_state.loading = false;
                s.references_state.rev += 1;
                s.notify_editor(cx);
            });
        })
        .detach();
    }
}

impl Render for ReferencesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let state = self.studio.read(cx).references_state.clone();
        if state.rev != self.last_rev {
            self.last_rev = state.rev;
        }

        let total_files = state.groups.len();
        let total_refs: usize = state.groups.iter().map(|g| g.occurrences.len()).sum();
        let has_origin = state.origin_path.is_some() && state.origin_pos.is_some();

        let toolbar = panel_toolbar(&theme)
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .truncate()
                            .child(if state.symbol.is_empty() {
                                "References".to_string()
                            } else {
                                format!("References: {}", state.symbol)
                            }),
                    )
                    .child(
                        Tag::secondary()
                            .outline()
                            .child(if state.loading {
                                "Searching…".to_string()
                            } else {
                                format!("{total_refs} in {total_files} file(s)")
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Button::new("refs-expand-all")
                            .xsmall()
                            .ghost()
                            .label("Expand All")
                            .tooltip("Expand all file groups")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.collapsed_files.clear();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("refs-collapse-all")
                            .xsmall()
                            .ghost()
                            .label("Collapse All")
                            .tooltip("Collapse all file groups")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let files: Vec<PathBuf> = this
                                    .studio
                                    .read(cx)
                                    .references_state
                                    .groups
                                    .iter()
                                    .map(|g| g.path.clone())
                                    .collect();
                                this.collapsed_files = files.into_iter().collect();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("refs-refresh")
                            .xsmall()
                            .ghost()
                            .icon(IconName::RotateCcw)
                            .label("Refresh")
                            .tooltip("Re-run Find References at original symbol")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if has_origin {
                                    this.refresh_references(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("refs-clear")
                            .xsmall()
                            .ghost()
                            .label("Clear")
                            .tooltip("Clear references list")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.collapsed_files.clear();
                                this.studio.update(cx, |s, cx| {
                                    s.references_state.groups.clear();
                                    s.references_state.symbol.clear();
                                    s.references_state.loading = false;
                                    s.references_state.rev += 1;
                                    s.notify_editor(cx);
                                });
                            })),
                    ),
            );

        let body: gpui_kit::AnyElement = if state.loading {
            empty_state(
                IconName::Search,
                "Finding references…",
                "Querying active language server off-thread.",
                None,
                &theme,
            )
            .into_any_element()
        } else if state.groups.is_empty() {
            empty_state(
                IconName::Search,
                "No references",
                "Place the caret on a symbol and press Shift+F12 to find all references.",
                None,
                &theme,
            )
            .into_any_element()
        } else {
            let mut list = div()
                .id("refs-tree-scroll")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(4.0));

            for (g_idx, group) in state.groups.iter().enumerate() {
                let is_collapsed = self.collapsed_files.contains(&group.path);
                let g_path = group.path.clone();
                let chevron = if is_collapsed { "▸" } else { "▾" };
                let count = group.occurrences.len();

                list = list.child(
                    div()
                        .id(SharedString::from(format!("refs-file-{g_idx}")))
                        .test_support()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .px(px(10.0))
                        .py(px(5.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.collapsed_files.remove(&g_path) {
                                this.collapsed_files.insert(g_path.clone());
                            }
                            cx.notify();
                        }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child(chevron),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.text_primary)
                                        .child(group.rel_path.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(10.0))
                                .bg(theme.bg_tab_active)
                                .text_size(px(10.5))
                                .text_color(theme.text_secondary)
                                .child(format!("{count}")),
                        ),
                );

                if !is_collapsed {
                    for (o_idx, occ) in group.occurrences.iter().enumerate() {
                        let target_path = group.path.clone();
                        let line = occ.line;
                        let col = occ.col;
                        let st = self.studio.clone();
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("refs-occ-{g_idx}-{o_idx}")))
                                .test_support()
                                .flex_none()
                                .w_full()
                                .min_w_0()
                                .pl(px(28.0))
                                .pr(px(10.0))
                                .py(px(4.0))
                                .cursor(CursorStyle::PointingHand)
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(move |_, _, cx| {
                                    st.update(cx, |s, cx| {
                                        s.open_file_in_workspace(
                                            target_path.clone(),
                                            Some((line, col)),
                                            cx,
                                        );
                                    });
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.0))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.accent)
                                        .child(format!("{}:{}", line + 1, col + 1)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.text_secondary)
                                        .child(if occ.preview.is_empty() {
                                            "(line unavailable)".to_string()
                                        } else {
                                            occ.preview.clone()
                                        }),
                                ),
                        );
                    }
                }
            }

            list.into_any_element()
        };

        div()
            .id("tul-studio-references-panel")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(toolbar)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_sorts_dedups_and_extracts_line_previews() {
        let dir = std::env::temp_dir().join(format!("tul-refs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let a = dir.join("src/a.rs");
        let b = dir.join("src/b.rs");
        std::fs::write(&a, "fn alpha() {}\n    alpha();\n").unwrap();
        std::fs::write(&b, "use crate::a::alpha;\n").unwrap();

        let groups = group_reference_locations(
            vec![
                (b.clone(), 0, 14),
                (a.clone(), 1, 4),
                (a.clone(), 0, 3),
                (a.clone(), 1, 4), // duplicate
            ],
            &dir,
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].rel_path, "src/a.rs");
        assert_eq!(groups[0].occurrences.len(), 2);
        assert_eq!(groups[0].occurrences[1].preview, "alpha();");
        assert_eq!(groups[1].rel_path, "src/b.rs");
        assert_eq!(groups[1].occurrences[0].preview, "use crate::a::alpha;");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
