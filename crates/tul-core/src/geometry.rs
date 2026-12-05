use crate::types::NodeId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> Point {
        Point {
            x: self.x + self.width * 0.5,
            y: self.y + self.height * 0.5,
        }
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropEdge {
    Center,
    Top,
    Bottom,
    Left,
    Right,
    TabInsert { index: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropTarget {
    EmptyRoot,
    Stack { stack_id: NodeId, edge: DropEdge },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Exact TulWEB DragManager quadrant + center-25% stacking calculation.
///
/// Center zone: `|dx| < 0.25 * w && |dy| < 0.25 * h`.
/// Otherwise split along the two diagonals `y1 = x*(h/w)` and `y2 = h - x*(h/w)`.
pub fn compute_stack_body_drop_edge(point: Point, rect: Rect) -> DropEdge {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return DropEdge::Center;
    }

    let rel_x = point.x - rect.x;
    let rel_y = point.y - rect.y;
    let cx = rect.width * 0.5;
    let cy = rect.height * 0.5;

    if (rel_x - cx).abs() < rect.width * 0.25 && (rel_y - cy).abs() < rect.height * 0.25 {
        return DropEdge::Center;
    }

    let slope = rect.height / rect.width;
    let y1 = rel_x * slope;
    let y2 = rect.height - y1;

    if rel_y < y1 && rel_y < y2 {
        DropEdge::Top
    } else if rel_y > y1 && rel_y > y2 {
        DropEdge::Bottom
    } else if rel_y > y1 && rel_y < y2 {
        DropEdge::Left
    } else {
        DropEdge::Right
    }
}

/// Compute tab insertion index and the 2px indicator bar rectangle.
pub fn compute_tab_insert_index(
    point: Point,
    tab_rects: &[Rect],
    tabs_container_rect: Rect,
    is_vertical: bool,
) -> (usize, Rect) {
    if tab_rects.is_empty() {
        let bar = if is_vertical {
            Rect::new(
                tabs_container_rect.x + 4.0,
                tabs_container_rect.y + 8.0,
                (tabs_container_rect.width - 8.0).max(8.0),
                2.0,
            )
        } else {
            Rect::new(
                tabs_container_rect.x + 8.0,
                tabs_container_rect.y + 4.0,
                2.0,
                (tabs_container_rect.height - 8.0).max(8.0),
            )
        };
        return (0, bar);
    }

    for (i, rect) in tab_rects.iter().enumerate() {
        if is_vertical {
            if point.y < rect.y + rect.height * 0.5 {
                return (i, Rect::new(rect.x, rect.y, rect.width, 2.0));
            }
        } else if point.x < rect.x + rect.width * 0.5 {
            return (i, Rect::new(rect.x, rect.y, 2.0, rect.height));
        }
    }

    let last = tab_rects[tab_rects.len() - 1];
    let bar = if is_vertical {
        Rect::new(last.x, last.bottom(), last.width, 2.0)
    } else {
        Rect::new(last.right(), last.y, 2.0, last.height)
    };
    (tab_rects.len(), bar)
}

/// Compute drop overlay rectangle for stack body edges (`Center`, `Top`, `Bottom`, `Left`, `Right`).
pub fn compute_drop_indicator_rect(target_rect: Rect, edge: DropEdge) -> Rect {
    match edge {
        DropEdge::Center | DropEdge::TabInsert { .. } => target_rect,
        DropEdge::Top => Rect::new(
            target_rect.x,
            target_rect.y,
            target_rect.width,
            target_rect.height * 0.5,
        ),
        DropEdge::Bottom => Rect::new(
            target_rect.x,
            target_rect.bottom() - target_rect.height * 0.5,
            target_rect.width,
            target_rect.height * 0.5,
        ),
        DropEdge::Left => Rect::new(
            target_rect.x,
            target_rect.y,
            target_rect.width * 0.5,
            target_rect.height,
        ),
        DropEdge::Right => Rect::new(
            target_rect.right() - target_rect.width * 0.5,
            target_rect.y,
            target_rect.width * 0.5,
            target_rect.height,
        ),
    }
}

/// Spatial focus navigation matching `LayoutManager.navigateFocus`.
pub fn find_spatial_focus_target(
    current_id: &NodeId,
    current_rect: Rect,
    candidates: &[(NodeId, Rect)],
    dir: FocusDirection,
) -> Option<NodeId> {
    let cur = current_rect.center();
    let mut best: Option<(NodeId, f32)> = None;

    for (id, rect) in candidates {
        if id == current_id {
            continue;
        }
        let target = rect.center();
        let valid = match dir {
            FocusDirection::Right => target.x > cur.x,
            FocusDirection::Left => target.x < cur.x,
            FocusDirection::Down => target.y > cur.y,
            FocusDirection::Up => target.y < cur.y,
        };
        if !valid {
            continue;
        }
        let dx = target.x - cur.x;
        let dy = target.y - cur.y;
        let dist_sq = dx * dx + dy * dy;
        if best.as_ref().is_none_or(|(_, d)| dist_sq < *d) {
            best = Some((id.clone(), dist_sq));
        }
    }

    best.map(|(id, _)| id)
}

