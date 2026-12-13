// SPDX-License-Identifier: GPL-3.0-only
//! Shared image geometry for CPU drawing and resident-screen submission.

use super::{validate_region, GraphicsError, GraphicsState, ImageAnchor, ImageTransform, Region};
use crate::surface::{Point, Rect, Surface};
use kilox_host::{DrawCommand2d, ImageTransform2d};

pub(super) struct RegionPlacement {
    pub origin: (i64, i64),
    pub size: (u32, u32),
}

pub(super) fn region_placement(
    image: &Surface,
    region: Region,
    transform: ImageTransform,
    destination: Point,
    anchor: ImageAnchor,
    translation: Point,
) -> Result<RegionPlacement, GraphicsError> {
    if region.width < 0 || region.height < 0 {
        return Err(GraphicsError::InvalidRegion);
    }
    validate_region(image, region)?;
    let (width, height) = transform.dimensions(region.width as u32, region.height as u32);
    let (x, y) = anchor.offsets(width, height);
    let origin = (
        i64::from(destination.x) + i64::from(translation.x) - x,
        i64::from(destination.y) + i64::from(translation.y) - y,
    );
    Ok(RegionPlacement {
        origin,
        size: (width, height),
    })
}

impl GraphicsState {
    /// Validates the source and resolves the transformed destination anchor.
    pub fn region_command<'a>(
        &self,
        image: &'a Surface,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<Option<DrawCommand2d<'a>>, GraphicsError> {
        let placement = region_placement(
            image,
            region,
            transform,
            destination,
            anchor,
            self.translation,
        )?;
        let (x, y) = placement.origin;
        let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else {
            return Ok(None);
        };
        if region.width == 0 || region.height == 0 {
            return Ok(None);
        }
        let transform = match transform {
            ImageTransform::None => ImageTransform2d::Identity,
            ImageTransform::Rot90 => ImageTransform2d::Rotate90,
            ImageTransform::Rot180 => ImageTransform2d::Rotate180,
            ImageTransform::Rot270 => ImageTransform2d::Rotate270,
            ImageTransform::Mirror => ImageTransform2d::Mirror,
            ImageTransform::MirrorRot90 => ImageTransform2d::MirrorRotate90,
            ImageTransform::MirrorRot180 => ImageTransform2d::MirrorRotate180,
            ImageTransform::MirrorRot270 => ImageTransform2d::MirrorRotate270,
        };
        Ok(Some(DrawCommand2d::BlitSurface {
            image,
            source: Rect {
                origin: Point {
                    x: region.x,
                    y: region.y,
                },
                width: region.width as u32,
                height: region.height as u32,
            },
            transform,
            top_left: Point { x, y },
            clip: self.physical_clip(),
            cache_key: None,
        }))
    }
}
