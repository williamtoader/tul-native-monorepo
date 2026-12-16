use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tree::{tree, TreeItem, TreeState};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, rgba, AppContext, Context, CursorStyle, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::studio::panels::{empty_state, panel_toolbar, section_heading};
use crate::studio::state::StudioState;

#[derive(Clone, Debug)]
struct ProjectEntryMeta {
    path: PathBuf,
    is_dir: bool,
    name: String,
    depth: usize,
}

const SKIPPED_NAMES: &[&str] = &["target", ".git", "node_modules", ".DS_Store"];
const MAX_ENTRIES: usize = 3000;
const MAX_DEPTH: usize = 12;

pub struct ProjectFilesPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    filter_input: Entity<InputState>,
    tree_state: Entity<TreeState>,
    entries: Rc<RefCell<HashMap<String, ProjectEntryMeta>>>,
    filter_text: String,
    show_hidden: bool,
    manual_refresh_gen: u64,
    scan_epoch: u64,
    last_sig: Option<(PathBuf, u64, String, bool, u64)>,
    h_scroll_handle: gpui_kit::ScrollHandle,
}

struct RawTreeNode {
    key: String,
    name: String,
    expanded: bool,
    children: Vec<RawTreeNode>,
}

impl RawTreeNode {
    fn into_tree_item(self) -> TreeItem {
        let children: Vec<TreeItem> = self
            .children
            .into_iter()
            .map(RawTreeNode::into_tree_item)
            .collect();
        TreeItem::new(self.key, self.name)
            .expanded(self.expanded)
            .children(children)
    }
}

impl ProjectFilesPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_domain = studio.read(cx).project_domain.clone();
        cx.observe(&project_domain, |_, _, cx| cx.notify()).detach();

        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter project files..."));
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let entries: Rc<RefCell<HashMap<String, ProjectEntryMeta>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let last_opened: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

        let st_open = studio.clone();
        let entries_sel = Rc::clone(&entries);
        cx.observe(&tree_state, move |_, ts, cx| {
            let selected_key = ts
                .read(cx)
                .selected_entry()
                .map(|entry| entry.item().id.to_string());
            let Some(key) = selected_key else {
                return;
            };
            {
                let mut prev = last_opened.borrow_mut();
                if prev.as_deref() == Some(key.as_str()) {
                    return;
                }
                *prev = Some(key.clone());
            }
            if let Some(meta) = entries_sel.borrow().get(&key).cloned() {
                if !meta.is_dir {
                    st_open.update(cx, |s, cx| s.open_file_in_workspace(meta.path, None, cx));
                }
            }
        })
        .detach();

        cx.subscribe(&filter_input, |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.filter_text = state.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            filter_input,
            tree_state,
            entries,
            filter_text: String::new(),
            show_hidden: false,
            manual_refresh_gen: 0,
            scan_epoch: 0,
            last_sig: None,
            h_scroll_handle: gpui_kit::ScrollHandle::new(),
        }
    }

    fn sync_tree_if_needed(&mut self, root: &Path, tree_rev: u64, cx: &mut Context<Self>) {
        let sig = (
            root.to_path_buf(),
            tree_rev,
            self.filter_text.clone(),
            self.show_hidden,
            self.manual_refresh_gen,
        );
        if self.last_sig.as_ref() == Some(&sig) {
            return;
        }
        self.last_sig = Some(sig);
        self.scan_epoch += 1;
        let epoch = self.scan_epoch;
        let root_buf = root.to_path_buf();
        let needle = self.filter_text.trim().to_ascii_lowercase();
        let show_hidden = self.show_hidden;

        cx.spawn(async move |weak, cx| {
            let (raw_items, next_map) = cx
                .background_executor()
                .spawn(async move {
                    let mut next_map = HashMap::new();
                    let mut count = 0usize;
                    let raw_items = build_dir_items(
                        &root_buf,
                        0,
                        &needle,
                        show_hidden,
                        &mut count,
                        &mut next_map,
                    );
                    (raw_items, next_map)
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                if this.scan_epoch != epoch {
                    return;
                }
                let items: Vec<TreeItem> = raw_items
                    .into_iter()
                    .map(RawTreeNode::into_tree_item)
                    .collect();
                *this.entries.borrow_mut() = next_map;
                this.tree_state.update(cx, |ts, cx| ts.set_items(items, cx));
                cx.notify();
            });
        })
        .detach();
    }
}

