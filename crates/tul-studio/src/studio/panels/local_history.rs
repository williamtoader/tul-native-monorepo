use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, ClipboardItem, Context, CursorStyle, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::studio::diff_engine::{parse_unified_diff, DiffRowKind};
use crate::studio::local_history::{format_relative_age, format_unified_diff, LocalHistoryEntry};
use crate::studio::panels::{empty_state, panel_toolbar};
use crate::studio::state::StudioState;

pub struct LocalHistoryPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    target_path: Option<PathBuf>,
    entries: Vec<LocalHistoryEntry>,
    selected_idx: usize,
    diff_text: String,
    selected_snapshot_text: Option<String>,
    last_seq: u64,
    status_msg: Option<String>,
}

impl LocalHistoryPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_domain = studio.read(cx).project_domain.clone();
        cx.observe(&project_domain, |_, _, cx| cx.notify()).detach();
        let initial_target = {
            let s = studio.read(cx);
            s.local_history_target_path
                .clone()
                .or_else(|| s.active_file_path.clone())
        };
        let mut panel = Self {
            ctx,
            studio,
            target_path: initial_target,
            entries: Vec::new(),
            selected_idx: 0,
            diff_text: String::new(),
            selected_snapshot_text: None,
            last_seq: 0,
            status_msg: None,
        };
        panel.reload_entries(cx);
        panel
    }

    fn reload_entries(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target_path.clone() else {
            self.entries.clear();
            self.diff_text.clear();
            self.selected_snapshot_text = None;
            return;
        };
        let store = self.studio.read(cx).local_history.clone();
        let root = self.studio.read(cx).project_root.clone();
        let rel_display = target
            .strip_prefix(&root)
            .unwrap_or(&target)
            .to_string_lossy()
            .into_owned();
        let selected_idx = self.selected_idx;

        cx.spawn(async move |weak, cx| {
            let (entries, diff_text, snap_text, clamped_idx) = cx
                .background_executor()
                .spawn(async move {
                    let entries = store.list_entries(&target);
                    if entries.is_empty() {
                        return (entries, String::new(), None, 0);
                    }
                    let idx = selected_idx.min(entries.len() - 1);
                    let snap = store.read_blob(&entries[idx].blob_sha256).ok();
                    let current = std::fs::read_to_string(&target).unwrap_or_default();
                    let diff = if let Some(ref s) = snap {
                        format_unified_diff(s, &current, &rel_display)
                    } else {
                        String::new()
                    };
                    (entries, diff, snap, idx)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.entries = entries;
                this.selected_idx = clamped_idx;
                this.diff_text = diff_text;
                this.selected_snapshot_text = snap_text;
                cx.notify();
            });
        })
        .detach();
    }

    fn select_entry(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.entries.len() {
            return;
        }
        self.selected_idx = idx;
        self.status_msg = None;
        self.reload_entries(cx);
    }

    fn restore_selected(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target_path.clone() else {
            return;
        };
        let Some(entry) = self.entries.get(self.selected_idx).cloned() else {
            return;
        };
        let store = self.studio.read(cx).local_history.clone();
        let studio = self.studio.clone();
        cx.spawn(async move |weak, cx| {
            let res: Result<String, String> = cx
                .background_executor()
                .spawn(async move {
                    let snapshot = store.read_blob(&entry.blob_sha256)?;
                    if let Ok(cur_bytes) = std::fs::read(&target) {
                        let _ = store.record_snapshot(&target, &cur_bytes, "Before Restore");
                    }
                    let tmp = target.with_extension("tul-restore.tmp");
                    if std::fs::write(&tmp, snapshot.as_bytes()).is_ok()
                        && std::fs::rename(&tmp, &target).is_ok()
                    {
                        return Ok(snapshot);
                    }
                    let _ = std::fs::remove_file(&tmp);
                    std::fs::write(&target, snapshot.as_bytes())
                        .map(|()| snapshot)
                        .map_err(|e| format!("Restore failed: {e}"))
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(_) => {
                        this.status_msg = Some("Restored snapshot (saved 'Before Restore').".to_string());
                        if let Some(p) = this.target_path.clone() {
                            studio.update(cx, |s, cx| {
                                s.request_reload_file(p, cx);
                            });
                        }
                        this.reload_entries(cx);
                    }
                    Err(err) => {
                        this.status_msg = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for LocalHistoryPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (req_path, req_seq, root) = {
            let s = self.studio.read(cx);
            (
                s.local_history_target_path.clone(),
                s.local_history_seq,
                s.project_root.clone(),
            )
        };
        if req_seq != self.last_seq {
            self.last_seq = req_seq;
            if let Some(p) = req_path {
                self.target_path = Some(p);
                self.selected_idx = 0;
                self.status_msg = None;
                self.reload_entries(cx);
            }
        }

        let rel_title = self
            .target_path
            .as_ref()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "No file selected".to_string());
        let has_selection = self.entries.get(self.selected_idx).is_some();
        let copy_text = self.selected_snapshot_text.clone();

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
                            .child(format!("Local History: {rel_title}")),
                    )
                    .child(
                        Tag::secondary()
                            .outline()
                            .child(format!("{} snapshot(s)", self.entries.len())),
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
                        Button::new("lh-refresh")
                            .xsmall()
                            .ghost()
                            .icon(IconName::RotateCcw)
                            .label("Refresh")
                            .tooltip("Reload snapshots for this file")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reload_entries(cx);
                            })),
                    )
                    .when(copy_text.is_some(), |d| {
                        let txt = copy_text.clone().unwrap_or_default();
                        d.child(
                            Button::new("lh-copy")
                                .xsmall()
                                .outline()
                                .icon(IconName::Copy)
                                .label("Copy Snapshot")
                                .tooltip("Copy selected snapshot contents to clipboard")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(txt.clone()));
                                    this.status_msg = Some("Snapshot copied to clipboard.".to_string());
                                    cx.notify();
                                })),
                        )
                    })
                    .when(has_selection, |d| {
                        d.child(
                            Button::new("lh-restore")
                                .xsmall()
                                .primary()
                                .label("Restore This Version")
                                .tooltip("Save current version as 'Before Restore' and overwrite file with selected snapshot")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.restore_selected(cx);
                                })),
                        )
                    }),
            );

        let body: gpui_kit::AnyElement = if self.target_path.is_none() {
            empty_state(
                IconName::RotateCcw,
                "No file selected",
                "Open a file and run Show Local History… from the File menu, Editor context menu, or Command Palette.",
                None,
                &theme,
            )
            .into_any_element()
        } else if self.entries.is_empty() {
            empty_state(
                IconName::RotateCcw,
                "No snapshots yet",
                "Save, revert, or refactor this file to begin recording timestamped local snapshots.",
                None,
                &theme,
            )
            .into_any_element()
        } else {
            let mut left_list = div()
                .id("lh-entries-scroll")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p(px(6.0))
                .gap(px(4.0));

            for (idx, entry) in self.entries.iter().enumerate() {
                let selected = idx == self.selected_idx;
                let age = format_relative_age(entry.timestamp_ms);
                left_list = left_list.child(
                    div()
                        .id(SharedString::from(format!("lh-entry-{idx}")))
                        .test_support()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if selected {
                            theme.bg_tab_active
                        } else {
                            theme.bg_base
                        })
                        .border_1()
                        .border_color(if selected {
                            theme.accent
                        } else {
                            theme.border
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_entry(idx, cx);
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .child(entry.label.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(10.5))
                                        .text_color(theme.text_secondary)
                                        .child(age),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.success)
                                        .child(format!("+{}", entry.added_lines)),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.danger)
                                        .child(format!("-{}", entry.removed_lines)),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(theme.text_muted)
                                        .child(format!("{} B", entry.byte_len)),
                                ),
                        ),
                );
            }

            let parsed = parse_unified_diff(&self.diff_text);
            let mut diff_col = div()
                .id("lh-diff-scroll")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .bg(theme.bg_editor)
                .font_family(theme.mono_font_family.clone())
                .text_size(px(11.5));

            if parsed.unified.is_empty() {
                diff_col = diff_col.child(
                    div()
                        .flex_none()
                        .p(px(12.0))
                        .text_color(theme.text_secondary)
                        .child("Snapshot matches the current file on disk."),
                );
            } else {
                for row in parsed.unified {
                    let (bg, fg, prefix) = if row.is_hunk_header {
                        (theme.bg_header, theme.accent, "@")
                    } else {
                        match row.kind {
                            DiffRowKind::Added => (theme.bg_tab_active, theme.success, "+"),
                            DiffRowKind::Removed => (theme.bg_base, theme.danger, "-"),
                            DiffRowKind::Context => (theme.bg_editor, theme.text_secondary, " "),
                        }
                    };
                    diff_col = diff_col.child(
                        div()
                            .flex_none()
                            .w_full()
                            .px(px(8.0))
                            .py(px(1.5))
                            .bg(bg)
                            .text_color(fg)
                            .whitespace_nowrap()
                            .child(format!("{prefix} {}", row.text)),
                    );
                }
            }

            div()
                .size_full()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_row()
                .child(
                    div()
                        .flex_none()
                        .w(px(260.0))
                        .h_full()
                        .min_h_0()
                        .overflow_hidden()
                        .border_r_1()
                        .border_color(theme.border)
                        .child(left_list),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .min_h_0()
                        .overflow_hidden()
                        .child(diff_col),
                )
                .into_any_element()
        };

        let mut root_el = div()
            .id("tul-studio-local-history-panel")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(toolbar);

        if let Some(ref msg) = self.status_msg {
            root_el = root_el.child(
                div()
                    .flex_none()
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(theme.bg_header)
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(11.0))
                    .text_color(theme.text_secondary)
                    .child(msg.clone()),
            );
        }

        root_el.child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}
