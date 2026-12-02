// SPDX-License-Identifier: GPL-3.0-only
//! Pure-Rust CPU implementation of `kilox_host::Renderer3d`.

use crate::clip::{clip_line, clip_triangle, point_in_frustum, ClipVertex};
use crate::lighting::shade_vertex;
use crate::math::{mat3_mul_vec3, mat4_mul, mat4_mul_vec4, normal_matrix_from_mat4};
use crate::raster::{
    edge_function, rasterize_line, rasterize_point, rasterize_triangle, RasterTarget, ScreenVertex,
};
use crate::texture::{sphere_map_uv, transform_uv, CachedTexture};
use kilox_host::{
    BackgroundBlit, BackgroundRepeat, Clear3d, CullMode, DrawBatch3d, PipelineState3d, Point,
    PrimitiveKind, Rect, RenderError3d, RenderTarget3d, Renderer3d, ShadingMode, Surface,
    TexGenMode, TextureCoords3d, TextureUpload, Viewport3d, Winding, MAX_PIXELS, MAX_TEX_UNITS,
};
use std::collections::HashMap;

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
    textures: HashMap<kilox_host::TextureId, CachedTexture>,
    active: Option<ActivePass>,
    vertex_scratch: Vec<ClipVertex>,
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

    fn cache_texture(&mut self, decoded: CachedTexture) -> Result<(), RenderError3d> {
        if !self.textures.contains_key(&decoded.key.id) {
            self.textures
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
        }
        self.textures.insert(decoded.key.id, decoded);
        Ok(())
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
        let mut color = Vec::new();
        color
            .try_reserve_exact(count)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        if let Some(src) = initial_color {
            color.extend_from_slice(src.pixels());
        } else {
            color.resize(count, 0xff00_0000);
        }
        let mut depth = Vec::new();
        if depth_enabled {
            depth
                .try_reserve_exact(count)
                .map_err(|_| RenderError3d::AllocationFailed)?;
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
            self.cache_texture(CachedTexture::from_upload(&upload)?)?;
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
        self.cache_texture(CachedTexture {
            key,
            format,
            levels,
        })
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
        if let Some(dst) = dst_logical {
            let all_opaque = pass.color.iter().all(|&px| (px >> 24) == 255);
            dst.pixels_mut().copy_from_slice(&pass.color);
            dst.set_known_opaque(all_opaque);
        }
        self.active = None;
        Ok(())
    }

    fn invalidate_caches(&mut self) {
        self.textures.clear();
        self.active = None;
    }
}

