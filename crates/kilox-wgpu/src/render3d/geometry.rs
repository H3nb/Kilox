// SPDX-License-Identifier: GPL-3.0-only
//! Guest triangle assembly and conversion to WebGPU clip coordinates.

use kilox_host::{
    CullMode, DrawBatch3d, PipelineState3d, PrimitiveKind, Rect, RenderError3d, ShadingMode,
    TexGenMode, TextureCoords3d, Viewport3d,
};

pub(super) const STRIDE: usize = 44;

#[derive(Debug, Clone, Copy)]
pub(super) struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub(super) fn area(
    size: (u32, u32),
    rect: Rect,
    view: Viewport3d,
    scissor: Option<Rect>,
) -> Option<Area> {
    let mut bounds = [0, 0, i64::from(size.0), i64::from(size.1)];
    let mut intersect = |x, y, w, h| {
        let (x, y) = (i64::from(x), i64::from(y));
        bounds[0] = bounds[0].max(x);
        bounds[1] = bounds[1].max(y);
        bounds[2] = bounds[2].min(x + i64::from(w));
        bounds[3] = bounds[3].min(y + i64::from(h));
    };
    intersect(rect.origin.x, rect.origin.y, rect.width, rect.height);
    intersect(view.x, view.y, view.width, view.height);
    if let Some(s) = scissor {
        intersect(s.origin.x, s.origin.y, s.width, s.height);
    }
    let [x, y, right, bottom] = bounds;
    (x < right && y < bottom).then(|| Area {
        x: x as u32,
        y: y as u32,
        width: (right - x) as u32,
        height: (bottom - y) as u32,
    })
}

