use std::collections::VecDeque;

use gpui_kit::{Hsla, Rgba};
use serde::{Deserialize, Serialize};

const MAX_RECENT_COLORS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbaColor {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    pub fn to_hsla(self) -> Hsla {
        Rgba {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
        .into()
    }

    pub fn with_alpha(self, opacity: f32) -> Hsla {
        Rgba {
            r: self.r,
            g: self.g,
            b: self.b,
            a: (self.a * opacity).clamp(0.0, 1.0),
        }
        .into()
    }

    pub fn to_hex(self) -> String {
        let r = (self.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", r, g, b)
    }

    pub fn from_hex(input: &str) -> Option<Self> {
        let trimmed = input.trim().strip_prefix('#').unwrap_or(input.trim());
        match trimmed.len() {
            3 => {
                let bytes = trimmed.as_bytes();
                let r = u8::from_str_radix(&format!("{0}{0}", bytes[0] as char), 16).ok()?;
                let g = u8::from_str_radix(&format!("{0}{0}", bytes[1] as char), 16).ok()?;
                let b = u8::from_str_radix(&format!("{0}{0}", bytes[2] as char), 16).ok()?;
                Some(Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0))
            }
            6 => {
                let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
                let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
                let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
                Some(Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0))
            }
            _ => None,
        }
    }
}

impl From<Hsla> for RgbaColor {
    fn from(hsla: Hsla) -> Self {
        let rgba: Rgba = hsla.into();
        Self {
            r: rgba.r,
            g: rgba.g,
            b: rgba.b,
            a: rgba.a,
        }
    }
}


pub fn push_recent_color_to_deque(deque: &mut VecDeque<Hsla>, color: Hsla) {
    let target_hex = RgbaColor::from(color).to_hex();
    deque.retain(|&c| RgbaColor::from(c).to_hex() != target_hex);
    deque.push_front(color);
    if deque.len() > MAX_RECENT_COLORS {
        deque.truncate(MAX_RECENT_COLORS);
    }
}