fn draw_batch(
    mut target: RasterTarget<'_>,
    textures: &HashMap<kilox_host::TextureId, CachedTexture>,
    vertex_scratch: &mut Vec<ClipVertex>,
    state: &PipelineState3d,
    batch: &DrawBatch3d<'_>,
) -> Result<(), RenderError3d> {
    if batch.positions.is_empty() || state.viewport.width == 0 || state.viewport.height == 0 {
        return Ok(());
    }

    target.clip = intersect_rect(
        target.clip,
        Rect {
            origin: Point {
                x: state.viewport.x,
                y: state.viewport.y,
            },
            width: state.viewport.width,
            height: state.viewport.height,
        },
    );
    if let Some(scissor) = state.scissor {
        target.clip = intersect_rect(target.clip, scissor);
    }
    if target.clip.width == 0 || target.clip.height == 0 {
        return Ok(());
    }

    // Transform and light all vertices in the batch once.
    let mvp = mat4_mul(&state.projection, &state.model_view);
    let normal_mat = normal_matrix_from_mat4(&state.model_view);
    vertex_scratch.clear();
    vertex_scratch
        .try_reserve(batch.positions.len())
        .map_err(|_| RenderError3d::AllocationFailed)?;

    let default_color = rgba_bytes_to_f32(batch.default_color);
    for (i, &pos) in batch.positions.iter().enumerate() {
        let w = batch
            .position_w
            .and_then(|values| values.get(i))
            .copied()
            .unwrap_or(1.0);
        let position = [pos[0], pos[1], pos[2], w];
        let eye = mat4_mul_vec4(&state.model_view, position);
        let eye_depth = -eye[2];
        let [x, y, z, w] = eye;
        let eye_pos = if w == 0.0 {
            [x, y, z]
        } else {
            [x / w, y / w, z / w]
        };
        let clip = mat4_mul_vec4(&mvp, position);

        let raw_normal = batch
            .normals
            .and_then(|n| n.get(i).copied())
            .unwrap_or([0.0, 0.0, 1.0]);
        let eye_normal = mat3_mul_vec3(&normal_mat, raw_normal);

        let vcolor = batch
            .colors
            .and_then(|c| c.get(i).copied())
            .map(rgba_bytes_to_f32)
            .unwrap_or(default_color);

        let front_color = shade_vertex(state, eye_pos, eye_normal, vcolor, false);
        let back_color = if state.two_sided_lighting && state.lighting_enabled {
            shade_vertex(state, eye_pos, eye_normal, vcolor, true)
        } else {
            front_color
        };

        let mut tex_coords = [[0.0, 0.0, 1.0]; MAX_TEX_UNITS];
        for (unit, dst) in tex_coords.iter_mut().enumerate() {
            if let Some(ref unit_state) = state.textures[unit] {
                let uv = match unit_state.tex_gen {
                    TexGenMode::ExplicitUv => match batch.tex_coords[unit] {
                        Some(TextureCoords3d::Projective(coords)) => {
                            *dst = coords.get(i).copied().unwrap_or(*dst);
                            continue;
                        }
                        Some(TextureCoords3d::Constant(coords)) => {
                            *dst = coords;
                            continue;
                        }
                        Some(TextureCoords3d::Uvr(coords)) => {
                            coords.get(i).copied().unwrap_or_default()
                        }
                        Some(TextureCoords3d::Uv(coords)) => {
                            let [s, t] = coords.get(i).copied().unwrap_or_default();
                            [s, t, 0.0]
                        }
                        _ => [0.0, 0.0, 0.0],
                    },
                    TexGenMode::SphereMap => {
                        let [s, t] = sphere_map_uv(eye_normal);
                        [s, t, 0.0]
                    }
                };
                *dst = transform_uv(&unit_state.matrix, uv);
            }
        }

        vertex_scratch.push(ClipVertex {
            clip,
            eye_depth,
            color: front_color,
            back_color,
            tex_coords,
        });
    }

    let index_count = batch.indices.map_or(batch.positions.len(), <[u16]>::len);
    let vert_len = vertex_scratch.len();
    let resolve = |slot: usize| -> Option<usize> {
        let idx = match batch.indices {
            Some(indices) => usize::from(*indices.get(slot)?),
            None => slot,
        };
        (idx < vert_len).then_some(idx)
    };

    match batch.primitive {
        PrimitiveKind::Points => {
            for slot in 0..index_count {
                let Some(i0) = resolve(slot) else { continue };
                let v = vertex_scratch[i0];
                if point_in_frustum(&v) {
                    let sv = ScreenVertex::from_clip(&v, &state.viewport, false);
                    rasterize_point(&mut target, state, textures, &sv);
                }
            }
        }
        PrimitiveKind::Lines => {
            for pair in (0..index_count).step_by(2) {
                let (Some(i0), Some(i1)) = (resolve(pair), resolve(pair + 1)) else {
                    break;
                };
                emit_line(
                    &mut target,
                    state,
                    textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                );
            }
        }
        PrimitiveKind::LineStrip => {
            for slot in 0..index_count.saturating_sub(1) {
                let (Some(i0), Some(i1)) = (resolve(slot), resolve(slot + 1)) else {
                    break;
                };
                emit_line(
                    &mut target,
                    state,
                    textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                );
            }
        }
        PrimitiveKind::LineLoop => {
            if index_count >= 2 {
                for slot in 0..index_count {
                    let next = (slot + 1) % index_count;
                    let (Some(i0), Some(i1)) = (resolve(slot), resolve(next)) else {
                        break;
                    };
                    emit_line(
                        &mut target,
                        state,
                        textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                    );
                }
            }
        }
        PrimitiveKind::Triangles => {
            for tri in (0..index_count).step_by(3) {
                let (Some(i0), Some(i1), Some(i2)) =
                    (resolve(tri), resolve(tri + 1), resolve(tri + 2))
                else {
                    break;
                };
                emit_triangle(
                    &mut target,
                    state,
                    textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                    vertex_scratch[i2],
                );
            }
        }
        PrimitiveKind::TriangleStrip => {
            for slot in 0..index_count.saturating_sub(2) {
                let (Some(i0), Some(i1), Some(i2)) =
                    (resolve(slot), resolve(slot + 1), resolve(slot + 2))
                else {
                    break;
                };
                // Odd strip triangles flip winding to preserve consistent front orientation.
                if slot % 2 == 0 {
                    emit_triangle(
                        &mut target,
                        state,
                        textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                        vertex_scratch[i2],
                    );
                } else {
                    emit_triangle(
                        &mut target,
                        state,
                        textures,
                        vertex_scratch[i1],
                        vertex_scratch[i0],
                        vertex_scratch[i2],
                    );
                }
            }
        }
        PrimitiveKind::TriangleFan => {
            if let Some(i0) = resolve(0) {
                for slot in 1..index_count.saturating_sub(1) {
                    let (Some(i1), Some(i2)) = (resolve(slot), resolve(slot + 1)) else {
                        break;
                    };
                    emit_triangle(
                        &mut target,
                        state,
                        textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                        vertex_scratch[i2],
                    );
                }
            }
        }
    }
    Ok(())
}

