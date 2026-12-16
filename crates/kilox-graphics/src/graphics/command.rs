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

    /// Validates `copyArea` bounds and resolves the clipped `(source, dest_origin)`
    /// pair in logical target coordinates. Returns `Ok(None)` when clipped empty.
    pub fn copy_area_rects(
        &self,
        target_size: (u32, u32),
        region: Region,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<Option<(Rect, Point)>, GraphicsError> {
        let source_x = i64::from(region.x) + i64::from(self.translation.x);
        let source_y = i64::from(region.y) + i64::from(self.translation.y);
        let (target_width, target_height) = target_size;
        if region.width < 0
            || region.height < 0
            || source_x < 0
            || source_y < 0
            || source_x + i64::from(region.width) > i64::from(target_width)
            || source_y + i64::from(region.height) > i64::from(target_height)
        {
            return Err(GraphicsError::InvalidRegion);
        }
        let size = (region.width as u32, region.height as u32);
        let (anchor_x, anchor_y) = anchor.offsets(size.0, size.1);
        let origin = (
            i64::from(destination.x) + i64::from(self.translation.x) - anchor_x,
            i64::from(destination.y) + i64::from(self.translation.y) - anchor_y,
        );
        let clip = self.physical_clip();
        let x0 = origin.0.max(i64::from(clip.origin.x));
        let y0 = origin.1.max(i64::from(clip.origin.y));
        let x1 =
            (origin.0 + i64::from(size.0)).min(i64::from(clip.origin.x) + i64::from(clip.width));
        let y1 =
            (origin.1 + i64::from(size.1)).min(i64::from(clip.origin.y) + i64::from(clip.height));
        if x0 >= x1 || y0 >= y1 {
            return Ok(None);
        }
        let source = Rect {
            origin: Point {
                x: (source_x + x0 - origin.0) as i32,
                y: (source_y + y0 - origin.1) as i32,
            },
            width: (x1 - x0) as u32,
            height: (y1 - y0) as u32,
        };
        Ok(Some((
            source,
            Point {
                x: x0 as i32,
                y: y0 as i32,
            },
        )))
    }
}
