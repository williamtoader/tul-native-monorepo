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
    div, px, rgb, rgba, AppContext, ClipboardItem, Context, CursorStyle, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;
use tul_ui::ContextMenuItem;

use crate::studio::panels::{empty_state, panel_toolbar, section_heading};
use crate::studio::state::StudioState;

#[derive(Clone, Debug)]
enum PendingTreePrompt {
    NewFile { dir: PathBuf },
    NewFolder { dir: PathBuf },
    Rename { path: PathBuf },
    Delete { path: PathBuf, is_dir: bool },
}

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
    action_input: Entity<InputState>,
    pending_prompt: Option<PendingTreePrompt>,
    tree_state: Entity<TreeState>,
    entries: Rc<RefCell<HashMap<String, ProjectEntryMeta>>>,
    filter_text: String,
    show_hidden: bool,
    force_expand: Option<bool>,
    manual_refresh_gen: u64,
    scan_epoch: u64,
    last_reveal_seq: u64,
    reveal_target: Option<PathBuf>,
    last_sig: Option<(PathBuf, u64, String, bool, u64, u64)>,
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
        let action_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Enter name (Enter)…"));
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

        cx.subscribe_in(&action_input, window, |this, state, ev: &InputEvent, _window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let text = state.read(cx).value().trim().to_string();
                this.confirm_prompt(text, cx);
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            filter_input,
            action_input,
            pending_prompt: None,
            tree_state,
            entries,
            filter_text: String::new(),
            show_hidden: false,
            force_expand: None,
            manual_refresh_gen: 0,
            scan_epoch: 0,
            last_reveal_seq: 0,
            reveal_target: None,
            last_sig: None,
            h_scroll_handle: gpui_kit::ScrollHandle::new(),
        }
    }

    fn begin_prompt(
        &mut self,
        prompt: PendingTreePrompt,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_prompt = Some(prompt);
        let init_val = initial.to_string();
        self.action_input.update(cx, |inp, cx| {
            inp.set_value(init_val, window, cx);
            inp.focus(window, cx);
        });
        cx.notify();
    }

    fn confirm_prompt(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(prompt) = self.pending_prompt.take() else {
            return;
        };
        let studio = self.studio.clone();
        match prompt {
            PendingTreePrompt::NewFile { dir } => {
                if text.is_empty() {
                    cx.notify();
                    return;
                }
                let target = dir.join(&text);
                cx.spawn(async move |weak, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            if let Some(parent) = target.parent() {
                                std::fs::create_dir_all(parent)?;
                            }
                            if !target.exists() {
                                std::fs::write(&target, "")?;
                            }
                            Ok::<_, std::io::Error>(target)
                        })
                        .await;
                    let _ = weak.update(cx, |this, cx| {
                        if let Ok(path) = res {
                            studio.update(cx, |s, cx| {
                                s.project_tree_revision += 1;
                                s.open_file_in_workspace(path, None, cx);
                            });
                            this.manual_refresh_gen += 1;
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            PendingTreePrompt::NewFolder { dir } => {
                if text.is_empty() {
                    cx.notify();
                    return;
                }
                let target = dir.join(&text);
                cx.spawn(async move |weak, cx| {
                    let ok = cx
                        .background_executor()
                        .spawn(async move { std::fs::create_dir_all(&target).is_ok() })
                        .await;
                    if ok {
                        let _ = weak.update(cx, |this, cx| {
                            studio.update(cx, |s, cx| {
                                s.project_tree_revision += 1;
                                s.notify_project(cx);
                            });
                            this.manual_refresh_gen += 1;
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            PendingTreePrompt::Rename { path } => {
                if text.is_empty() {
                    cx.notify();
                    return;
                }
                let Some(parent) = path.parent() else {
                    cx.notify();
                    return;
                };
                let dest = parent.join(&text);
                cx.spawn(async move |weak, cx| {
                    let ok = cx
                        .background_executor()
                        .spawn(async move { std::fs::rename(&path, &dest).is_ok() })
                        .await;
                    if ok {
                        let _ = weak.update(cx, |this, cx| {
                            studio.update(cx, |s, cx| {
                                s.project_tree_revision += 1;
                                s.notify_project(cx);
                            });
                            this.manual_refresh_gen += 1;
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            PendingTreePrompt::Delete { path, is_dir } => {
                cx.spawn(async move |weak, cx| {
                    let ok = cx
                        .background_executor()
                        .spawn(async move {
                            if is_dir {
                                std::fs::remove_dir_all(&path).is_ok()
                            } else {
                                std::fs::remove_file(&path).is_ok()
                            }
                        })
                        .await;
                    if ok {
                        let _ = weak.update(cx, |this, cx| {
                            studio.update(cx, |s, cx| {
                                s.project_tree_revision += 1;
                                s.notify_project(cx);
                            });
                            this.manual_refresh_gen += 1;
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn open_entry_context_menu(
        &mut self,
        pos: gpui_kit::Point<gpui_kit::Pixels>,
        path: PathBuf,
        is_dir: bool,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project_root = self.studio.read(cx).project_root.clone();
        let rel = path
            .strip_prefix(&project_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let panel_entity = cx.entity().clone();
        let win_handle = window.window_handle();
        let mut items: Vec<ContextMenuItem> = Vec::new();

        if is_dir {
            {
                let pe = panel_entity.clone();
                let dir = path.clone();
                items.push(
                    ContextMenuItem::action("tree-new-file", "New File…", move |_w, cx| {
                        let dir_c = dir.clone();
                        let pe_c = pe.clone();
                        let _ = cx.update_window(win_handle, |_, w, cx| {
                            pe_c.update(cx, |this, cx| {
                                this.begin_prompt(PendingTreePrompt::NewFile { dir: dir_c }, "", w, cx);
                            });
                        });
                    })
                    .with_icon(IconName::Plus),
                );
            }
            {
                let pe = panel_entity.clone();
                let dir = path.clone();
                items.push(
                    ContextMenuItem::action("tree-new-folder", "New Folder…", move |_w, cx| {
                        let dir_c = dir.clone();
                        let pe_c = pe.clone();
                        let _ = cx.update_window(win_handle, |_, w, cx| {
                            pe_c.update(cx, |this, cx| {
                                this.begin_prompt(
                                    PendingTreePrompt::NewFolder { dir: dir_c },
                                    "",
                                    w,
                                    cx,
                                );
                            });
                        });
                    })
                    .with_icon(IconName::Folder),
                );
            }
            {
                let st = self.studio.clone();
                let rel_c = rel.clone();
                items.push(
                    ContextMenuItem::action("tree-find-in-folder", "Find in Folder…", move |_, cx| {
                        let f = rel_c.clone();
                        st.update(cx, |s, cx| s.find_in_folder(f, cx));
                    })
                    .with_icon(IconName::Search),
                );
            }
            {
                let st = self.studio.clone();
                let dir = path.clone();
                items.push(
                    ContextMenuItem::action("tree-open-terminal", "Open Terminal Here", move |_, cx| {
                        let d = dir.clone();
                        st.update(cx, |s, cx| {
                            let _ = s.spawn_terminal_shell_in_dir(d, cx);
                        });
                    })
                    .with_icon(IconName::SquareTerminal),
                );
            }
            items.push(ContextMenuItem::Separator);
            {
                let pe = panel_entity.clone();
                items.push(ContextMenuItem::action("tree-expand-all", "Expand All", move |_, cx| {
                    pe.update(cx, |this, cx| {
                        this.force_expand = Some(true);
                        this.last_sig = None;
                        this.manual_refresh_gen += 1;
                        cx.notify();
                    });
                }));
            }
            {
                let pe = panel_entity.clone();
                items.push(ContextMenuItem::action("tree-collapse-all", "Collapse All", move |_, cx| {
                    pe.update(cx, |this, cx| {
                        this.force_expand = Some(false);
                        this.last_sig = None;
                        this.manual_refresh_gen += 1;
                        cx.notify();
                    });
                }));
            }
            items.push(ContextMenuItem::Separator);
            {
                let abs = path.to_string_lossy().into_owned();
                items.push(
                    ContextMenuItem::action("tree-copy-path", "Copy Path", move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(abs.clone()));
                    })
                    .with_icon(IconName::Copy),
                );
            }
            {
                let p = path.clone();
                items.push(
                    ContextMenuItem::action("tree-reveal", "Reveal in Finder", move |_, cx| {
                        cx.reveal_path(&p);
                    })
                    .with_icon(IconName::FolderOpen),
                );
            }
            {
                let pe = panel_entity.clone();
                items.push(
                    ContextMenuItem::action("tree-refresh", "Refresh Tree", move |_, cx| {
                        pe.update(cx, |this, cx| {
                            this.force_expand = None;
                            this.manual_refresh_gen += 1;
                            cx.notify();
                        });
                    })
                    .with_icon(IconName::RotateCcw),
                );
            }
        } else {
            {
                let st = self.studio.clone();
                let p = path.clone();
                items.push(
                    ContextMenuItem::action("tree-open", "Open", move |_, cx| {
                        st.update(cx, |s, cx| s.open_file_in_workspace(p.clone(), None, cx));
                    })
                    .with_icon(IconName::File),
                );
            }
            {
                let st = self.studio.clone();
                let p = path.clone();
                items.push(
                    ContextMenuItem::action("tree-open-side", "Open to Side", move |_, cx| {
                        st.update(cx, |s, cx| {
                            s.open_file_in_workspace(p.clone(), None, cx);
                            if let Some(ws) = s.workspace_entity() {
                                let p_str = p.to_string_lossy().into_owned();
                                ws.update(cx, |w, cx| {
                                    let found = w.engine.get_all_stacks().into_iter().find_map(|sid| {
                                        let node = w.engine.node(&sid)?;
                                        let cid = node.children.iter().find(|cid| {
                                            w.engine
                                                .get_component_by_id(cid)
                                                .and_then(|c| c.as_component())
                                                .is_some_and(|c| {
                                                    c.component_name == "file_editor"
                                                        && c.component_state
                                                            .get("path")
                                                            .and_then(|v| v.as_str())
                                                            == Some(p_str.as_str())
                                                })
                                        })?;
                                        Some((sid, cid.clone()))
                                    });
                                    if let Some((sid, cid)) = found {
                                        w.split_tab(&sid, &cid, tul_core::DropEdge::Right, cx);
                                    }
                                });
                            }
                        });
                    })
                    .with_icon(IconName::PanelLeft),
                );
            }
            items.push(ContextMenuItem::Separator);
            {
                let p = path.clone();
                items.push(
                    ContextMenuItem::action("tree-reveal", "Reveal in Finder", move |_, cx| {
                        cx.reveal_path(&p);
                    })
                    .with_icon(IconName::FolderOpen),
                );
            }
            {
                let abs = path.to_string_lossy().into_owned();
                items.push(
                    ContextMenuItem::action("tree-copy-path", "Copy Path", move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(abs.clone()));
                    })
                    .with_icon(IconName::Copy),
                );
            }
            {
                let rel_c = rel.clone();
                items.push(ContextMenuItem::action(
                    "tree-copy-rel-path",
                    "Copy Relative Path",
                    move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(rel_c.clone()));
                    },
                ));
            }
            {
                let st = self.studio.clone();
                let p = path.clone();
                items.push(ContextMenuItem::action(
                    "tree-local-history",
                    "Show Local History…",
                    move |_, cx| {
                        st.update(cx, |s, cx| {
                            s.open_local_history(Some(p.clone()), cx);
                        });
                    },
                ));
            }
            items.push(ContextMenuItem::Separator);
            {
                let st = self.studio.clone();
                let pe = panel_entity.clone();
                let src = path.clone();
                items.push(ContextMenuItem::action("tree-duplicate", "Duplicate", move |_, cx| {
                    let src_c = src.clone();
                    let st_c = st.clone();
                    let pe_c = pe.clone();
                    cx.spawn(async move |cx| {
                        let dup = cx
                            .background_executor()
                            .spawn(async move {
                                let stem = src_c
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("file");
                                let ext = src_c.extension().and_then(|e| e.to_str());
                                let mut cand = src_c.with_file_name(match ext {
                                    Some(e) => format!("{stem}.copy.{e}"),
                                    None => format!("{stem}.copy"),
                                });
                                let mut n = 2usize;
                                while cand.exists() {
                                    cand = src_c.with_file_name(match ext {
                                        Some(e) => format!("{stem}.copy{n}.{e}"),
                                        None => format!("{stem}.copy{n}"),
                                    });
                                    n += 1;
                                }
                                std::fs::copy(&src_c, &cand).map(|_| cand)
                            })
                            .await;
                        if let Ok(new_path) = dup {
                            let _ = st_c.update(cx, |s, cx| {
                                s.project_tree_revision += 1;
                                s.open_file_in_workspace(new_path, None, cx);
                            });
                            let _ = pe_c.update(cx, |this, cx| {
                                this.manual_refresh_gen += 1;
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }));
            }
            {
                let st = self.studio.clone();
                let root_c = project_root.clone();
                let rel_c = rel.clone();
                let fname = name.clone();
                items.push(
                    ContextMenuItem::action("tree-git-diff", "View Git Diff", move |_, cx| {
                        let root_bg = root_c.clone();
                        let rel_bg = rel_c.clone();
                        let fname_bg = fname.clone();
                        let rel_c = rel_c.clone();
                        let st_c = st.clone();
                        cx.spawn(async move |cx| {
                            let diff_file = cx
                                .background_executor()
                                .spawn(async move {
                                    let out = std::process::Command::new("git")
                                        .args(["diff", "--", &rel_bg])
                                        .current_dir(&root_bg)
                                        .output()
                                        .ok()?;
                                    let txt = String::from_utf8_lossy(&out.stdout).into_owned();
                                    if txt.trim().is_empty() {
                                        return None;
                                    }
                                    let dir = std::env::temp_dir().join("tul-studio-diff");
                                    let _ = std::fs::create_dir_all(&dir);
                                    let p = dir.join(format!("{fname_bg}.git.diff"));
                                    std::fs::write(&p, txt).ok()?;
                                    Some(p)
                                })
                                .await;
                            let _ = st_c.update(cx, |s, cx| {
                                if let Some(p) = diff_file {
                                    s.open_file_in_workspace(p, None, cx);
                                } else {
                                    s.status_text = format!("No git diff for {rel_c}");
                                    s.notify_chrome(cx);
                                }
                            });
                        })
                        .detach();
                    })
                    .with_icon(IconName::GitCompare),
                );
            }
            if let Some(parent_rel) = Path::new(&rel).parent().and_then(|p| p.to_str())
                && !parent_rel.is_empty()
            {
                let st = self.studio.clone();
                let folder = parent_rel.to_string();
                items.push(
                    ContextMenuItem::action("tree-find-in-parent", "Find in Folder…", move |_, cx| {
                        st.update(cx, |s, cx| s.find_in_folder(folder.clone(), cx));
                    })
                    .with_icon(IconName::Search),
                );
            }
        }

        items.push(ContextMenuItem::Separator);
        {
            let pe = panel_entity.clone();
            let p = path.clone();
            let n = name.clone();
            items.push(ContextMenuItem::action("tree-rename", "Rename…", move |_w, cx| {
                let p_c = p.clone();
                let n_c = n.clone();
                let pe_c = pe.clone();
                let _ = cx.update_window(win_handle, |_, w, cx| {
                    pe_c.update(cx, |this, cx| {
                        this.begin_prompt(PendingTreePrompt::Rename { path: p_c }, &n_c, w, cx);
                    });
                });
            }));
        }
        {
            let pe = panel_entity;
            let p = path;
            items.push(
                ContextMenuItem::action("tree-delete", "Delete…", move |_w, cx| {
                    let p_c = p.clone();
                    let pe_c = pe.clone();
                    let _ = cx.update_window(win_handle, |_, w, cx| {
                        pe_c.update(cx, |this, cx| {
                            this.begin_prompt(
                                PendingTreePrompt::Delete { path: p_c, is_dir },
                                "",
                                w,
                                cx,
                            );
                        });
                    });
                })
                .with_danger(true),
            );
        }

        self.studio.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    fn sync_tree_if_needed(&mut self, root: &Path, tree_rev: u64, cx: &mut Context<Self>) {
        let (reveal_seq, reveal_path) = {
            let s = self.studio.read(cx);
            (s.reveal_in_tree_seq, s.reveal_in_tree_path.clone())
        };
        if reveal_seq != self.last_reveal_seq {
            self.last_reveal_seq = reveal_seq;
            self.reveal_target = reveal_path;
            self.last_sig = None;
        }
        let sig = (
            root.to_path_buf(),
            tree_rev,
            self.filter_text.clone(),
            self.show_hidden,
            self.manual_refresh_gen,
            self.last_reveal_seq,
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
        let force_expand = self.force_expand;
        let reveal_target = self.reveal_target.clone();

        cx.spawn(async move |weak, cx| {
            let (raw_items, next_map, matched_key) = cx
                .background_executor()
                .spawn(async move {
                    let mut next_map = HashMap::new();
                    let mut count = 0usize;
                    let reveal_norm = reveal_target
                        .as_ref()
                        .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
                    let raw_items = build_dir_items(
                        &root_buf,
                        0,
                        &needle,
                        show_hidden,
                        force_expand,
                        reveal_norm.as_deref(),
                        &mut count,
                        &mut next_map,
                    );
                    let matched_key = reveal_norm.as_ref().and_then(|target| {
                        next_map
                            .iter()
                            .find(|(_, meta)| {
                                std::fs::canonicalize(&meta.path)
                                    .unwrap_or_else(|_| meta.path.clone())
                                    == *target
                            })
                            .map(|(k, _)| k.clone())
                    });
                    (raw_items, next_map, matched_key)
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
                this.tree_state.update(cx, |ts, cx| {
                    ts.set_items(items, cx);
                    if let Some(ref rk) = matched_key {
                        let ss = SharedString::from(rk.clone());
                        ts.reveal_item(&ss, gpui_kit::ScrollStrategy::Center, cx);
                        if let Some(ix) = ts.index_of(&ss) {
                            ts.set_selected_index(Some(ix), cx);
                        }
                    }
                });
                if matched_key.is_some() {
                    this.reveal_target = None;
                }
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
    force_expand: Option<bool>,
    reveal_target: Option<&Path>,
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
            let canon_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let is_reveal_ancestor = reveal_target
                .is_some_and(|t| t != canon_path && t.starts_with(&canon_path));
            let children = build_dir_items(
                &path,
                depth + 1,
                needle,
                show_hidden,
                force_expand,
                reveal_target,
                count,
                out_map,
            );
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
            let expanded = if is_reveal_ancestor {
                true
            } else if let Some(exp) = force_expand {
                exp
            } else if !needle.is_empty() {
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
        let panel_entity = cx.entity().clone();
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
                let pe_ctx = panel_entity.clone();
                let ctx_path = path_opt.clone();
                let ctx_name = name.clone();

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
                            .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
                                if let Some(ref p) = ctx_path {
                                    let p_c = p.clone();
                                    let n_c = ctx_name.clone();
                                    let pos = ev.position;
                                    pe_ctx.update(cx, |this, cx| {
                                        this.open_entry_context_menu(pos, p_c, is_dir, n_c, window, cx);
                                    });
                                    cx.stop_propagation();
                                }
                            })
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
            .when_some(self.pending_prompt.clone(), |d, prompt| {
                let is_delete = matches!(prompt, PendingTreePrompt::Delete { .. });
                let title = match &prompt {
                    PendingTreePrompt::NewFile { .. } => "New file:".to_string(),
                    PendingTreePrompt::NewFolder { .. } => "New folder:".to_string(),
                    PendingTreePrompt::Rename { path } => format!(
                        "Rename {}:",
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("item")
                    ),
                    PendingTreePrompt::Delete { path, is_dir } => format!(
                        "Delete {} `{}`?",
                        if *is_dir { "folder" } else { "file" },
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("item")
                    ),
                };
                d.child(
                    div()
                        .flex_none()
                        .px(px(8.0))
                        .py(px(6.0))
                        .bg(theme.bg_elevated)
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_delete { theme.danger } else { theme.text_primary })
                                .child(title),
                        )
                        .when(!is_delete, |row| {
                            row.child(Input::new(&self.action_input).xsmall())
                        })
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    Button::new("project-prompt-confirm-btn")
                                        .xsmall()
                                        .when(is_delete, |b| b.danger())
                                        .when(!is_delete, |b| b.primary())
                                        .label(if is_delete { "Delete" } else { "Confirm" })
                                        .tooltip(if is_delete {
                                            "Permanently delete selected item from disk"
                                        } else {
                                            "Apply change"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let txt = this.action_input.read(cx).value().trim().to_string();
                                            this.confirm_prompt(txt, cx);
                                        })),
                                )
                                .child(
                                    Button::new("project-prompt-cancel-btn")
                                        .xsmall()
                                        .ghost()
                                        .label("Cancel")
                                        .tooltip("Cancel action")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.pending_prompt = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .child(tree_body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_dir_items_expands_ancestors_of_reveal_target() {
        let tmp = std::env::temp_dir().join(format!("tul_reveal_tree_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let deep_dir = tmp.join("a").join("b").join("c");
        let sibling_dir = tmp.join("a").join("other");
        std::fs::create_dir_all(&deep_dir).unwrap();
        std::fs::create_dir_all(&sibling_dir).unwrap();
        let target_file = deep_dir.join("target.rs");
        std::fs::write(&target_file, "// hi\n").unwrap();
        std::fs::write(sibling_dir.join("ignored.rs"), "// sib\n").unwrap();

        let canon_target = std::fs::canonicalize(&target_file).unwrap();
        let mut count = 0usize;
        let mut map = HashMap::new();
        let nodes = build_dir_items(
            &tmp,
            0,
            "",
            false,
            None,
            Some(&canon_target),
            &mut count,
            &mut map,
        );

        let a_node = nodes.iter().find(|n| n.name == "a").expect("dir a");
        assert!(a_node.expanded, "depth-0 dir a should be expanded");
        let b_node = a_node.children.iter().find(|n| n.name == "b").expect("dir b");
        assert!(b_node.expanded, "nested ancestor dir b should be expanded");
        let c_node = b_node.children.iter().find(|n| n.name == "c").expect("dir c");
        assert!(c_node.expanded, "nested ancestor dir c should be expanded");
        let sib_node = a_node
            .children
            .iter()
            .find(|n| n.name == "other")
            .expect("sibling dir");
        assert!(!sib_node.expanded, "non-ancestor sibling dir should stay collapsed");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
