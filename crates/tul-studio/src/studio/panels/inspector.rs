use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tree::{tree, TreeItem, TreeState};
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgba, AppContext, ClipboardItem, Context, CursorStyle, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;
use tul_ui::ContextMenuItem;

use crate::audit::{build_render_tree, InsetsDto, RenderNodeKind, RenderTreeNode};
use crate::protocol::{AgentMode, ElementInfo, RectDto};
use crate::script::{AssertionKind, TestStep};
use crate::studio::panels::{empty_state, panel_toolbar, section_heading};
use crate::studio::state::StudioState;

pub struct InspectorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    filter_input: Entity<InputState>,
    fill_value_input: Entity<InputState>,
    tree_state: Entity<TreeState>,
    render_nodes: Rc<RefCell<HashMap<String, RenderTreeNode>>>,
    expanded_states: Rc<RefCell<HashMap<String, bool>>>,
    last_tree_sig: Option<(u64, usize, String, bool, u64)>,
    tree_expand_gen: u64,
    tree_default_expanded: bool,
    copied_until_rev: bool,
}

impl InspectorPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (devtools_domain, chrome_domain) = {
            let st = studio.read(cx);
            (st.devtools_domain.clone(), st.chrome_domain.clone())
        };
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();

        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter #id, role, label, text..."));
        let fill_value_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Value for + Fill step...").default_value("Hello GPUI"));
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let render_nodes: Rc<RefCell<HashMap<String, RenderTreeNode>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let last_selected_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

        let st_tree_sel = studio.clone();
        let nodes_for_sel = Rc::clone(&render_nodes);
        cx.observe(&tree_state, move |_, ts, cx| {
            let selected_key = ts
                .read(cx)
                .selected_entry()
                .map(|entry| entry.item().id.to_string());
            let Some(key) = selected_key else {
                return;
            };
            let changed = {
                let mut prev = last_selected_id.borrow_mut();
                if prev.as_deref() == Some(key.as_str()) {
                    false
                } else {
                    *prev = Some(key.clone());
                    true
                }
            };
            if !changed {
                return;
            }
            if let Some(node) = nodes_for_sel.borrow().get(&key).cloned() {
                st_tree_sel.update(cx, |s, cx| {
                    if let Some(el) = node.element {
                        s.select_and_highlight_element(el, cx);
                    } else if let Some(b) = node.bounds {
                        s.highlight_bounds_only(b, node.label, cx);
                    }
                });
            }
        })
        .detach();

        let st_filter = studio.clone();
        cx.subscribe(&filter_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let txt = state.read(cx).value().to_string();
                st_filter.update(cx, |s, cx| {
                    s.inspector_filter = txt;
                    cx.notify();
                });
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            filter_input,
            fill_value_input,
            tree_state,
            render_nodes,
            expanded_states: Rc::new(RefCell::new(HashMap::new())),
            last_tree_sig: None,
            tree_expand_gen: 0,
            tree_default_expanded: true,
            copied_until_rev: false,
        }
    }

    fn open_element_context_menu(
        studio: &Entity<StudioState>,
        el: ElementInfo,
        pos: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &mut gpui_kit::App,
    ) {
        let loc = if !el.id.is_empty() {
            crate::locator::LocatorQuery::by_id(&el.id)
        } else if let Some(ref txt) = el.text
            && !txt.is_empty()
        {
            crate::locator::LocatorQuery::by_text(txt, false)
        } else if let Some(ref lbl) = el.label
            && !lbl.is_empty()
        {
            crate::locator::LocatorQuery::by_label(lbl, false)
        } else {
            crate::locator::LocatorQuery::by_role(
                el.role.as_deref().unwrap_or("element"),
                None,
                false,
            )
        };
        let rust_code = loc.to_rust_code();
        let el_id = el.id.clone();
        let expected_text = el
            .text
            .clone()
            .or_else(|| el.label.clone())
            .unwrap_or_default();
        let st = studio.clone();

        let items = vec![
            ContextMenuItem::action("insp-copy-loc", "Copy Rust Locator", move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(rust_code.clone()));
            })
            .with_icon(IconName::Copy),
            ContextMenuItem::action("insp-copy-id", "Copy Element ID", move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(el_id.clone()));
            })
            .with_disabled(el.id.is_empty()),
            ContextMenuItem::Separator,
            {
                let st_c = st.clone();
                let l_c = loc.clone();
                ContextMenuItem::action("insp-add-click", "Add Click Step", move |_, cx| {
                    st_c.update(cx, |s, cx| {
                        s.append_step(TestStep::Click { locator: l_c.clone() }, cx);
                    });
                })
            },
            {
                let st_v = st.clone();
                let l_v = loc.clone();
                ContextMenuItem::action(
                    "insp-add-visible",
                    "Add Visible Assertion",
                    move |_, cx| {
                        st_v.update(cx, |s, cx| {
                            s.append_step(
                                TestStep::Assert {
                                    locator: l_v.clone(),
                                    assertion: AssertionKind::ToBeVisible,
                                },
                                cx,
                            );
                        });
                    },
                )
            },
            {
                let st_t = st.clone();
                let l_t = loc;
                let txt_c = expected_text.clone();
                ContextMenuItem::action("insp-add-text", "Add Text Assertion", move |_, cx| {
                    st_t.update(cx, |s, cx| {
                        s.append_step(
                            TestStep::Assert {
                                locator: l_t.clone(),
                                assertion: AssertionKind::ToHaveText {
                                    text: txt_c.clone(),
                                    exact: false,
                                },
                            },
                            cx,
                        );
                    });
                })
                .with_disabled(expected_text.is_empty())
            },
            ContextMenuItem::Separator,
            {
                let st_h = st.clone();
                ContextMenuItem::action("insp-highlight", "Highlight in Sandbox", move |_, cx| {
                    st_h.update(cx, |s, cx| {
                        s.select_and_highlight_element(el.clone(), cx);
                    });
                })
            },
        ];

        st.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    fn matches_filter(el: &ElementInfo, needle: &str) -> bool {
        if needle.is_empty() {
            return true;
        }
        let n = needle.to_ascii_lowercase();
        let hay_fields = [
            Some(el.id.as_str()),
            el.role.as_deref(),
            el.label.as_deref(),
            el.text.as_deref(),
            el.placeholder.as_deref(),
            el.value.as_deref(),
        ];
        hay_fields
            .into_iter()
            .flatten()
            .any(|f| f.to_ascii_lowercase().contains(&n))
    }

    fn render_node_matches(node: &RenderTreeNode, needle: &str) -> bool {
        if needle.is_empty() {
            return true;
        }
        let n = needle.to_ascii_lowercase();
        if node.label.to_ascii_lowercase().contains(&n)
            || node
                .role
                .as_deref()
                .is_some_and(|r| r.to_ascii_lowercase().contains(&n))
            || node
                .text
                .as_deref()
                .is_some_and(|t| t.to_ascii_lowercase().contains(&n))
        {
            return true;
        }
        node.element
            .as_ref()
            .is_some_and(|el| Self::matches_filter(el, needle))
    }

    fn to_tree_item(
        node: &RenderTreeNode,
        needle: &str,
        default_expanded: bool,
        depth: usize,
        expanded_overrides: &HashMap<String, bool>,
        out_map: &mut HashMap<String, RenderTreeNode>,
    ) -> Option<TreeItem> {
        let mut child_items = Vec::new();
        for child in &node.children {
            if let Some(ci) = Self::to_tree_item(
                child,
                needle,
                default_expanded,
                depth + 1,
                expanded_overrides,
                out_map,
            ) {
                child_items.push(ci);
            }
        }
        if !needle.is_empty() && !Self::render_node_matches(node, needle) && child_items.is_empty() {
            return None;
        }
        out_map.insert(node.key.clone(), node.clone());
        let expanded = if !needle.is_empty() {
            !child_items.is_empty()
        } else if let Some(&saved) = expanded_overrides.get(&node.key) {
            saved
        } else if default_expanded {
            depth < 4
        } else {
            false
        };
        Some(
            TreeItem::new(node.key.clone(), node.label.clone())
                .expanded(expanded)
                .children(child_items),
        )
    }

    fn sync_tree_if_needed(
        &mut self,
        snapshot: Option<&crate::protocol::UiSnapshot>,
        filter: &str,
        tree_mode: bool,
        cx: &mut Context<Self>,
    ) {
        if !tree_mode {
            return;
        }
        let sig = (
            snapshot.map_or(0, |s| s.timestamp_ms),
            snapshot.map_or(0, |s| s.elements.len()),
            filter.to_string(),
            self.tree_default_expanded,
            self.tree_expand_gen,
        );
        if self.last_tree_sig.as_ref() == Some(&sig) {
            return;
        }
        self.last_tree_sig = Some(sig);

        let mut next_map = HashMap::new();
        let overrides = self.expanded_states.borrow();
        let items: Vec<TreeItem> = if let Some(snap) = snapshot {
            let roots = build_render_tree(snap);
            roots
                .iter()
                .filter_map(|r| {
                    Self::to_tree_item(
                        r,
                        filter,
                        self.tree_default_expanded,
                        0,
                        &overrides,
                        &mut next_map,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        drop(overrides);
        *self.render_nodes.borrow_mut() = next_map;
        self.tree_state.update(cx, |ts, cx| ts.set_items(items, cx));
    }
}

fn parent_insets(child: RectDto, parent: RectDto) -> InsetsDto {
    InsetsDto {
        top: child.y - parent.y,
        right: (parent.x + parent.width) - (child.x + child.width),
        bottom: (parent.y + parent.height) - (child.y + child.height),
        left: child.x - parent.x,
    }
}

impl Render for InspectorPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (
            is_connected,
            snapshot,
            selected_el,
            selected_loc,
            selected_history,
            filter,
            agent_mode,
            tree_mode,
        ) = {
            let s = self.studio.read(cx);
            (
                s.is_connected(),
                s.snapshot.clone(),
                s.selected_element.clone(),
                s.selected_locator.clone(),
                s.selected_history.clone(),
                s.inspector_filter.clone(),
                s.agent_mode,
                s.inspector_tree_mode,
            )
        };

        self.sync_tree_if_needed(snapshot.as_ref(), &filter, tree_mode, cx);

        let st_refresh = self.studio.clone();
        let st_empty_action = self.studio.clone();
        let st_pick = self.studio.clone();
        let st_tree_toggle = self.studio.clone();
        let next_pick = if agent_mode == AgentMode::PickLocator {
            AgentMode::Idle
        } else {
            AgentMode::PickLocator
        };

        let total_elements = snapshot.as_ref().map_or(0, |s| s.elements.len());

        let tree_container = if total_elements == 0 {
            let cta = if is_connected {
                Button::new("inspector-empty-refresh")
                    .secondary()
                    .small()
                    .icon(IconName::Scan)
                    .label("Capture Snapshot")
                    .tooltip("Capture UI hierarchy snapshot from connected sandbox")
                    .on_click(move |_, _, cx| {
                        st_empty_action
                            .update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
                    })
            } else {
                Button::new("inspector-empty-launch")
                    .secondary()
                    .small()
                    .icon(IconName::Play)
                    .label("Launch Target App")
                    .tooltip("Launch the configured sandbox target app (⌘L)")
                    .on_click(move |_, _, cx| {
                        st_empty_action.update(cx, |s, cx| s.launch(cx));
                    })
            };
            div()
                .id("tul-studio-inspector-tree")
                .flex_1()
                .min_h_0()
                .child(empty_state(
                    IconName::Scan,
                    "No Snapshot Captured",
                    "Launch a sandbox app and refresh to inspect the widget tree, bounds, and locators.",
                    Some(cta),
                    &theme,
                ))
        } else if tree_mode {
            let has_visible_tree_nodes = !self.render_nodes.borrow().is_empty();
            if !has_visible_tree_nodes {
                div()
                    .id("tul-studio-inspector-tree")
                    .flex_1()
                    .min_h_0()
                    .child(empty_state(
                        IconName::Search,
                        "No Matching Elements",
                        "No render tree nodes matched the current filter query.",
                        None,
                        &theme,
                    ))
            } else {
                let nodes_for_render = Rc::clone(&self.render_nodes);
                let expanded_for_render = Rc::clone(&self.expanded_states);
                let history_for_render = selected_history.clone();
                let st_hover_tree = self.studio.clone();
                let st_leave_tree = self.studio.clone();
                let mono_font = theme.mono_font_family.clone();
                let muted_col = theme.text_secondary;
                let border_col = theme.border;
                let accent_col = theme.accent;

                let native_tree = tree(&self.tree_state, move |ix, entry, selected, _, _| {
                    let key = entry.item().id.to_string();
                    if entry.is_folder() {
                        expanded_for_render
                            .borrow_mut()
                            .insert(key.clone(), entry.is_expanded());
                    }
                    let node_opt = nodes_for_render.borrow().get(&key).cloned();
                    let indent = px(12.0 * entry.depth().min(10) as f32);
                    let chevron = if entry.is_folder() {
                        if entry.is_expanded() { "▾" } else { "▸" }
                    } else {
                        ""
                    };

                    let kind_badge = node_opt.as_ref().map_or("El", |n| match n.kind {
                        RenderNodeKind::View => "View",
                        RenderNodeKind::Component => "Cmp",
                        RenderNodeKind::Element => "El",
                        RenderNodeKind::Text => "Txt",
                        RenderNodeKind::Source => "Src",
                    });
                    let bounds_str = node_opt
                        .as_ref()
                        .and_then(|n| n.bounds)
                        .map(|b| format!("{:.0}×{:.0}", b.width, b.height))
                        .unwrap_or_default();
                    let history_slot = node_opt.as_ref().and_then(|n| {
                        n.element
                            .as_ref()
                            .and_then(|el| history_for_render.iter().position(|h| h.path == el.path))
                    });

                    let st_row_hover = st_hover_tree.clone();
                    let st_tree_ctx = st_hover_tree.clone();
                    let node_for_hover = node_opt.clone();
                    let el_for_tree_ctx = node_opt.as_ref().and_then(|n| n.element.clone());
                    let key_for_hover = key.clone();

                    ListItem::new(ix)
                        .py(px(3.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .when(selected, |d| d.bg(rgba(0x3b82f624)))
                        .child(
                            div()
                                .id(SharedString::from(format!("inspector-tree-row-{ix}")))
                                .pl(indent)
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, _, cx| {
                                    if let Some(ref el) = el_for_tree_ctx {
                                        InspectorPanel::open_element_context_menu(
                                            &st_tree_ctx,
                                            el.clone(),
                                            ev.position,
                                            cx,
                                        );
                                        cx.stop_propagation();
                                    }
                                })
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        if let Some(ref node) = node_for_hover
                                            && let Some(bounds) = node.bounds
                                        {
                                            let key_clone = key_for_hover.clone();
                                            let label = node.label.clone();
                                            let el_opt = node.element.clone();
                                            st_row_hover.update(cx, |s, cx| {
                                                let parent_bounds = el_opt
                                                    .as_ref()
                                                    .and_then(|el| s.find_parent_bounds(el));
                                                s.hover_highlight_node(
                                                    key_clone,
                                                    bounds,
                                                    parent_bounds,
                                                    label,
                                                    cx,
                                                );
                                            });
                                        }
                                    } else {
                                        let key_clone = key_for_hover.clone();
                                        st_row_hover.update(cx, |s, cx| {
                                            s.clear_hover_highlight_if(Some(&key_clone), cx);
                                        });
                                    }
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .flex_none()
                                                .text_size(px(11.0))
                                                .text_color(muted_col)
                                                .child(chevron),
                                        )
                                        .child(
                                            div()
                                                .px(px(4.0))
                                                .py(px(0.5))
                                                .rounded(px(3.0))
                                                .border_1()
                                                .border_color(border_col)
                                                .text_size(px(9.5))
                                                .text_color(if selected { accent_col } else { muted_col })
                                                .child(kind_badge),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .font_family(mono_font.clone())
                                                .child(entry.item().label.clone()),
                                        )
                                        .when_some(history_slot, |d, slot| {
                                            d.child(
                                                div()
                                                    .flex_none()
                                                    .px(px(4.0))
                                                    .py(px(0.5))
                                                    .rounded(px(3.0))
                                                    .border_1()
                                                    .border_color(accent_col)
                                                    .text_size(px(9.5))
                                                    .line_height(px(12.0))
                                                    .font_family(mono_font.clone())
                                                    .text_color(accent_col)
                                                    .child(format!("${slot}")),
                                            )
                                        }),
                                )
                                .when(!bounds_str.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(10.0))
                                            .font_family(mono_font.clone())
                                            .text_color(muted_col)
                                            .child(bounds_str),
                                    )
                                }),
                        )
                });

                div()
                    .id("tul-studio-inspector-tree")
                    .flex_1()
                    .min_h_0()
                    .on_hover(move |hovered, _, cx| {
                        if !*hovered {
                            st_leave_tree.update(cx, |s, cx| s.clear_hover_highlight_if(None, cx));
                        }
                    })
                    .child(native_tree)
            }
        } else {
            let filtered: Vec<ElementInfo> = snapshot
                .as_ref()
                .map(|s| {
                    s.elements
                        .iter()
                        .filter(|el| Self::matches_filter(el, &filter))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();

            let mut list_box = div()
                .id("tul-studio-inspector-tree")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(4.0));

            if filtered.is_empty() {
                list_box = list_box.child(empty_state(
                    IconName::Search,
                    "No Matching Elements",
                    "No elements matched the current filter query.",
                    None,
                    &theme,
                ));
            } else {
                for (idx, el) in filtered.into_iter().enumerate() {
                    let history_slot = selected_history.iter().position(|h| h.path == el.path);
                    let is_sel = selected_el
                        .as_ref()
                        .is_some_and(|sel| sel.path == el.path);
                    let role_str = el.role.clone().unwrap_or_else(|| "El".to_string());
                    let display_id = if el.id.is_empty() {
                        "(anon)".to_string()
                    } else {
                        format!("#{}", el.id)
                    };
                    let summary_text = el
                        .label
                        .as_deref()
                        .or(el.text.as_deref())
                        .or(el.placeholder.as_deref())
                        .unwrap_or("")
                        .chars()
                        .take(40)
                        .collect::<String>();
                    let bounds_str = format!("{:.0}×{:.0}", el.bounds.width, el.bounds.height);
                    let hover_bg = theme.bg_tab_active;
                    let border_col = if is_sel { theme.accent } else { theme.border };
                    let row_bg = if is_sel {
                        rgba(0x3b82f620).into()
                    } else {
                        theme.bg_tab
                    };
                    let st_click = self.studio.clone();
                    let st_hover_flat = self.studio.clone();
                    let st_flat_ctx = self.studio.clone();
                    let el_click = el.clone();
                    let el_hover = el.clone();
                    let el_flat_ctx = el.clone();
                    let hover_key_flat = el.path.join("/");

                    list_box = list_box.child(
                        div()
                            .id(SharedString::from(format!("inspector-el-{idx}")))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .bg(row_bg)
                            .border_1()
                            .border_color(border_col)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, _, cx| {
                                InspectorPanel::open_element_context_menu(
                                    &st_flat_ctx,
                                    el_flat_ctx.clone(),
                                    ev.position,
                                    cx,
                                );
                                cx.stop_propagation();
                            })
                            .on_hover(move |hovered, _, cx| {
                                if *hovered {
                                    let label = if el_hover.id.is_empty() {
                                        "element".to_string()
                                    } else {
                                        format!("#{}", el_hover.id)
                                    };
                                    let bounds = el_hover.bounds;
                                    let key_clone = hover_key_flat.clone();
                                    let el_ref = el_hover.clone();
                                    st_hover_flat.update(cx, |s, cx| {
                                        let parent_bounds = s.find_parent_bounds(&el_ref);
                                        s.hover_highlight_node(
                                            key_clone,
                                            bounds,
                                            parent_bounds,
                                            label,
                                            cx,
                                        );
                                    });
                                } else {
                                    let key_clone = hover_key_flat.clone();
                                    st_hover_flat.update(cx, |s, cx| {
                                        s.clear_hover_highlight_if(Some(&key_clone), cx);
                                    });
                                }
                            })
                            .on_click(move |_, _, cx| {
                                st_click.update(cx, |s, cx| {
                                    s.select_and_highlight_element(el_click.clone(), cx);
                                });
                            })
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(5.0))
                                            .child(Tag::secondary().outline().child(role_str))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_family(theme.mono_font_family.clone())
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(display_id),
                                            )
                                            .when_some(history_slot, |d, slot| {
                                                d.child(
                                                    div()
                                                        .flex_none()
                                                        .px(px(4.0))
                                                        .py(px(0.5))
                                                        .rounded(px(3.0))
                                                        .border_1()
                                                        .border_color(theme.accent)
                                                        .text_size(px(9.5))
                                                        .line_height(px(12.0))
                                                        .font_family(theme.mono_font_family.clone())
                                                        .text_color(theme.accent)
                                                        .child(format!("${slot}")),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.text_secondary)
                                            .child(bounds_str),
                                    ),
                            )
                            .when(!summary_text.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child(summary_text),
                                )
                            }),
                    );
                }
            }
            list_box
        };

        let mut root = div()
            .id("tul-studio-inspector-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(section_heading("DOM / WIDGET SNAPSHOT", &theme))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .when(tree_mode, |d| {
                                d.child(
                                    Button::new("inspector-expand-all-btn")
                                        .outline()
                                        .xsmall()
                                        .label("+")
                                        .tooltip("Expand Render Tree")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.tree_default_expanded = true;
                                            this.tree_expand_gen += 1;
                                            this.expanded_states.borrow_mut().clear();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("inspector-collapse-all-btn")
                                        .outline()
                                        .xsmall()
                                        .label("-")
                                        .tooltip("Collapse Render Tree")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.tree_default_expanded = false;
                                            this.tree_expand_gen += 1;
                                            this.expanded_states.borrow_mut().clear();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child({
                                let b = Button::new("inspector-tree-toggle-btn")
                                    .xsmall()
                                    .label(if tree_mode { "Tree" } else { "Flat" })
                                    .tooltip("Toggle Render Tree / Flat list view");
                                let b = if tree_mode { b.secondary() } else { b.outline() };
                                b.on_click(move |_, _, cx| {
                                    st_tree_toggle.update(cx, |s, cx| {
                                        s.inspector_tree_mode = !s.inspector_tree_mode;
                                        cx.notify();
                                    });
                                })
                            })
                            .child(Tag::secondary().outline().child(format!("{total_elements} nodes"))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .pt(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().child(Input::new(&self.filter_input).xsmall()))
                    .child(
                        Button::new("inspector-refresh-btn")
                            .outline()
                            .xsmall()
                            .min_w(px(22.0))
                            .icon(IconName::Scan)
                            .label("Scan")
                            .tooltip("Capture DOM Snapshot")
                            .on_click(move |_, _, cx| {
                                st_refresh.update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
                            }),
                    )
                    .child({
                        let b = Button::new("inspector-pick-btn")
                            .xsmall()
                            .min_w(px(22.0))
                            .icon(IconName::Pipette)
                            .label("Pick")
                            .tooltip("Pick Locator in Sandbox");
                        let b = if agent_mode == AgentMode::PickLocator {
                            b.info().outline()
                        } else {
                            b.outline()
                        };
                        b.on_click(move |_, _, cx| {
                            st_pick.update(cx, |s, cx| s.set_agent_mode(next_pick, cx));
                        })
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(12.0))
                    .py(px(8.0))
                    .flex()
                    .flex_col()
                    .child(tree_container),
            );

        if let (Some(el), Some(loc)) = (selected_el, selected_loc) {
            let rust_loc = loc.to_rust_code();
            let rust_for_copy = rust_loc.clone();

            let loc_click = loc.clone();
            let st_click_step = self.studio.clone();

            let loc_vis = loc.clone();
            let st_vis_step = self.studio.clone();

            let assert_txt = el
                .text
                .clone()
                .or_else(|| el.label.clone())
                .unwrap_or_default();
            let loc_text = loc.clone();
            let st_text_step = self.studio.clone();

            let loc_fill = loc.clone();
            let st_fill_step = self.studio.clone();
            let fill_val_entity = self.fill_value_input.clone();

            let loc_run = loc;
            let st_run_click = self.studio.clone();

            let mut meta_lines = vec![
                format!("Path: {}", el.path.join(" > ")),
                format!(
                    "Bounds: ({:.1}, {:.1}) {:.1}×{:.1} • visible={}",
                    el.bounds.x, el.bounds.y, el.bounds.width, el.bounds.height, el.visible
                ),
            ];
            if el.path.len() > 1
                && let Some(ref snap) = snapshot
                && let Some(parent_el) = snap
                    .elements
                    .iter()
                    .find(|p| p.path.as_slice() == &el.path[..el.path.len() - 1])
            {
                let ins = parent_insets(el.bounds, parent_el.bounds);
                meta_lines.push(format!(
                    "Parent Insets: T {:.1}  R {:.1}  B {:.1}  L {:.1}",
                    ins.top, ins.right, ins.bottom, ins.left
                ));
            }
            if let Some(ref lbl) = el.label {
                meta_lines.push(format!("Label: {lbl:?}"));
            }
            if let Some(ref txt) = el.text {
                meta_lines.push(format!("Text: {txt:?}"));
            }
            if let Some(ref val) = el.value {
                meta_lines.push(format!("Value: {val:?}"));
            }
            if el.disabled.is_some() || el.checked.is_some() || el.focused.is_some() {
                meta_lines.push(format!(
                    "State: disabled={:?} checked={:?} focused={:?}",
                    el.disabled, el.checked, el.focused
                ));
            }

            let mut meta_box = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .text_size(px(11.0))
                .text_color(theme.text_secondary);
            for line in meta_lines {
                meta_box = meta_box.child(line);
            }

            root = root.child(Separator::horizontal()).child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(section_heading("SELECTED LOCATOR", &theme))
                            .child(
                                Button::new("inspector-copy-loc-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(if self.copied_until_rev {
                                        IconName::Check
                                    } else {
                                        IconName::Copy
                                    })
                                    .label(if self.copied_until_rev { "Copied" } else { "Copy" })
                                    .tooltip("Copy generated Rust locator snippet to clipboard")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            rust_for_copy.clone(),
                                        ));
                                        this.copied_until_rev = true;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .p(px(7.0))
                            .rounded(px(5.0))
                            .bg(theme.bg_editor)
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(11.5))
                            .text_color(theme.accent)
                            .child(rust_loc),
                    )
                    .child(meta_box)
                    .child(Label::new("Add / Test Step").text_xs())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(5.0))
                            .child(
                                Button::new("inspector-add-click")
                                    .outline()
                                    .xsmall()
                                    .label("+ Click")
                                    .tooltip("Append a Click step for the selected element")
                                    .on_click(move |_, _, cx| {
                                        st_click_step.update(cx, |s, cx| {
                                            s.append_step(
                                                TestStep::Click {
                                                    locator: loc_click.clone(),
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("inspector-add-vis")
                                    .outline()
                                    .xsmall()
                                    .label("+ Expect Visible")
                                    .tooltip("Append a ToBeVisible assertion step for this element")
                                    .on_click(move |_, _, cx| {
                                        st_vis_step.update(cx, |s, cx| {
                                            s.append_step(
                                                TestStep::Assert {
                                                    locator: loc_vis.clone(),
                                                    assertion: AssertionKind::ToBeVisible,
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .when(!assert_txt.is_empty(), |d| {
                                d.child(
                                    Button::new("inspector-add-text")
                                        .outline()
                                        .xsmall()
                                        .label("+ Expect Text")
                                        .tooltip("Append a ToHaveText assertion step for this element")
                                        .on_click(move |_, _, cx| {
                                            st_text_step.update(cx, |s, cx| {
                                                s.append_step(
                                                    TestStep::Assert {
                                                        locator: loc_text.clone(),
                                                        assertion: AssertionKind::ToHaveText {
                                                            text: assert_txt.clone(),
                                                            exact: false,
                                                        },
                                                    },
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                            })
                            .child(
                                Button::new("inspector-run-click")
                                    .secondary()
                                    .xsmall()
                                    .icon(IconName::Play)
                                    .label("Run Click")
                                    .tooltip("Immediately execute a click on this element in the sandbox")
                                    .on_click(move |_, _, cx| {
                                        st_run_click.update(cx, |s, cx| {
                                            s.run_single_step(
                                                TestStep::Click {
                                                    locator: loc_run.clone(),
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(div().flex_1().child(Input::new(&self.fill_value_input).xsmall()))
                            .child(
                                Button::new("inspector-add-fill")
                                    .outline()
                                    .xsmall()
                                    .label("+ Fill")
                                    .tooltip("Append a Fill input step using the text value on the left")
                                    .on_click(move |_, _, cx| {
                                        let value = fill_val_entity.read(cx).value().to_string();
                                        st_fill_step.update(cx, |s, cx| {
                                            s.append_step(
                                                TestStep::Fill {
                                                    locator: loc_fill.clone(),
                                                    value,
                                                },
                                                cx,
                                            );
                                        });
                                    }),
                            ),
                    ),
            );
        }

        root
    }
}