fn emit_line(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    textures: &HashMap<kilox_host::TextureId, CachedTexture>,
    mut a: ClipVertex,
    b: ClipVertex,
) {
    if matches!(state.shading, ShadingMode::Flat) {
        a.color = b.color;
    }
    if let Some([ca, cb]) = clip_line(a, b, state.perspective_correction) {
        let sa = ScreenVertex::from_clip(&ca, &state.viewport, false);
        let sb = ScreenVertex::from_clip(&cb, &state.viewport, false);
        rasterize_line(target, state, textures, &sa, &sb);
    }
}

fn emit_triangle(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    textures: &HashMap<kilox_host::TextureId, CachedTexture>,
    mut v0: ClipVertex,
    mut v1: ClipVertex,
    v2: ClipVertex,
) {
    if matches!(state.shading, ShadingMode::Flat) {
        v0.color = v2.color;
        v1.color = v2.color;
        v0.back_color = v2.back_color;
        v1.back_color = v2.back_color;
    }

    let poly = clip_triangle(v0, v1, v2, state.perspective_correction);
    let verts = poly.as_slice();
    if verts.len() < 3 {
        return;
    }

    for i in 1..verts.len() - 1 {
        let a = ScreenVertex::from_clip(&verts[0], &state.viewport, false);
        let b = ScreenVertex::from_clip(&verts[i], &state.viewport, false);
        let c = ScreenVertex::from_clip(&verts[i + 1], &state.viewport, false);

        // In top-left screen coordinates (+Y down), `area < 0` corresponds to NDC CCW.
        let area = edge_function(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() <= 1e-8 || !area.is_finite() {
            continue;
        }
        let is_ccw = area < 0.0;
        let is_front = match state.front_face {
            Winding::Ccw => is_ccw,
            Winding::Cw => !is_ccw,
        };
        let culled = matches!(
            (state.cull_mode, is_front),
            (CullMode::Back, false) | (CullMode::Front, true) | (CullMode::Both, _)
        );
        if culled {
            continue;
        }

        let use_back = !is_front && state.two_sided_lighting && state.lighting_enabled;
        let (sa, sb, sc) = if use_back {
            (
                ScreenVertex::from_clip(&verts[0], &state.viewport, true),
                ScreenVertex::from_clip(&verts[i], &state.viewport, true),
                ScreenVertex::from_clip(&verts[i + 1], &state.viewport, true),
            )
        } else {
            (a, b, c)
        };

        if area > 0.0 {
            rasterize_triangle(target, state, textures, &sa, &sb, &sc, area);
        } else {
            rasterize_triangle(target, state, textures, &sa, &sc, &sb, -area);
        }
    }
}

fn blit_background(pass: &mut ActivePass, bg: &BackgroundBlit<'_>, vp: &Viewport3d, area: Rect) {
    if bg.crop_width == 0 || bg.crop_height == 0 || vp.width == 0 || vp.height == 0 {
        return;
    }
    let (img_w, img_h) = bg.image.dimensions();
    if img_w == 0 || img_h == 0 {
        return;
    }
    let img_pixels = bg.image.pixels();
    let stride = pass.width as usize;
    let x0 = area.origin.x;
    let x1 = x0 + area.width as i32;
    let y0 = area.origin.y;
    let y1 = y0 + area.height as i32;

    for y in y0..y1 {
        let rel_y = (y - vp.y) as f32 / vp.height as f32;
        let src_y_raw = bg.crop_y + (rel_y * bg.crop_height as f32).floor() as i32;
        let src_y = match bg.mode_y {
            BackgroundRepeat::Repeat => src_y_raw.rem_euclid(img_h as i32) as usize,
            BackgroundRepeat::Border => {
                if src_y_raw < 0 || src_y_raw >= img_h as i32 {
                    continue;
                }
                src_y_raw as usize
            }
        };
        let row_dst = y as usize * stride;
        let row_src = src_y * img_w as usize;
        for x in x0..x1 {
            let rel_x = (x - vp.x) as f32 / vp.width as f32;
            let src_x_raw = bg.crop_x + (rel_x * bg.crop_width as f32).floor() as i32;
            let src_x = match bg.mode_x {
                BackgroundRepeat::Repeat => src_x_raw.rem_euclid(img_w as i32) as usize,
                BackgroundRepeat::Border => {
                    if src_x_raw < 0 || src_x_raw >= img_w as i32 {
                        continue;
                    }
                    src_x_raw as usize
                }
            };
            pass.color[row_dst + x as usize] = img_pixels[row_src + src_x];
        }
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = i64::from(a.origin.x).max(i64::from(b.origin.x));
    let y0 = i64::from(a.origin.y).max(i64::from(b.origin.y));
    let x1 = (i64::from(a.origin.x) + i64::from(a.width))
        .min(i64::from(b.origin.x) + i64::from(b.width));
    let y1 = (i64::from(a.origin.y) + i64::from(a.height))
        .min(i64::from(b.origin.y) + i64::from(b.height));
    if x1 <= x0 || y1 <= y0 {
        Rect {
            origin: Point { x: 0, y: 0 },
            width: 0,
            height: 0,
        }
    } else {
        Rect {
            origin: Point {
                x: x0 as i32,
                y: y0 as i32,
            },
            width: (x1 - x0) as u32,
            height: (y1 - y0) as u32,
        }
    }
}

#[inline]
fn rgba_bytes_to_f32(bytes: [u8; 4]) -> [f32; 4] {
    const INV_255: f32 = 1.0 / 255.0;
    [
        f32::from(bytes[0]) * INV_255,
        f32::from(bytes[1]) * INV_255,
        f32::from(bytes[2]) * INV_255,
        f32::from(bytes[3]) * INV_255,
    ]
}
