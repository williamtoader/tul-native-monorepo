use gpui_kit::{
    canvas, div, px, relative, AnyElement, App, Entity, IntoElement, ParentElement, Styled, Window,
};
use tul_core::{DimensionConstraint, NodeId, NodeKind, SizeSpec, TabPosition};

use crate::model::WorkspaceModel;
use crate::theme::Theme;
use crate::views::splitter::{bounds_to_rect, render_splitter, SplitterProps};
use crate::views::stack::render_stack;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisExtent {
    Auto,
    Full,
    Px(f32),
    Fraction(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlexBehavior {
    Fixed,
    Weighted(f32),
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedNodeSizing {
    pub flex: FlexBehavior,
    pub width: AxisExtent,
    pub height: AxisExtent,
    pub min_width: AxisExtent,
    pub min_height: AxisExtent,
}

pub fn effective_header_is_vertical(
    tab_pos: TabPosition,
    is_minimized: bool,
    parent_is_row: bool,
) -> bool {
    if is_minimized {
        parent_is_row
    } else {
        tab_pos.is_vertical()
    }
}

pub fn resolve_node_sizing(
    size: Option<SizeSpec>,
    min_width: Option<DimensionConstraint>,
    min_height: Option<DimensionConstraint>,
    is_minimized: bool,
    minimized_extent_px: f32,
    parent_is_row: bool,
    fill_both_axes: bool,
) -> ResolvedNodeSizing {
    if is_minimized {
        let (width, height) = if parent_is_row {
            (AxisExtent::Px(minimized_extent_px), AxisExtent::Full)
        } else {
            (AxisExtent::Full, AxisExtent::Px(minimized_extent_px))
        };
        return ResolvedNodeSizing {
            flex: FlexBehavior::Fixed,
            width,
            height,
            min_width: AxisExtent::Px(0.0),
            min_height: AxisExtent::Px(0.0),
        };
    }

    let resolve_min = |constraint: Option<DimensionConstraint>| match constraint {
        Some(DimensionConstraint::Px(v)) if v > 0.0 => AxisExtent::Px(v as f32),
        Some(DimensionConstraint::Percent(p)) if p > 0.0 => {
            AxisExtent::Fraction((p / 100.0) as f32)
        }
        _ => AxisExtent::Px(0.0),
    };

    let (flex, main_extent) = match size {
        Some(SizeSpec::Weight(w)) => (
            FlexBehavior::Weighted(w.max(0.01) as f32),
            if fill_both_axes {
                AxisExtent::Full
            } else {
                AxisExtent::Auto
            },
        ),
        Some(SizeSpec::Px(v)) => (FlexBehavior::Fixed, AxisExtent::Px(v as f32)),
        Some(SizeSpec::Percent(p)) => (
            FlexBehavior::Fixed,
            AxisExtent::Fraction((p / 100.0) as f32),
        ),
        None => (
            FlexBehavior::Fill,
            if fill_both_axes {
                AxisExtent::Full
            } else {
                AxisExtent::Auto
            },
        ),
    };

    let (width, height) = if parent_is_row {
        (main_extent, AxisExtent::Full)
    } else {
        (AxisExtent::Full, main_extent)
    };

    ResolvedNodeSizing {
        flex,
        width,
        height,
        min_width: resolve_min(min_width),
        min_height: resolve_min(min_height),
    }
}

pub fn apply_resolved_sizing<E: Styled>(mut el: E, sizing: ResolvedNodeSizing) -> E {
    el = match sizing.min_width {
        AxisExtent::Auto => el,
        AxisExtent::Full => el.min_w(relative(1.0)),
        AxisExtent::Px(v) => el.min_w(px(v)),
        AxisExtent::Fraction(f) => el.min_w(relative(f)),
    };
    el = match sizing.min_height {
        AxisExtent::Auto => el,
        AxisExtent::Full => el.min_h(relative(1.0)),
        AxisExtent::Px(v) => el.min_h(px(v)),
        AxisExtent::Fraction(f) => el.min_h(relative(f)),
    };
    el = match sizing.width {
        AxisExtent::Auto => el,
        AxisExtent::Full => el.w_full(),
        AxisExtent::Px(v) => el.w(px(v)),
        AxisExtent::Fraction(f) => el.w(relative(f)),
    };
    el = match sizing.height {
        AxisExtent::Auto => el,
        AxisExtent::Full => el.h_full(),
        AxisExtent::Px(v) => el.h(px(v)),
        AxisExtent::Fraction(f) => el.h(relative(f)),
    };
    match sizing.flex {
        FlexBehavior::Fixed => el.flex_none(),
        FlexBehavior::Weighted(w) => {
            let style = el.style();
            style.flex_grow = Some(w);
            style.flex_shrink = Some(1.0);
            style.flex_basis = Some(px(0.0).into());
            el
        }
        FlexBehavior::Fill => el.flex_1(),
    }
}

pub fn render_node(
    node_id: &NodeId,
    is_popout_window: bool,
    theme: &Theme,
    workspace: &Entity<WorkspaceModel>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (node_snapshot, parent_is_row) = {
        let ws = workspace.read(cx);
        let Some(node) = ws.engine.node(node_id).cloned() else {
            return div().into_any_element();
        };
        let parent_is_row = node
            .parent
            .as_ref()
            .and_then(|pid| ws.engine.node(pid))
            .is_some_and(|p| matches!(p.kind, NodeKind::Row));
        (node, parent_is_row)
    };

    match &node_snapshot.kind {
        NodeKind::Row | NodeKind::Column => {
            let is_row = matches!(node_snapshot.kind, NodeKind::Row);
            let is_root = node_snapshot.parent.is_none();
            let mut container = if is_row {
                div().flex().flex_row().relative()
            } else {
                div().flex().flex_col().relative()
            };

            let sizing = resolve_node_sizing(
                if is_root { None } else { node_snapshot.size },
                node_snapshot.min_width,
                node_snapshot.min_height,
                false,
                0.0,
                parent_is_row,
                true,
            );
            container = apply_resolved_sizing(container, sizing);

            let children = &node_snapshot.children;
            let active_splitter = workspace.read(cx).active_splitter.clone();

            for (i, cid) in children.iter().enumerate() {
                let child_el =
                    render_node(cid, is_popout_window, theme, workspace, window, cx);
                container = container.child(child_el);

                if i + 1 < children.len() {
                    let next_id = &children[i + 1];
                    let adj_min = {
                        let ws = workspace.read(cx);
                        let p_min = ws.engine.node(cid).is_some_and(|n| n.is_minimized());
                        let n_min = ws.engine.node(next_id).is_some_and(|n| n.is_minimized());
                        p_min || n_min
                    };
                    let is_active = active_splitter.as_ref().is_some_and(|s| {
                        &s.parent_id == node_id && &s.prev_id == cid && &s.next_id == next_id
                    });
                    container = container.child(render_splitter(
                        SplitterProps {
                            parent_id: node_id.clone(),
                            prev_id: cid.clone(),
                            next_id: next_id.clone(),
                            is_row,
                            adjacent_minimized: adj_min,
                            is_active,
                        },
                        theme,
                        workspace.clone(),
                    ));
                }
            }

            let cache = workspace.read(cx).bounds_cache.clone();
            let id_capture = node_id.clone();
            container
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            cache
                                .borrow_mut()
                                .node_bounds
                                .insert(id_capture, bounds_to_rect(bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        }
        NodeKind::Stack(_) => {
            render_stack(node_id, is_popout_window, parent_is_row, theme, workspace, window, cx)
        }
        NodeKind::Component(_) => div().into_any_element(),
    }
}

pub fn apply_node_sizing<E: Styled>(
    el: E,
    size: Option<SizeSpec>,
    min_width: Option<DimensionConstraint>,
    min_height: Option<DimensionConstraint>,
    is_minimized: bool,
    parent_is_row: bool,
) -> E {
    let sizing = resolve_node_sizing(
        size,
        min_width,
        min_height,
        is_minimized,
        0.0,
        parent_is_row,
        false,
    );
    apply_resolved_sizing(el, sizing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_constraints_are_preserved_when_not_minimized() {
        let s = resolve_node_sizing(
            Some(SizeSpec::Weight(50.0)),
            Some(DimensionConstraint::Px(300.0)),
            Some(DimensionConstraint::Percent(25.0)),
            false,
            38.0,
            true,
            false,
        );
        assert_eq!(s.min_width, AxisExtent::Px(300.0));
        assert_eq!(s.min_height, AxisExtent::Fraction(0.25));
        assert_eq!(s.flex, FlexBehavior::Weighted(50.0));
        assert_eq!(s.width, AxisExtent::Auto);
        assert_eq!(s.height, AxisExtent::Full);

        let zero_min = resolve_node_sizing(
            None,
            Some(DimensionConstraint::Zero),
            None,
            false,
            38.0,
            false,
            false,
        );
        assert_eq!(zero_min.min_width, AxisExtent::Px(0.0));
        assert_eq!(zero_min.min_height, AxisExtent::Px(0.0));
        assert_eq!(zero_min.flex, FlexBehavior::Fill);
        assert_eq!(zero_min.width, AxisExtent::Full);
        assert_eq!(zero_min.height, AxisExtent::Auto);
    }

    #[test]
    fn minimized_strip_follows_parent_axis_and_clears_min_constraints() {
        // Top-tab stack minimized inside a Row -> narrow fixed width, full height
        let row_min = resolve_node_sizing(
            Some(SizeSpec::Weight(20.0)),
            Some(DimensionConstraint::Px(300.0)),
            Some(DimensionConstraint::Px(200.0)),
            true,
            38.0,
            true,
            false,
        );
        assert_eq!(row_min.flex, FlexBehavior::Fixed);
        assert_eq!(row_min.width, AxisExtent::Px(38.0));
        assert_eq!(row_min.height, AxisExtent::Full);
        assert_eq!(row_min.min_width, AxisExtent::Px(0.0));
        assert_eq!(row_min.min_height, AxisExtent::Px(0.0));

        // Left-tab stack minimized inside a Column -> full width, narrow fixed height
        let col_min = resolve_node_sizing(
            Some(SizeSpec::Px(240.0)),
            Some(DimensionConstraint::Px(300.0)),
            Some(DimensionConstraint::Px(200.0)),
            true,
            38.0,
            false,
            false,
        );
        assert_eq!(col_min.flex, FlexBehavior::Fixed);
        assert_eq!(col_min.width, AxisExtent::Full);
        assert_eq!(col_min.height, AxisExtent::Px(38.0));
        assert_eq!(col_min.min_width, AxisExtent::Px(0.0));
        assert_eq!(col_min.min_height, AxisExtent::Px(0.0));
    }

    #[test]
    fn px_percent_and_fill_both_axes_resolve_along_parent_axis() {
        let px_row = resolve_node_sizing(Some(SizeSpec::Px(280.0)), None, None, false, 0.0, true, false);
        assert_eq!(px_row.flex, FlexBehavior::Fixed);
        assert_eq!(px_row.width, AxisExtent::Px(280.0));
        assert_eq!(px_row.height, AxisExtent::Full);

        let pct_col = resolve_node_sizing(
            Some(SizeSpec::Percent(30.0)),
            None,
            None,
            false,
            0.0,
            false,
            false,
        );
        assert_eq!(pct_col.flex, FlexBehavior::Fixed);
        assert_eq!(pct_col.width, AxisExtent::Full);
        assert_eq!(pct_col.height, AxisExtent::Fraction(0.3));

        let root_fill = resolve_node_sizing(None, None, None, false, 0.0, false, true);
        assert_eq!(root_fill.flex, FlexBehavior::Fill);
        assert_eq!(root_fill.width, AxisExtent::Full);
        assert_eq!(root_fill.height, AxisExtent::Full);
    }

    #[test]
    fn effective_header_orientation_adapts_when_minimized() {
        assert!(effective_header_is_vertical(TabPosition::Top, true, true));
        assert!(!effective_header_is_vertical(TabPosition::Left, true, false));
        assert!(!effective_header_is_vertical(TabPosition::Top, false, true));
        assert!(effective_header_is_vertical(TabPosition::Right, false, false));
    }
}