fn build_dir_items(
    dir: &Path,
    depth: usize,
    needle: &str,
    show_hidden: bool,
    count: &mut usize,
    out_map: &mut HashMap<String, ProjectEntryMeta>,
) -> Vec<RawTreeNode> {
    if depth >= MAX_DEPTH || *count >= MAX_ENTRIES {
        return Vec::new();
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<(bool, String, PathBuf)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if SKIPPED_NAMES.contains(&name.as_str()) {
            continue;
        }
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let is_dir = path.is_dir();
        entries.push((is_dir, name, path));
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
    });

    let mut result = Vec::new();
    for (is_dir, name, path) in entries {
        if *count >= MAX_ENTRIES {
            break;
        }
        let key = path.to_string_lossy().into_owned();
        if is_dir {
            *count += 1;
            let children = build_dir_items(&path, depth + 1, needle, show_hidden, count, out_map);
            let name_match = needle.is_empty() || name.to_ascii_lowercase().contains(needle);
            if !needle.is_empty() && !name_match && children.is_empty() {
                continue;
            }
            out_map.insert(
                key.clone(),
                ProjectEntryMeta {
                    path,
                    is_dir: true,
                    name: name.clone(),
                    depth,
                },
            );
            let expanded = if !needle.is_empty() {
                !children.is_empty()
            } else {
                depth == 0
            };
            result.push(RawTreeNode {
                key,
                name,
                expanded,
                children,
            });
        } else {
            if !needle.is_empty() && !name.to_ascii_lowercase().contains(needle) {
                continue;
            }
            *count += 1;
            out_map.insert(
                key.clone(),
                ProjectEntryMeta {
                    path,
                    is_dir: false,
                    name: name.clone(),
                    depth,
                },
            );
            result.push(RawTreeNode {
                key,
                name,
                expanded: false,
                children: Vec::new(),
            });
        }
    }
    result
}

