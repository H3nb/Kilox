// SPDX-License-Identifier: GPL-3.0-only
//! Decodes LCDUI draw arguments before choosing a screen or image target.

use super::super::screen_raster::SurfaceBlit;
use super::{graphics_error, int, region, LcduiCall};
use crate::execution::vm::{ExecutionError, NativeFault, ObjectBody, Value};
use crate::graphics::{Graphics, ImageAnchor, ImageTransform, RgbLayout};
use crate::surface::Point;
use kilox_host::Shape2d;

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

pub(super) fn image_blit<'a>(
    call: LcduiCall,
    source: &'a ObjectBody,
    arguments: &[Value],
) -> Result<SurfaceBlit<'a>, NativeFault> {
    let ObjectBody::Image(image) = source else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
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
        }),
        _ => Err(ExecutionError::UnsupportedClassOperation.into()),
    }
}

pub(super) fn blit(
    call: LcduiCall,
    graphics: &mut Graphics<'_>,
    source: &ObjectBody,
    arguments: &[Value],
) -> Result<(), NativeFault> {
    if call != LcduiCall::DrawRgb {
        return image_blit(call, source, arguments)?.draw(graphics);
    }
    let ObjectBody::IntArray(data) = source else {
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
