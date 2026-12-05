use gpui_kit::{rgb, Hsla};
use serde::{Deserialize, Serialize};

use super::color::RgbaColor;
use super::document::HistoryKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolKind {
    Brush,
    Pencil,
    Eraser,
    Line,
    Rect,
    Ellipse,
    FillBucket,
    Eyedropper,
}

impl ToolKind {
    pub const ALL: [Self; 8] = [
        Self::Brush,
        Self::Pencil,
        Self::Eraser,
        Self::Line,
        Self::Rect,
        Self::Ellipse,
        Self::FillBucket,
        Self::Eyedropper,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Pencil => "Pencil",
            Self::Eraser => "Eraser",
            Self::Line => "Line",
            Self::Rect => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::FillBucket => "Fill Layer",
            Self::Eyedropper => "Eyedropper",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Brush => "B",
            Self::Pencil => "P",
            Self::Eraser => "E",
            Self::Line => "L",
            Self::Rect => "R",
            Self::Ellipse => "O",
            Self::FillBucket => "G",
            Self::Eyedropper => "I",
        }
    }

    pub const fn tooltip_hint(self) -> &'static str {
        match self {
            Self::Brush => "Smooth freehand stroke",
            Self::Pencil => "Crisp thin stroke",
            Self::Eraser => "Paints paper color",
            Self::Line => "Straight line (Shift: 45° snap)",
            Self::Rect => "Rectangle (Shift: square)",
            Self::Ellipse => "Ellipse (Shift: circle)",
            Self::FillBucket => "Fills active layer",
            Self::Eyedropper => "Sample color from canvas",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolSettings {
    pub tool: ToolKind,
    pub primary_color: Hsla,
    pub secondary_color: Hsla,
    pub brush_size: f32,
    pub opacity: f32,
    pub filled_shapes: bool,
    pub eyedropper_auto_return: bool,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            tool: ToolKind::Brush,
            primary_color: rgb(0xef4444).into(),
            secondary_color: rgb(0xffffff).into(),
            brush_size: 6.0,
            opacity: 1.0,
            filled_shapes: false,
            eyedropper_auto_return: true,
        }
    }
}

impl ToolSettings {
    pub fn effective_width(&self) -> f32 {
        match self.tool {
            ToolKind::Pencil => (self.brush_size * 0.4).clamp(1.0, 4.0),
            _ => self.brush_size.clamp(1.0, 64.0),
        }
    }

    pub fn swap_colors(&mut self) {
        std::mem::swap(&mut self.primary_color, &mut self.secondary_color);
    }

    pub fn reset_colors(&mut self) {
        self.primary_color = rgb(0x111827).into();
        self.secondary_color = rgb(0xffffff).into();
    }

    pub fn step_brush_size(&mut self, delta: f32) {
        self.brush_size = (self.brush_size + delta).clamp(1.0, 64.0);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DrawCommand {
    Freehand {
        points: Vec<(f32, f32)>,
        color: RgbaColor,
        width: f32,
        opacity: f32,
        is_eraser: bool,
    },
    Line {
        start: (f32, f32),
        end: (f32, f32),
        color: RgbaColor,
        width: f32,
        opacity: f32,
    },
    Rect {
        start: (f32, f32),
        end: (f32, f32),
        color: RgbaColor,
        width: f32,
        opacity: f32,
        filled: bool,
    },
    Ellipse {
        start: (f32, f32),
        end: (f32, f32),
        color: RgbaColor,
        width: f32,
        opacity: f32,
        filled: bool,
    },
    FillCanvas {
        color: RgbaColor,
        opacity: f32,
    },
}

impl DrawCommand {
    pub const fn action_name(&self) -> &'static str {
        match self {
            Self::Freehand {
                is_eraser: true, ..
            } => "Erase stroke",
            Self::Freehand { .. } => "Brush stroke",
            Self::Line { .. } => "Line",
            Self::Rect { .. } => "Rectangle",
            Self::Ellipse { .. } => "Ellipse",
            Self::FillCanvas { .. } => "Fill layer",
        }
    }

    pub const fn history_kind(&self) -> HistoryKind {
        match self {
            Self::Freehand { .. } => HistoryKind::Stroke,
            Self::Line { .. } | Self::Rect { .. } | Self::Ellipse { .. } => HistoryKind::Shape,
            Self::FillCanvas { .. } => HistoryKind::Fill,
        }
    }
}