fn file_icon_and_color(name: &str, is_dir: bool, expanded: bool, default_col: Hsla) -> (IconName, Hsla) {
    if is_dir {
        let ic = if expanded {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        return (ic, rgb(0xeab308).into());
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("rs") => (IconName::FileCode, rgb(0xf97316).into()),
        Some("ts" | "mts" | "cts" | "tsx") => (IconName::FileCode, rgb(0x3b82f6).into()),
        Some("js" | "mjs" | "cjs" | "jsx") => (IconName::FileCode, rgb(0xfacc15).into()),
        Some("json" | "jsonc" | "toml" | "yaml" | "yml") => (IconName::Braces, rgb(0x22c55e).into()),
        Some("md" | "markdown" | "txt") => (IconName::FileText, rgb(0x38bdf8).into()),
        _ => (IconName::File, default_col),
    }
}

impl Render for ProjectFilesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (root, tree_rev, active_file, diag_errors) = {
            let s = self.studio.read(cx);
            let mut err_paths = HashSet::new();
            for (path, diags) in &s.lsp_diagnostics {
                if diags.iter().any(|d| {
                    d.severity
                        .is_none_or(|sev| sev == lsp_types::DiagnosticSeverity::ERROR)
                }) {
                    err_paths.insert(path.clone());
                }
            }
            (
                s.project_root.clone(),
                s.project_tree_revision,
                s.active_file_path.clone(),
                err_paths,
            )
        };

        self.sync_tree_if_needed(&root, tree_rev, cx);

        let root_name = root
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| root.display().to_string());
        let total_items = self.entries.borrow().len();
        let content_min_w_px = self
            .entries
            .borrow()
            .values()
            .map(|e| 12.0 * (e.depth.min(10) as f32) + 56.0 + (e.name.chars().count() as f32) * 7.2)
            .fold(0.0f32, f32::max);

        let st_open_dir = self.studio.clone();
        let entries_for_render = Rc::clone(&self.entries);
        let st_click_open = self.studio.clone();
        let text_secondary = theme.text_secondary;
        let text_primary = theme.text_primary;

        let tree_body = if total_items == 0 {
            div()
                .id("tul-studio-project-tree")
                .flex_1()
                .min_h_0()
                .child(empty_state(
                IconName::FolderOpen,
                "No Matching Files",
                "Open a Rust/JS/TS project folder or clear the file filter.",
                None,
                &theme,
            ))
        } else {
            let native_tree = tree(&self.tree_state, move |ix, entry, selected, _, _| {
                let key = entry.item().id.to_string();
                let meta = entries_for_render.borrow().get(&key).cloned();
                let (name, is_dir, depth, path_opt) = match meta {
                    Some(m) => (m.name, m.is_dir, m.depth, Some(m.path)),
                    None => (entry.item().label.to_string(), entry.is_folder(), 0, None),
                };
                let is_active = path_opt
                    .as_ref()
                    .is_some_and(|p| active_file.as_ref() == Some(p));
                let has_error = path_opt
                    .as_ref()
                    .is_some_and(|p| diag_errors.contains(p));
                let indent = px(12.0 * depth.min(10) as f32);
                let chevron = if is_dir {
                    if entry.is_expanded() { "▾" } else { "▸" }
                } else {
                    ""
                };
                let (ic, ic_col) =
                    file_icon_and_color(&name, is_dir, entry.is_expanded(), text_secondary);

                let st_dbl = st_click_open.clone();
                let open_path = path_opt.clone();

                ListItem::new(ix)
                    .py(px(2.5))
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .when(selected || is_active, |d| d.bg(rgba(0x3b82f624)))
                    .child(
                        div()
                            .id(SharedString::from(format!("project-tree-row-{ix}")))
                            .pl(indent)
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(5.0))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(move |_, _, cx| {
                                if !is_dir {
                                    if let Some(ref p) = open_path {
                                        st_dbl.update(cx, |s, cx| {
                                            s.open_file_in_workspace(p.clone(), None, cx);
                                        });
                                    }
                                }
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .w(px(10.0))
                                            .text_size(px(10.0))
                                            .text_color(text_secondary)
                                            .child(chevron),
                                    )
                                    .child(Icon::new(ic).xsmall().text_color(ic_col))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(if is_active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if has_error {
                                                rgb(0xf87171).into()
                                            } else {
                                                text_primary
                                            })
                                            .whitespace_nowrap()
                                            .child(name),
                                    ),
                            )
                            .when(has_error, |d| {
                                d.child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded(px(3.0))
                                        .bg(rgb(0xef4444)),
                                )
                            }),
                    )
            });

            div()
                .id("tul-studio-project-tree")
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_x_scroll()
                .track_scroll(&self.h_scroll_handle)
                .child(
                    div()
                        .h_full()
                        .min_w_full()
                        .when(content_min_w_px > 0.0, |d| d.w(px(content_min_w_px)))
                        .child(native_tree),
                )
        };

        div()
            .id("tul-studio-project-files-root")
            .test_support()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(section_heading("PROJECT", &theme))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(root_name),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new("project-open-folder-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FolderOpen)
                                    .label("Open…")
                                    .tooltip("Open Project Folder (⌘⇧P)")
                                    .on_click(move |_, _, cx| {
                                        StudioState::open_project_folder_dialog(
                                            st_open_dir.clone(),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("project-refresh-btn")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::RotateCcw)
                                    .label("Refresh")
                                    .tooltip("Refresh File Tree")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.manual_refresh_gen += 1;
                                        cx.notify();
                                    })),
                            )
                            .child({
                                let b = Button::new("project-hidden-toggle-btn")
                                    .xsmall()
                                    .min_w(px(22.0))
                                    .label(".*")
                                    .tooltip("Toggle Hidden Dotfiles");
                                let b = if self.show_hidden {
                                    b.secondary()
                                } else {
                                    b.ghost()
                                };
                                b.on_click(cx.listener(|this, _, _, cx| {
                                    this.show_hidden = !this.show_hidden;
                                    cx.notify();
                                }))
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(8.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().child(Input::new(&self.filter_input).xsmall()))
                    .child(Tag::secondary().outline().child(format!("{total_items}"))),
            )
            .child(tree_body)
    }
}
