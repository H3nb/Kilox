// SPDX-License-Identifier: GPL-3.0-only
//! Logical guest coordinates and physical render attachment dimensions.

use kilox_host::{RenderError3d, RenderTarget3d};

use super::{geometry::Area, target, Gpu};

/// Maximum texel storage for the color and optional depth of one 3D target.
/// 256 MiB accommodates up to 16x internal scaling on QVGA (240x320 -> 3840x5120)
/// while still bounding larger logical screens safely against GPU memory limits.
pub const GPU_3D_ATTACHMENT_BUDGET_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RasterSize {
    pub logical: (u32, u32),
    pub physical: (u32, u32),
    pub scale: u32,
}

impl RasterSize {
    pub fn logical(size: (u32, u32)) -> Self {
        Self {
            logical: size,
            physical: size,
            scale: 1,
        }
    }

    pub fn for_target(
        gpu: &Gpu,
        id: RenderTarget3d,
        requested: u32,
        depth: bool,
    ) -> Result<Self, RenderError3d> {
        let logical = id.dimensions();
        let scale = if matches!(id, RenderTarget3d::Screen { .. }) {
            requested
        } else {
            1
        };
        if scale == 0 || scale > maximum(gpu, logical, depth)? {
            return Err(RenderError3d::InvalidDimensions);
        }
        Ok(Self {
            logical,
            physical: (logical.0 * scale, logical.1 * scale),
            scale,
        })
    }

    pub fn scissor(self, area: Area) -> Area {
        Area {
            x: area.x * self.scale,
            y: area.y * self.scale,
            width: area.width * self.scale,
            height: area.height * self.scale,
        }
    }
}

pub(super) fn maximum(gpu: &Gpu, size: (u32, u32), depth: bool) -> Result<u32, RenderError3d> {
    target::check_size(gpu, size)?;
    let (w, h) = size;
    let limit = gpu.device.limits().max_texture_dimension_2d;
    let logical_bytes = u64::from(w) * u64::from(h) * if depth { 8 } else { 4 };
    let by_bytes = (GPU_3D_ATTACHMENT_BUDGET_BYTES / logical_bytes).isqrt() as u32;
    Ok((limit / w.max(h)).min(by_bytes))
}