pub(super) fn validate(
    state: &PipelineState3d,
    batch: &DrawBatch3d<'_>,
) -> Result<(), RenderError3d> {
    if !matches!(
        batch.primitive,
        PrimitiveKind::Triangles | PrimitiveKind::TriangleStrip | PrimitiveKind::TriangleFan
    ) || matches!(state.shading, ShadingMode::Toon { .. })
        || state.lighting_enabled
        || state.fog.is_some()
        || state.textures[1].is_some()
        || state.textures[0].is_some_and(|unit| unit.tex_gen != TexGenMode::ExplicitUv)
        || state.polygon_offset_factor != 0.0
        || state.polygon_offset_units != 0.0
    {
        return Err(RenderError3d::BackendFailure);
    }
    if !(0.0..=1.0).contains(&state.viewport.min_depth)
        || !(0.0..=1.0).contains(&state.viewport.max_depth)
    {
        return Err(RenderError3d::InvalidDimensions);
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    clip: [f32; 4],
    color: [f32; 4],
    texture: [f32; 3],
}

#[derive(Default)]
pub(super) struct Geometry {
    vertices: Vec<Vertex>,
    pub bytes: Vec<u8>,
}

impl Geometry {
    pub fn assemble(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
        target: (u32, u32),
        max_bytes: u64,
    ) -> Result<u32, RenderError3d> {
        self.vertices.clear();
        self.bytes.clear();
        let count = batch.indices.map_or(batch.positions.len(), <[u16]>::len);
        if count < 3 || state.cull_mode == CullMode::Both {
            return Ok(0);
        }
        let triangles = match batch.primitive {
            PrimitiveKind::Triangles => count / 3,
            PrimitiveKind::TriangleStrip | PrimitiveKind::TriangleFan => count - 2,
            _ => return Err(RenderError3d::BackendFailure),
        };
        let capacity = triangles
            .checked_mul(STRIDE * 3)
            .filter(|&size| size as u64 <= max_bytes)
            .ok_or(RenderError3d::AllocationFailed)?;
        reserve(&mut self.bytes, capacity)?;
        reserve(&mut self.vertices, batch.positions.len())?;
        let vp = state.viewport;
        let (width, height) = (f64::from(target.0), f64::from(target.1));
        let sx = f64::from(vp.width) / width;
        let sy = f64::from(vp.height) / height;
        let tx = (2.0 * f64::from(vp.x) + f64::from(vp.width) - width) / width;
        let ty = (height - 2.0 * f64::from(vp.y) - f64::from(vp.height)) / height;
        let reverse = vp.min_depth > vp.max_depth;
        for (i, &[x, y, z]) in batch.positions.iter().enumerate() {
            let w = batch
                .position_w
                .and_then(|values| values.get(i))
                .copied()
                .unwrap_or(1.0);
            let [x, y, z, w] = mul(&state.projection, mul(&state.model_view, [x, y, z, w]));
            // The scissor clips to the guest viewport. Remapping XY into the
            // full attachment also supports guest viewports outside its bounds.
            let clip = [
                (f64::from(x) * sx + f64::from(w) * tx) as f32,
                (f64::from(y) * sy + f64::from(w) * ty) as f32,
                w * 0.5 + if reverse { -z * 0.5 } else { z * 0.5 },
                w,
            ];
            let color = batch
                .colors
                .and_then(|values| values.get(i))
                .copied()
                .unwrap_or(batch.default_color)
                .map(|channel| f32::from(channel) / 255.0);
            let texture = state.textures[0].map_or([0.0, 0.0, 1.0], |unit| {
                let st = match batch.tex_coords[0] {
                    Some(TextureCoords3d::Projective(values)) => {
                        return values.get(i).copied().unwrap_or([0.0, 0.0, 1.0]);
                    }
                    Some(TextureCoords3d::Constant(value)) => return value,
                    Some(TextureCoords3d::Uvr(values)) => {
                        values.get(i).copied().unwrap_or_default()
                    }
                    Some(TextureCoords3d::Uv(values)) => {
                        let [s, t] = values.get(i).copied().unwrap_or_default();
                        [s, t, 0.0]
                    }
                    _ => [0.0; 3],
                };
                let [s, t, _, q] = mul(&unit.matrix, [st[0], st[1], st[2], 1.0]);
                [s, t, q]
            });
            self.vertices.push(Vertex {
                clip,
                color,
                texture,
            });
        }
        let index = |i| {
            batch
                .indices
                .and_then(|values| values.get(i))
                .map_or(i, |n| usize::from(*n))
        };
        for i in 0..triangles {
            let slots = match batch.primitive {
                PrimitiveKind::Triangles => [3 * i, 3 * i + 1, 3 * i + 2],
                PrimitiveKind::TriangleStrip if i % 2 == 1 => [i + 1, i, i + 2],
                PrimitiveKind::TriangleStrip => [i, i + 1, i + 2],
                _ => [0, i + 1, i + 2],
            };
            let [Some(&a), Some(&b), Some(&c)] = slots.map(|slot| self.vertices.get(index(slot)))
            else {
                return Err(RenderError3d::BackendFailure);
            };
            let vertices = [a, b, c];
            if vertices
                .iter()
                .any(|v| !v.clip.iter().all(|c| c.is_finite()))
                || vertices.iter().all(|v| v.clip[3] <= 0.0)
            {
                continue;
            }
            for v in vertices {
                let color = if state.shading == ShadingMode::Flat {
                    c.color
                } else {
                    v.color
                };
                for component in v.clip.into_iter().chain(color).chain(v.texture) {
                    self.bytes.extend_from_slice(&component.to_le_bytes());
                }
            }
        }
        u32::try_from(self.bytes.len() / STRIDE).map_err(|_| RenderError3d::AllocationFailed)
    }
}

fn mul(m: &[f32; 16], v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| m[i] * v[0] + m[4 + i] * v[1] + m[8 + i] * v[2] + m[12 + i] * v[3])
}

pub(super) fn reserve<T>(vec: &mut Vec<T>, count: usize) -> Result<(), RenderError3d> {
    vec.try_reserve(count)
        .map_err(|_| RenderError3d::AllocationFailed)
}
