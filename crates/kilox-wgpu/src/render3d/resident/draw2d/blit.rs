// SPDX-License-Identifier: GPL-3.0-only
use kilox_host::{ImageTransform2d, Point, Rect, RenderError3d, Surface};

use super::super::super::{
    geometry::{self, Area},
    target::{self, COLOR},
    Gpu,
};

const BLIT_SHELF_MIN: u32 = 1024;

#[derive(Default)]
pub(super) struct Blit {
    pub(super) texture: Option<wgpu::Texture>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_row_h: u32,
    bytes: Vec<u8>,
}

pub(in crate::render3d::resident) struct Image<'a> {
    pub(super) area: Area,
    pub(super) image: &'a Surface,
    pub(super) source: Rect,
    pub(super) transform: u32,
    pub(super) origin: Point,
}

impl Blit {
    pub(super) fn reset_shelf(&mut self) {
        self.shelf_x = 0;
        self.shelf_y = 0;
        self.shelf_row_h = 0;
    }

    pub(super) fn try_upload(
        &mut self,
        gpu: &Gpu,
        image: &Image<'_>,
    ) -> Result<Option<(u32, u32, bool)>, RenderError3d> {
        let Rect {
            origin,
            width,
            height,
        } = image.source;
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let base_dim = BLIT_SHELF_MIN.min(max_dim);
        let need_w = width.max(base_dim);
        let need_h = height.max(base_dim);
        let needs_alloc = self
            .texture
            .as_ref()
            .is_none_or(|tex| tex.width() < width || tex.height() < height);
        if needs_alloc {
            if self.shelf_x != 0 || self.shelf_y != 0 || self.shelf_row_h != 0 {
                return Ok(None);
            }
            let alloc_w = self
                .texture
                .as_ref()
                .map_or(need_w, |t| t.width().max(need_w));
            let alloc_h = self
                .texture
                .as_ref()
                .map_or(need_h, |t| t.height().max(need_h));
            self.texture = Some(gpu.checked(|| {
                target::texture(
                    gpu,
                    (alloc_w, alloc_h),
                    1,
                    COLOR,
                    wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    "Kilox resident image source",
                )
            })?);
        }
        let texture = self.texture.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let (tex_w, tex_h) = (texture.width(), texture.height());
        let (ox, oy, next_row_h) = if self.shelf_x + width > tex_w {
            (0, self.shelf_y + self.shelf_row_h, height)
        } else {
            (self.shelf_x, self.shelf_y, self.shelf_row_h.max(height))
        };
        if oy + height > tex_h {
            return Ok(None);
        }
        self.shelf_x = ox + width;
        self.shelf_y = oy;
        self.shelf_row_h = next_row_h;

        self.bytes.clear();
        geometry::reserve(&mut self.bytes, width as usize * height as usize * 4)?;
        let stride = image.image.dimensions().0 as usize;
        let mut translucent = false;
        for y in origin.y as usize..origin.y as usize + height as usize {
            let start = y * stride + origin.x as usize;
            for &pixel in &image.image.pixels()[start..start + width as usize] {
                let rgba = target::rgba(pixel);
                translucent |= rgba[3] != 0 && rgba[3] != 255;
                self.bytes.extend_from_slice(&rgba);
            }
        }
        let mut copy = texture.as_image_copy();
        copy.origin = wgpu::Origin3d { x: ox, y: oy, z: 0 };
        gpu.queue.write_texture(
            copy,
            &self.bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            target::extent((width, height)),
        );
        Ok(Some((ox, oy, translucent)))
    }
}

pub(super) fn transform_code(transform: ImageTransform2d) -> Option<u32> {
    Some(match transform {
        ImageTransform2d::Identity => 0,
        ImageTransform2d::Rotate90 => 1,
        ImageTransform2d::Rotate180 => 2,
        ImageTransform2d::Rotate270 => 3,
        ImageTransform2d::Mirror => 4,
        ImageTransform2d::MirrorRotate90 => 5,
        ImageTransform2d::MirrorRotate180 => 6,
        ImageTransform2d::MirrorRotate270 => 7,
        _ => return None,
    })
}
