// SPDX-License-Identifier: GPL-3.0-only
use kilox_host::{ImageTransform2d, Point, Rect, RenderError3d, Surface, SurfaceAlpha, Viewport3d};

use super::super::super::{
    geometry::{self, Area},
    target::{self, Attachments, COLOR},
    Gpu,
};
use super::super::composite::Composite;
use super::{
    quads::{QuadInstance, Quads},
    shapes::{command_words, Bounds},
    sprite_cache::SpriteCache,
    SubmitOutcome,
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
    pub(super) cache_key: Option<(u64, u64)>,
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
        let known_non_translucent = image.image.alpha_class() != SurfaceAlpha::Translucent;
        let mut translucent = false;
        for y in origin.y as usize..origin.y as usize + height as usize {
            let start = y * stride + origin.x as usize;
            for &pixel in &image.image.pixels()[start..start + width as usize] {
                let rgba = target::rgba(pixel);
                if !known_non_translucent {
                    translucent |= rgba[3] != 0 && rgba[3] != 255;
                }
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

#[allow(clippy::too_many_arguments)]
pub(super) fn submit_image(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    working: &Attachments,
    composite: &mut Composite,
    blit: &mut Blit,
    sprites: &mut SpriteCache,
    quads: &mut Quads,
    image: &Image<'_>,
) -> Result<SubmitOutcome, RenderError3d> {
    let max = gpu.device.limits().max_texture_dimension_2d;
    if image.source.width > max || image.source.height > max {
        return Ok(SubmitOutcome::Fallback);
    }
    if let Some((owner, revision)) = image.cache_key {
        if let Some(entry) = sprites.get_or_upload(gpu, owner, revision, image.image)? {
            let src_offset = (image.source.origin.x as u32, image.source.origin.y as u32);
            if entry.alpha != SurfaceAlpha::Translucent {
                let binding = match &entry.quad_binding {
                    Some(binding) => binding.clone(),
                    None => {
                        let binding = quads.texture_bind_group(gpu, &entry.texture)?;
                        entry.quad_binding = Some(binding.clone());
                        binding
                    }
                };
                let texture = entry.texture.clone();
                let queued = quads.queue(
                    gpu,
                    encoder,
                    working,
                    &texture,
                    &binding,
                    QuadInstance {
                        area: image.area,
                        origin: image.origin,
                        src_size: (image.source.width, image.source.height),
                        src_offset,
                        transform: image.transform,
                    },
                )?;
                return Ok(if queued {
                    SubmitOutcome::Drawn
                } else {
                    SubmitOutcome::NeedsFlush
                });
            }
            quads.flush_into(gpu, encoder, working)?;
            if composite.needs_flush() {
                return Ok(SubmitOutcome::NeedsFlush);
            }
            composite_blit(
                gpu,
                encoder,
                working,
                composite,
                &entry.texture,
                image,
                src_offset,
                true,
            )?;
            return Ok(SubmitOutcome::Drawn);
        }
    }

    if composite.needs_flush() || quads.is_full() {
        return Ok(SubmitOutcome::NeedsFlush);
    }
    let Some((ox, oy, translucent)) = blit.try_upload(gpu, image)? else {
        return Ok(SubmitOutcome::NeedsFlush);
    };
    let texture = blit.texture.as_ref().ok_or(RenderError3d::BackendFailure)?;
    if !translucent {
        let binding = quads.shelf_bind_group(gpu, texture)?;
        let queued = quads.queue(
            gpu,
            encoder,
            working,
            texture,
            &binding,
            QuadInstance {
                area: image.area,
                origin: image.origin,
                src_size: (image.source.width, image.source.height),
                src_offset: (ox, oy),
                transform: image.transform,
            },
        )?;
        return Ok(if queued {
            SubmitOutcome::Drawn
        } else {
            SubmitOutcome::NeedsFlush
        });
    }
    quads.flush_into(gpu, encoder, working)?;
    composite_blit(
        gpu,
        encoder,
        working,
        composite,
        texture,
        image,
        (ox, oy),
        true,
    )?;
    Ok(SubmitOutcome::Drawn)
}

#[allow(clippy::too_many_arguments)]
fn composite_blit(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    working: &Attachments,
    composite: &mut Composite,
    texture: &wgpu::Texture,
    image: &Image<'_>,
    (ox, oy): (u32, u32),
    translucent: bool,
) -> Result<(), RenderError3d> {
    let mut params = command_words(
        12,
        image.transform,
        0,
        [
            image.origin.x as f32,
            image.origin.y as f32,
            image.source.width as f32,
            image.source.height as f32,
        ],
        [ox as f32, oy as f32, 0.0, 0.0],
    );
    params[0] = working.size.scale;
    composite.command(
        gpu,
        encoder,
        working,
        image.area,
        Some(texture),
        translucent,
        params,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn blit_hd(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    dest: &Attachments,
    composite: &mut Composite,
    source_tex: &wgpu::Texture,
    source_logical: (u32, u32),
    source_rect: Rect,
    transform: ImageTransform2d,
    top_left: Point,
    clip: Rect,
) -> Result<SubmitOutcome, RenderError3d> {
    let Some(code) = transform_code(transform) else {
        return Ok(SubmitOutcome::Fallback);
    };
    if source_rect.origin.x < 0
        || source_rect.origin.y < 0
        || i64::from(source_rect.origin.x) + i64::from(source_rect.width)
            > i64::from(source_logical.0)
        || i64::from(source_rect.origin.y) + i64::from(source_rect.height)
            > i64::from(source_logical.1)
    {
        return Err(RenderError3d::TargetMismatch);
    }
    let Some(clip_area) = geometry::area(
        dest.size.logical,
        clip,
        Viewport3d::full(dest.size.logical.0, dest.size.logical.1),
        None,
    ) else {
        return Ok(SubmitOutcome::Drawn);
    };
    let (dw, dh) = if code % 2 == 0 {
        (source_rect.width, source_rect.height)
    } else {
        (source_rect.height, source_rect.width)
    };
    let Some(area) = Bounds::from_size(
        (i64::from(top_left.x), i64::from(top_left.y)),
        i64::from(dw),
        i64::from(dh),
    )
    .clip(clip_area) else {
        return Ok(SubmitOutcome::Drawn);
    };
    if composite.needs_flush() {
        return Ok(SubmitOutcome::NeedsFlush);
    }
    let mut params = command_words(
        13,
        code,
        0,
        [
            top_left.x as f32,
            top_left.y as f32,
            source_rect.width as f32,
            source_rect.height as f32,
        ],
        [
            source_rect.origin.x as f32,
            source_rect.origin.y as f32,
            0.0,
            0.0,
        ],
    );
    params[0] = dest.size.scale;
    // The same scratch texture holds the pre-draw destination for alpha blending.
    // Overlapping pixels in both snapshots have identical original values.
    let scratch;
    let source_tex = if source_tex == &dest.color {
        let visible = visible_source(area, top_left, source_rect, code);
        scratch = composite.destination(gpu, dest.size)?.clone();
        super::super::composite::snapshot(encoder, dest, &scratch, dest.size.scissor(visible));
        &scratch
    } else {
        source_tex
    };
    composite.command(gpu, encoder, dest, area, Some(source_tex), true, params)?;
    Ok(SubmitOutcome::Drawn)
}

// Invert the shader's rotation, then the source mirror. The destination has
// already been intersected with the transformed image bounds and target clip.
fn visible_source(area: Area, origin: Point, source: Rect, code: u32) -> Area {
    let x = (i64::from(area.x) - i64::from(origin.x)) as u32;
    let y = (i64::from(area.y) - i64::from(origin.y)) as u32;
    let (w, h) = (area.width, area.height);
    let (mut sx, sy, width, height) = match code & 3 {
        0 => (x, y, w, h),
        1 => (y, source.height - x - w, h, w),
        2 => (source.width - x - w, source.height - y - h, w, h),
        _ => (source.width - y - h, x, h, w),
    };
    if code >= 4 {
        sx = source.width - sx - width;
    }
    Area {
        x: source.origin.x as u32 + sx,
        y: source.origin.y as u32 + sy,
        width,
        height,
    }
}

pub(super) fn prepare_blit<'a>(
    area: Area,
    image: &'a Surface,
    source: Rect,
    transform: ImageTransform2d,
    top_left: Point,
    cache_key: Option<(u64, u64)>,
) -> Result<Option<super::Prepared<'a>>, RenderError3d> {
    let Some(transform) = transform_code(transform) else {
        return Ok(None);
    };
    if source.origin.x < 0
        || source.origin.y < 0
        || i64::from(source.origin.x) + i64::from(source.width) > i64::from(image.dimensions().0)
        || i64::from(source.origin.y) + i64::from(source.height) > i64::from(image.dimensions().1)
    {
        return Err(RenderError3d::TargetMismatch);
    }
    let (width, height) = if transform % 2 == 0 {
        (source.width, source.height)
    } else {
        (source.height, source.width)
    };
    let bounds = Bounds::from_size(
        (i64::from(top_left.x), i64::from(top_left.y)),
        i64::from(width),
        i64::from(height),
    );
    Ok(Some(bounds.clip(area).map_or(
        super::Prepared::Empty,
        |area| {
            super::Prepared::Image(Image {
                area,
                image,
                source,
                transform,
                origin: top_left,
                cache_key,
            })
        },
    )))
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
