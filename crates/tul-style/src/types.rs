use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(raw: &str) -> Result<Self, String> {
        let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).map_err(|e| e.to_string())?;
                let g = u8::from_str_radix(&hex[1..2], 16).map_err(|e| e.to_string())?;
                let b = u8::from_str_radix(&hex[2..3], 16).map_err(|e| e.to_string())?;
                Ok(Self::rgba(r * 17, g * 17, b * 17, 255))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
                let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
                let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
                Ok(Self::rgba(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
                let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
                let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
                let a = u8::from_str_radix(&hex[6..8], 16).map_err(|e| e.to_string())?;
                Ok(Self::rgba(r, g, b, a))
            }
            _ => Err(format!("Invalid hex color {raw:?}")),
        }
    }

    pub fn to_u32_rgba(self) -> u32 {
        ((self.r as u32) << 24)
            | ((self.g as u32) << 16)
            | ((self.b as u32) << 8)
            | (self.a as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Length {
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayMode {
    Flex,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlexDir {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PseudoState {
    pub hover: bool,
    pub active: bool,
    pub focus: bool,
    pub disabled: bool,
    pub selected: bool,
}

impl PseudoState {
    pub fn bits(self) -> u8 {
        (self.hover as u8)
            | ((self.active as u8) << 1)
            | ((self.focus as u8) << 2)
            | ((self.disabled as u8) << 3)
            | ((self.selected as u8) << 4)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub property: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComputedStyle {
    pub background: Option<Color>,
    pub color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: Option<f32>,
    pub border_radius: Option<f32>,
    pub padding: Option<f32>,
    pub padding_x: Option<f32>,
    pub padding_y: Option<f32>,
    pub gap: Option<f32>,
    pub width: Option<Length>,
    pub height: Option<Length>,
    pub min_width: Option<Length>,
    pub min_height: Option<Length>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
    pub opacity: Option<f32>,
    pub display: Option<DisplayMode>,
    pub flex_direction: Option<FlexDir>,
    pub align_items: Option<Align>,
    pub justify_content: Option<Justify>,
    pub vars: BTreeMap<String, String>,
}

impl ComputedStyle {
    pub fn inherited_hash(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.color.hash(&mut h);
        self.font_size.map(f32::to_bits).hash(&mut h);
        self.font_weight.hash(&mut h);
        self.vars.hash(&mut h);
        h.finish()
    }
}
