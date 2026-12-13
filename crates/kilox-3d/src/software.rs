// SPDX-License-Identifier: GPL-3.0-only
//! Pure-Rust CPU implementation of `kilox_host::Renderer3d`.

use crate::clip::ClipVertex;
use crate::raster::RasterTarget;
use crate::texture::CachedTexture;
use kilox_host::{
    Clear3d, DrawBatch3d, PipelineState3d, Point, Rect, RenderError3d, RenderTarget3d, Renderer3d,
    Surface, TextureUpload, Viewport3d, MAX_PIXELS,
};
use std::collections::BTreeMap;

mod batch;
use batch::{blit_background, draw_batch, intersect_rect};

#[derive(Debug)]
struct ActivePass {
    target: RenderTarget3d,
    width: u32,
    height: u32,
    clip: Rect,
    depth_enabled: bool,
    color: Vec<u32>,
    depth: Vec<u32>,
}

/// Deterministic, `#![forbid(unsafe_code)]` software 3D backend operating at
/// logical 1x guest resolution.
#[derive(Debug, Default)]
pub struct SoftwareRenderer3d {
    textures: BTreeMap<kilox_host::TextureId, CachedTexture>,
    active: Option<ActivePass>,
    vertex_scratch: Vec<ClipVertex>,
    reusable_color: Vec<u32>,
    reusable_depth: Vec<u32>,
    force_reference_raster: bool,
}

impl SoftwareRenderer3d {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of textures currently cached (useful for diagnostics and tests).
    pub fn cached_texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn has_texture(&self, key: kilox_host::TextureKey) -> bool {
        self.textures.get(&key.id).is_some_and(|tex| tex.key == key)
    }

    /// Forces the generic reference triangle rasterizer instead of integer fast paths.
    ///
    /// Intended for differential parity testing against the fast paths.
    #[doc(hidden)]
    pub fn set_force_reference_raster(&mut self, force: bool) {
        self.force_reference_raster = force;
    }

    /// Encodes a `Surface` as a binary PPM (`P6`) image for headless visual inspection/testing.
    pub fn encode_surface_ppm(surface: &Surface) -> Vec<u8> {
        let (w, h) = surface.dimensions();
        let header = format!("P6\n{w} {h}\n255\n");
        let mut out = Vec::with_capacity(header.len() + (w as usize * h as usize * 3));
        out.extend_from_slice(header.as_bytes());
        for &px in surface.pixels() {
            out.push(((px >> 16) & 255) as u8);
            out.push(((px >> 8) & 255) as u8);
            out.push((px & 255) as u8);
        }
        out
    }
}

impl Renderer3d for SoftwareRenderer3d {
    fn begin_target(
        &mut self,
        target: RenderTarget3d,
        clip: Rect,
        depth_enabled: bool,
        initial_color: Option<&Surface>,
    ) -> Result<(), RenderError3d> {
        if self.active.is_some() {
            return Err(RenderError3d::TargetAlreadyActive);
        }
        let (width, height) = target.dimensions();
        let count = u64::from(width) * u64::from(height);
        if count == 0 || count > MAX_PIXELS as u64 {
            return Err(RenderError3d::InvalidDimensions);
        }
        if initial_color.is_some_and(|src| src.dimensions() != (width, height)) {
            return Err(RenderError3d::TargetMismatch);
        }
        let count = count as usize;
        let mut color = std::mem::take(&mut self.reusable_color);
        color.clear();
        if color.capacity() < count && color.try_reserve_exact(count).is_err() {
            self.reusable_color = color;
            return Err(RenderError3d::AllocationFailed);
        }
        if let Some(src) = initial_color {
            color.extend_from_slice(src.pixels());
        } else {
            color.resize(count, 0xff00_0000);
        }
        let mut depth = std::mem::take(&mut self.reusable_depth);
        depth.clear();
        if depth_enabled {
            if depth.capacity() < count && depth.try_reserve_exact(count).is_err() {
                self.reusable_color = color;
                self.reusable_depth = depth;
                return Err(RenderError3d::AllocationFailed);
            }
            depth.resize(count, 1.0f32.to_bits());
        }

        let clamped_clip = intersect_rect(
            clip,
            Rect {
                origin: Point { x: 0, y: 0 },
                width,
                height,
            },
        );

        self.active = Some(ActivePass {
            target,
            width,
            height,
            clip: clamped_clip,
            depth_enabled,
            color,
            depth,
        });
        Ok(())
    }

    fn clear(
        &mut self,
        clear: Clear3d<'_>,
        viewport: Viewport3d,
        scissor: Option<Rect>,
    ) -> Result<(), RenderError3d> {
        let pass = self.active.as_mut().ok_or(RenderError3d::NoActiveTarget)?;
        let mut area = intersect_rect(
            pass.clip,
            Rect {
                origin: Point {
                    x: viewport.x,
                    y: viewport.y,
                },
                width: viewport.width,
                height: viewport.height,
            },
        );
        if let Some(sc) = scissor {
            area = intersect_rect(area, sc);
        }
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }

        let stride = pass.width as usize;
        let x0 = area.origin.x as usize;
        let x1 = x0 + area.width as usize;
        let y0 = area.origin.y as usize;
        let y1 = y0 + area.height as usize;

        if let Some(color) = clear.color {
            for y in y0..y1 {
                let row = y * stride;
                pass.color[row + x0..row + x1].fill(color);
            }
        }

        if let Some(bg) = clear.background_image {
            blit_background(pass, &bg, &viewport, area);
        }

