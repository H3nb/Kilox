// SPDX-License-Identifier: GPL-3.0-only
pub use kilox_host::draw2d::Region;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbLayout {
    pub offset: i32,
    pub scanlength: i32,
}

/// MIDP 2.0 Sprite transform values, also used by Graphics.drawRegion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageTransform {
    None = 0,
    MirrorRot180 = 1,
    Mirror = 2,
    Rot180 = 3,
    MirrorRot270 = 4,
    Rot90 = 5,
    Rot270 = 6,
    MirrorRot90 = 7,
}

impl TryFrom<i32> for ImageTransform {
    type Error = GraphicsError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::MirrorRot180),
            2 => Ok(Self::Mirror),
            3 => Ok(Self::Rot180),
            4 => Ok(Self::MirrorRot270),
            5 => Ok(Self::Rot90),
            6 => Ok(Self::Rot270),
            7 => Ok(Self::MirrorRot90),
            _ => Err(GraphicsError::InvalidTransform),
        }
    }
}

impl ImageTransform {
    pub(super) fn dimensions(self, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::None | Self::Mirror | Self::Rot180 | Self::MirrorRot180 => (width, height),
            Self::MirrorRot270 | Self::Rot90 | Self::Rot270 | Self::MirrorRot90 => (height, width),
        }
    }

    pub fn source_pixel(self, x: u32, y: u32, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::None => (x, y),
            Self::Mirror => (width - 1 - x, y),
            Self::Rot180 => (width - 1 - x, height - 1 - y),
            Self::MirrorRot180 => (x, height - 1 - y),
            Self::Rot90 => (y, height - 1 - x),
            Self::Rot270 => (width - 1 - y, x),
            Self::MirrorRot90 => (width - 1 - y, height - 1 - x),
            Self::MirrorRot270 => (y, x),
        }
    }
}

/// A validated image anchor: one horizontal and one vertical MIDP flag.
/// Zero is accepted as TOP | LEFT; BASELINE is invalid for images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageAnchor(i32);

impl ImageAnchor {
    const HORIZONTAL: i32 = 1 | 4 | 8;
    const VERTICAL: i32 = 2 | 16 | 32;

    pub const TOP_LEFT: Self = Self(16 | 4);

    pub(super) fn offsets(self, width: u32, height: u32) -> (i64, i64) {
        let x = match self.0 & Self::HORIZONTAL {
            1 => width / 2,
            8 => width,
            _ => 0,
        };
        let y = match self.0 & Self::VERTICAL {
            2 => height / 2,
            32 => height,
            _ => 0,
        };
        (i64::from(x), i64::from(y))
    }
}

impl TryFrom<i32> for ImageAnchor {
    type Error = GraphicsError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        if value == 0 {
            return Ok(Self::TOP_LEFT);
        }
        if value & !(Self::HORIZONTAL | Self::VERTICAL) != 0
            || !matches!(value & Self::HORIZONTAL, 1 | 4 | 8)
            || !matches!(value & Self::VERTICAL, 2 | 16 | 32)
        {
            return Err(GraphicsError::InvalidAnchor);
        }
        Ok(Self(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsError {
    TargetMismatch,
    InvalidDimensions,
    InvalidClip,
    NonOpaqueTarget,
    TranslationLimit,
    InvalidRegion,
    InvalidScanlength,
    InvalidTransform,
    InvalidAnchor,
    InvalidColor,
    ImmutableImage,
    UnsupportedAlphaCopy,
    ArrayBounds,
}

impl std::fmt::Display for GraphicsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TargetMismatch => "drawing state belongs to different target dimensions",
            Self::InvalidDimensions => {
                "drawing target dimensions exceed the pixel budget or are zero"
            }
            Self::InvalidClip => "physical clip is outside the drawing target",
            Self::NonOpaqueTarget => "LCDUI drawing requires an opaque destination",
            Self::TranslationLimit => "translation exceeds the bounded drawing coordinate range",
            Self::InvalidRegion => "source region is invalid for the image",
            Self::InvalidScanlength => "readback rows must not overlap",
            Self::InvalidTransform => "unknown image transform",
            Self::InvalidAnchor => "invalid image anchor flags",
            Self::InvalidColor => "color component is outside 0..255",
            Self::ImmutableImage => "immutable images cannot be drawing destinations",
            Self::UnsupportedAlphaCopy => "copyArea with a nonopaque source is unsupported",
            Self::ArrayBounds => "RGB layout exceeds the array",
        })
    }
}

impl std::error::Error for GraphicsError {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StrokeStyle {
    #[default]
    Solid = 0,
    Dotted = 1,
}

impl StrokeStyle {
    pub(super) fn covers(self, position: i64) -> bool {
        self == Self::Solid || position % 2 == 0
    }
}
