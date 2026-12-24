use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(pub String);

impl NodeId {
    pub fn generate() -> Self {
        let raw = Uuid::new_v4().simple().to_string();
        Self(raw[..10].to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for NodeId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl From<String> for NodeId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemType {
    Row,
    Column,
    Stack,
    Component,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabPosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
    Headless,
}

impl TabPosition {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDirection {
    Top,
    Bottom,
    Left,
    Right,
}

impl SplitDirection {
    pub fn from_drop_edge(edge: crate::geometry::DropEdge) -> Option<Self> {
        match edge {
            crate::geometry::DropEdge::Top => Some(Self::Top),
            crate::geometry::DropEdge::Bottom => Some(Self::Bottom),
            crate::geometry::DropEdge::Left => Some(Self::Left),
            crate::geometry::DropEdge::Right => Some(Self::Right),
            crate::geometry::DropEdge::Center | crate::geometry::DropEdge::TabInsert { .. } => None,
        }
    }
}

pub fn dedup_split_directions(dirs: impl IntoIterator<Item = SplitDirection>) -> Vec<SplitDirection> {
    let mut out = Vec::new();
    for d in dirs {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeSpec {
    Weight(f64),
    Px(f64),
    Percent(f64),
}

impl SizeSpec {
    pub fn parse_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(num_str) = trimmed.strip_suffix("px")
            && let Ok(val) = num_str.trim().parse::<f64>()
            && val.is_finite()
        {
            return Self::Px(val);
        }
        if let Some(num_str) = trimmed.strip_suffix('%')
            && let Ok(val) = num_str.trim().parse::<f64>()
            && val.is_finite()
        {
            return Self::Percent(val);
        }
        if let Ok(val) = trimmed.parse::<f64>()
            && val.is_finite()
        {
            return Self::Px(val);
        }
        // Fallback matching Utils.parseSize: extract leading digits + unit
        let split_idx = trimmed
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(trimmed.len());
        let (num_part, unit_part) = trimmed.split_at(split_idx);
        if let Ok(val) = num_part.parse::<f64>()
            && val.is_finite()
        {
            match unit_part.trim() {
                "%" => Self::Percent(val),
                "" | "px" => Self::Px(val),
                _ => Self::Px(val),
            }
        } else {
            Self::Weight(0.0)
        }
    }

    pub fn resolve_to_pixels(self, total_pixels: f64) -> f64 {
        match self {
            Self::Weight(w) => (w / 100.0) * total_pixels,
            Self::Px(px) => px,
            Self::Percent(pct) => (pct / 100.0) * total_pixels,
        }
    }

    pub fn is_weight(self) -> bool {
        matches!(self, Self::Weight(_))
    }
}

impl Serialize for SizeSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Weight(w) => {
                if (w.fract()).abs() < 1e-9 {
                    serializer.serialize_f64(w.round())
                } else {
                    serializer.serialize_f64(w)
                }
            }
            Self::Px(px) => {
                if (px.fract()).abs() < 1e-9 {
                    serializer.serialize_str(&format!("{}px", px.round() as i64))
                } else {
                    serializer.serialize_str(&format!("{px:.2}px"))
                }
            }
            Self::Percent(pct) => {
                if (pct.fract()).abs() < 1e-9 {
                    serializer.serialize_str(&format!("{}%", pct.round() as i64))
                } else {
                    serializer.serialize_str(&format!("{pct:.2}%"))
                }
            }
        }
    }
}

impl<'de> Deserialize<'de> for SizeSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let val = serde_json::Value::deserialize(deserializer)?;
        match val {
            serde_json::Value::Number(n) => {
                Ok(Self::Weight(n.as_f64().unwrap_or(50.0)))
            }
            serde_json::Value::String(s) => Ok(Self::parse_str(&s)),
            _ => Ok(Self::Weight(50.0)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DimensionConstraint {
    #[default]
    Zero,
    Px(f64),
    Percent(f64),
}

impl DimensionConstraint {
    pub fn resolve_to_pixels(self, parent_pixels: f64) -> f64 {
        match self {
            Self::Zero => 0.0,
            Self::Px(px) => px,
            Self::Percent(pct) => (pct / 100.0) * parent_pixels,
        }
    }

    pub fn is_zero(&self) -> bool {
        matches!(self, Self::Zero)
    }
}

impl Serialize for DimensionConstraint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Zero => serializer.serialize_f64(0.0),
            Self::Px(px) => {
                if (px.fract()).abs() < 1e-9 {
                    serializer.serialize_str(&format!("{}px", px.round() as i64))
                } else {
                    serializer.serialize_str(&format!("{px:.2}px"))
                }
            }
            Self::Percent(pct) => {
                if (pct.fract()).abs() < 1e-9 {
                    serializer.serialize_str(&format!("{}%", pct.round() as i64))
                } else {
                    serializer.serialize_str(&format!("{pct:.2}%"))
                }
            }
        }
    }
}

impl<'de> Deserialize<'de> for DimensionConstraint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let val = serde_json::Value::deserialize(deserializer)?;
        match val {
            serde_json::Value::Number(n) => {
                let v = n.as_f64().unwrap_or(0.0);
                if v <= 0.0 {
                    Ok(Self::Zero)
                } else {
                    Ok(Self::Px(v))
                }
            }
            serde_json::Value::String(s) => match SizeSpec::parse_str(&s) {
                SizeSpec::Px(v) if v <= 0.0 => Ok(Self::Zero),
                SizeSpec::Px(v) => Ok(Self::Px(v)),
                SizeSpec::Percent(p) if p <= 0.0 => Ok(Self::Zero),
                SizeSpec::Percent(p) => Ok(Self::Percent(p)),
                SizeSpec::Weight(w) if w <= 0.0 => Ok(Self::Zero),
                SizeSpec::Weight(w) => Ok(Self::Px(w)),
            },
            _ => Ok(Self::Zero),
        }
    }
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSettings {
    #[serde(default = "default_true")]
    pub only_resize_active_tabs: bool,
    #[serde(default = "default_true")]
    pub enable_minimize: bool,
    #[serde(default)]
    pub enable_popout: bool,
    #[serde(default = "default_true")]
    pub has_headers: bool,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: false,
            has_headers: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemConfig {
    #[serde(rename = "type")]
    pub item_type: ItemType,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SizeSpec>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<DimensionConstraint>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<DimensionConstraint>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<ItemConfig>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_name: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_state: Option<serde_json::Value>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closeable: Option<bool>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_position: Option<TabPosition>,

    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub active_child_index: usize,

    #[serde(default, skip_serializing_if = "is_false")]
    pub minimized: bool,

    #[serde(default, skip_serializing_if = "is_false")]
    pub is_maximized: bool,

    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub display_minimize_button: bool,

    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub display_maximize_button: bool,

    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub display_close_button: bool,

    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub display_popout_button: bool,

    #[serde(default, skip_serializing_if = "is_false")]
    pub prevent_empty_closure: bool,

    #[serde(default, skip_serializing_if = "is_false")]
    pub disable_split: bool,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_split_directions: Vec<SplitDirection>,

    #[serde(default, skip_serializing_if = "is_false")]
    pub disable_tab_drop: bool,
}

impl ItemConfig {
    pub fn row(content: Vec<ItemConfig>) -> Self {
        Self::container(ItemType::Row, content)
    }

    pub fn column(content: Vec<ItemConfig>) -> Self {
        Self::container(ItemType::Column, content)
    }

    pub fn stack(content: Vec<ItemConfig>) -> Self {
        Self::container(ItemType::Stack, content)
    }

    pub fn component(component_name: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            item_type: ItemType::Component,
            id: None,
            size: None,
            min_width: None,
            min_height: None,
            content: Vec::new(),
            title: Some(title.into()),
            component_name: Some(component_name.into()),
            component_state: Some(serde_json::json!({})),
            closeable: None,
            tab_position: None,
            active_child_index: 0,
            minimized: false,
            is_maximized: false,
            display_minimize_button: true,
            display_maximize_button: true,
            display_close_button: true,
            display_popout_button: true,
            prevent_empty_closure: false,
            disable_split: false,
            disabled_split_directions: Vec::new(),
            disable_tab_drop: false,
        }
    }

    fn container(item_type: ItemType, content: Vec<ItemConfig>) -> Self {
        Self {
            item_type,
            id: None,
            size: None,
            min_width: None,
            min_height: None,
            content,
            title: None,
            component_name: None,
            component_state: None,
            closeable: None,
            tab_position: None,
            active_child_index: 0,
            minimized: false,
            is_maximized: false,
            display_minimize_button: true,
            display_maximize_button: true,
            display_close_button: true,
            display_popout_button: true,
            prevent_empty_closure: false,
            disable_split: false,
            disabled_split_directions: Vec::new(),
            disable_tab_drop: false,
        }
    }

    pub fn with_size(mut self, size: SizeSpec) -> Self {
        self.size = Some(size);
        self
    }

    pub fn with_min_width(mut self, min_width: DimensionConstraint) -> Self {
        self.min_width = Some(min_width);
        self
    }

    pub fn with_min_height(mut self, min_height: DimensionConstraint) -> Self {
        self.min_height = Some(min_height);
        self
    }

    pub fn with_tab_position(mut self, pos: TabPosition) -> Self {
        self.tab_position = Some(pos);
        self
    }

    pub fn with_state(mut self, state: serde_json::Value) -> Self {
        self.component_state = Some(state);
        self
    }

    pub fn with_closeable(mut self, closeable: bool) -> Self {
        self.closeable = Some(closeable);
        self
    }

    pub fn with_minimized(mut self, minimized: bool) -> Self {
        self.minimized = minimized;
        self
    }

    pub fn with_prevent_empty_closure(mut self, prevent: bool) -> Self {
        self.prevent_empty_closure = prevent;
        self
    }

    pub fn with_disable_split(mut self, disable: bool) -> Self {
        self.disable_split = disable;
        self
    }

    pub fn with_disabled_split_directions(
        mut self,
        dirs: impl IntoIterator<Item = SplitDirection>,
    ) -> Self {
        self.disabled_split_directions = dedup_split_directions(dirs);
        self
    }

    pub fn with_disable_tab_drop(mut self, disable: bool) -> Self {
        self.disable_tab_drop = disable;
        self
    }

    pub fn with_controls(
        mut self,
        minimize: bool,
        maximize: bool,
        close: bool,
        popout: bool,
    ) -> Self {
        self.display_minimize_button = minimize;
        self.display_maximize_button = maximize;
        self.display_close_button = close;
        self.display_popout_button = popout;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutConfig {
    #[serde(default)]
    pub settings: Option<LayoutSettings>,
    #[serde(default)]
    pub content: Vec<ItemConfig>,
}

impl LayoutConfig {
    pub fn from_root(root: ItemConfig) -> Self {
        Self {
            settings: None,
            content: vec![root],
        }
    }
}

