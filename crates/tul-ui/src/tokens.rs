pub const GAP_XS: f32 = 4.0;
pub const GAP_S: f32 = 6.0;
pub const GAP_M: f32 = 8.0;
pub const GAP_L: f32 = 12.0;

pub const PAD_S: f32 = 6.0;
pub const PAD: f32 = 10.0;
pub const PAD_L: f32 = 16.0;

pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 6.0;
pub const RADIUS_LG: f32 = 8.0;

pub const FONT_XS: f32 = 10.5;
pub const FONT_S: f32 = 11.5;
pub const FONT_M: f32 = 12.5;
pub const FONT_L: f32 = 14.0;

pub const MIN_HIT_TARGET_PX: f32 = 24.0;
pub const PRIMARY_HIT_TARGET_PX: f32 = 28.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    #[default]
    Compact,
    Comfortable,
}

impl Density {
    pub fn row_height(self) -> f32 {
        match self {
            Self::Compact => 24.0,
            Self::Comfortable => 30.0,
        }
    }

    pub fn pad_x(self) -> f32 {
        match self {
            Self::Compact => 8.0,
            Self::Comfortable => 12.0,
        }
    }

    pub fn pad_y(self) -> f32 {
        match self {
            Self::Compact => 4.0,
            Self::Comfortable => 6.0,
        }
    }

    pub fn gap(self) -> f32 {
        match self {
            Self::Compact => GAP_S,
            Self::Comfortable => GAP_M,
        }
    }
}