        if let Some(depth_val) = clear.depth {
            if pass.depth_enabled {
                let clamped = depth_val.clamp(0.0, 1.0);
                for y in y0..y1 {
                    let row = y * stride;
                    pass.depth[row + x0..row + x1].fill(clamped.to_bits());
                }
            }
        }
        Ok(())
    }

    fn sync_texture(&mut self, upload: TextureUpload<'_>) -> Result<(), RenderError3d> {
        if !self.has_texture(upload.key) {
            self.textures
                .insert(upload.key.id, CachedTexture::from_upload(&upload)?);
        }
        Ok(())
    }

    fn has_texture(&self, key: kilox_host::TextureKey) -> bool {
        SoftwareRenderer3d::has_texture(self, key)
    }

    fn sync_texture_levels(
        &mut self,
        key: kilox_host::TextureKey,
        (mut width, mut height): (u32, u32),
        format: kilox_host::TextureFormat3d,
        mips: &[&[i8]],
    ) -> Result<(), RenderError3d> {
        if self.has_texture(key) {
            return Ok(());
        }
        let max_levels = (u32::BITS - width.max(height).leading_zeros()) as usize;
        if mips.is_empty() || mips.len() > max_levels {
            return Err(RenderError3d::InvalidTexture);
        }
        let mut levels = Vec::new();
        levels
            .try_reserve_exact(mips.len())
            .map_err(|_| RenderError3d::AllocationFailed)?;
        for &pixels in mips {
            levels.push(crate::texture::MipLevel::from_components(
                width,
                height,
                format,
                pixels,
                |byte| byte as u8,
            )?);
            width = (width / 2).max(1);
            height = (height / 2).max(1);
        }
        self.textures.insert(
            key.id,
            CachedTexture {
                key,
                format,
                levels,
            },
        );
        Ok(())
    }

    fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.textures.retain(|&id, _| live(id.owner()));
    }

    fn draw(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        let pass = self.active.as_mut().ok_or(RenderError3d::NoActiveTarget)?;
        let target = RasterTarget {
            width: pass.width,
            height: pass.height,
            color: &mut pass.color,
            depth: pass.depth_enabled.then_some(pass.depth.as_mut_slice()),
            clip: pass.clip,
            force_reference: self.force_reference_raster,
        };
        draw_batch(
            target,
            &self.textures,
            &mut self.vertex_scratch,
            state,
            batch,
        )
    }

    fn draw_into(
        &mut self,
        target: RenderTarget3d,
        surface: &mut Surface,
        depth: Option<&mut [u32]>,
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        let (width, height) = surface.dimensions();
        if target.dimensions() != (width, height) {
            return Err(RenderError3d::TargetMismatch);
        }
        let clip = intersect_rect(
            clip,
            Rect {
                origin: Point { x: 0, y: 0 },
                width,
                height,
            },
        );
        if let Some(values) = depth.as_ref() {
            let stride = width as usize;
            let required = if clip.width == 0 || clip.height == 0 {
                0
            } else {
                (clip.origin.y as usize + clip.height as usize) * stride
            };
            if values.len() < required
                || values.len() > surface.pixels().len()
                || !values.len().is_multiple_of(stride)
            {
                return Err(RenderError3d::DepthAttachmentMismatch);
            }
        }
        let raster = RasterTarget {
            width,
            height,
            color: surface.pixels_mut(),
            depth,
            clip,
            force_reference: self.force_reference_raster,
        };
        draw_batch(
            raster,
            &self.textures,
            &mut self.vertex_scratch,
            state,
            batch,
        )
    }

    fn end_target(
        &mut self,
        target: RenderTarget3d,
        dst_logical: Option<&mut Surface>,
    ) -> Result<(), RenderError3d> {
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if pass.target != target
            || dst_logical
                .as_ref()
                .is_some_and(|dst| dst.dimensions() != target.dimensions())
        {
            return Err(RenderError3d::TargetMismatch);
        }
        let Some(mut pass) = self.active.take() else {
            return Err(RenderError3d::NoActiveTarget);
        };
        if let Some(dst) = dst_logical {
            dst.pixels_mut().copy_from_slice(&pass.color);
            dst.recompute_alpha_class();
        }
        pass.color.clear();
        pass.depth.clear();
        self.reusable_color = pass.color;
        self.reusable_depth = pass.depth;
        Ok(())
    }

    fn invalidate_caches(&mut self) {
        self.textures.clear();
        self.active = None;
        self.reusable_color.clear();
        self.reusable_color.shrink_to_fit();
        self.reusable_depth.clear();
        self.reusable_depth.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_pass_reuses_color_and_depth_buffers_and_clears_on_invalidate() {
        let mut renderer = SoftwareRenderer3d::new();
        let clip = Rect {
            origin: Point { x: 0, y: 0 },
            width: 8,
            height: 8,
        };
        let target = RenderTarget3d::Screen {
            width: 8,
            height: 8,
        };
        renderer.begin_target(target, clip, true, None).unwrap();
        let color_ptr = renderer.active.as_ref().unwrap().color.as_ptr();
        let depth_ptr = renderer.active.as_ref().unwrap().depth.as_ptr();
        renderer.end_target(target, None).unwrap();

        // Depth-disabled pass must preserve the cached depth allocation.
        renderer.begin_target(target, clip, false, None).unwrap();
        assert_eq!(renderer.active.as_ref().unwrap().color.as_ptr(), color_ptr);
        renderer.end_target(target, None).unwrap();

        renderer.begin_target(target, clip, true, None).unwrap();
        assert_eq!(renderer.active.as_ref().unwrap().color.as_ptr(), color_ptr);
        assert_eq!(renderer.active.as_ref().unwrap().depth.as_ptr(), depth_ptr);
        renderer.end_target(target, None).unwrap();

        renderer.invalidate_caches();
        assert_eq!(renderer.reusable_color.capacity(), 0);
        assert_eq!(renderer.reusable_depth.capacity(), 0);
    }
}
