// SPDX-License-Identifier: GPL-3.0-only
//! Decodes LCDUI draw arguments before choosing a screen or image target.

use super::super::screen_raster::SurfaceBlit;
use super::{graphics_error, int, region, LcduiCall};
use crate::graphics::image::RasterImage;
use crate::graphics::{Graphics, ImageAnchor, ImageTransform, RgbLayout};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{ExecutionError, NativeFault, Value};
use crate::surface::Point;
use kilox_host::Shape2d;

/// Draw source resolved from the profile arena (image) or heap (RGB array).
pub(super) enum DrawSource<'a> {
    Image(&'a RasterImage),
    IntArray(&'a [i32]),
}

pub(super) fn shape(call: LcduiCall, arguments: &[Value]) -> Result<Shape2d, ExecutionError> {
    let point = |offset| Point {
        x: int(arguments[offset]),
        y: int(arguments[offset + 1]),
    };
    Ok(match call {
        LcduiCall::FillRect => Shape2d::FillRect(region(arguments)),
        LcduiCall::DrawRect => Shape2d::DrawRect(region(arguments)),
        LcduiCall::DrawLine => Shape2d::DrawLine {
            from: point(0),
            to: point(2),
        },
        LcduiCall::FillTriangle => Shape2d::FillTriangle([point(0), point(2), point(4)]),
        LcduiCall::FillRoundRect => Shape2d::FillRoundRect {
            region: region(arguments),
            arc_width: int(arguments[4]),
            arc_height: int(arguments[5]),
        },
        LcduiCall::DrawRoundRect => Shape2d::DrawRoundRect {
            region: region(arguments),
            arc_width: int(arguments[4]),
            arc_height: int(arguments[5]),
        },
        LcduiCall::FillArc => Shape2d::FillArc {
            region: region(arguments),
            start_angle: int(arguments[4]),
            arc_angle: int(arguments[5]),
        },
        LcduiCall::DrawArc => Shape2d::DrawArc {
            region: region(arguments),
            start_angle: int(arguments[4]),
            arc_angle: int(arguments[5]),
        },
        _ => return Err(ExecutionError::UnsupportedClassOperation),
    })
}

pub(super) fn cached_image_blit<'a>(
    call: LcduiCall,
    owner: u64,
    image: &'a RasterImage,
    arguments: &[Value],
) -> Result<SurfaceBlit<'a>, NativeFault> {
    Ok(image_blit(call, image, arguments)?.with_cache_key(Some((owner, image.version()))))
}

pub(super) fn image_blit<'a>(
    call: LcduiCall,
    image: &'a RasterImage,
    arguments: &[Value],
) -> Result<SurfaceBlit<'a>, NativeFault> {
    match call {
        LcduiCall::DrawImage => Ok(SurfaceBlit::image(
            image.surface(),
            ImageTransform::None,
            Point {
                x: int(arguments[1]),
                y: int(arguments[2]),
            },
            ImageAnchor::try_from(int(arguments[3])).map_err(graphics_error)?,
        )),
        LcduiCall::DrawRegion => Ok(SurfaceBlit {
            image: image.surface(),
            region: region(&arguments[1..]),
            transform: ImageTransform::try_from(int(arguments[5])).map_err(graphics_error)?,
            destination: Point {
                x: int(arguments[6]),
                y: int(arguments[7]),
            },
            anchor: ImageAnchor::try_from(int(arguments[8])).map_err(graphics_error)?,
            cache_key: None,
        }),
        _ => Err(ExecutionError::UnsupportedClassOperation.into()),
    }
}

pub(super) fn blit(
    call: LcduiCall,
    graphics: &mut Graphics<'_>,
    source: DrawSource<'_>,
    arguments: &[Value],
) -> Result<(), NativeFault> {
    if call != LcduiCall::DrawRgb {
        let DrawSource::Image(image) = source else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        return image_blit(call, image, arguments)?.draw(graphics);
    }
    let DrawSource::IntArray(data) = source else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let alpha = match int(arguments[7]) {
        0 => false,
        1 => true,
        _ => return Err(ExecutionError::UnsupportedClassOperation.into()),
    };
    graphics
        .draw_rgb_int(
            data,
            RgbLayout {
                offset: int(arguments[1]),
                scanlength: int(arguments[2]),
            },
            region(&arguments[3..]),
            alpha,
        )
        .map_err(graphics_error)
}
