// SPDX-License-Identifier: GPL-3.0-only
//! Guest primitive assembly and conversion to WebGPU clip coordinates.

use kilox_host::{
    CullMode, DrawBatch3d, PipelineState3d, PrimitiveKind, Rect, RenderError3d, ShadingMode,
    TexGenMode, TextureCoords3d, Viewport3d,
};

pub(super) const STRIDE: usize = 84;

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

pub(super) fn validate(state: &PipelineState3d) -> Result<(), RenderError3d> {
    if !(0.0..=1.0).contains(&state.viewport.min_depth)
        || !(0.0..=1.0).contains(&state.viewport.max_depth)
    {
        return Err(RenderError3d::InvalidDimensions);
    }
    Ok(())
}

pub(super) fn topology(kind: PrimitiveKind) -> wgpu::PrimitiveTopology {
    use wgpu::PrimitiveTopology as T;
    match kind {
        PrimitiveKind::Points => T::PointList,
        PrimitiveKind::Lines | PrimitiveKind::LineStrip | PrimitiveKind::LineLoop => T::LineList,
        PrimitiveKind::Triangles | PrimitiveKind::TriangleStrip | PrimitiveKind::TriangleFan => {
            T::TriangleList
        }
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    clip: [f32; 4],
    color: [f32; 4],
    texture: [[f32; 3]; 2],
    eye: [f32; 4],
    normal: [f32; 3],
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
        scale: u32,
        max_bytes: u64,
    ) -> Result<u32, RenderError3d> {
        self.vertices.clear();
        self.bytes.clear();
        let count = batch.indices.map_or(batch.positions.len(), <[u16]>::len);
        let (primitives, arity) = match batch.primitive {
            PrimitiveKind::Points => (count, 1),
            PrimitiveKind::Lines => (count / 2, 2),
            PrimitiveKind::LineStrip => (count.saturating_sub(1), 2),
            PrimitiveKind::LineLoop => (if count >= 2 { count } else { 0 }, 2),
            PrimitiveKind::Triangles => (count / 3, 3),
            PrimitiveKind::TriangleStrip | PrimitiveKind::TriangleFan => {
                (count.saturating_sub(2), 3)
            }
        };
        if primitives == 0 || (arity == 3 && state.cull_mode == CullMode::Both) {
            return Ok(0);
        }
        let expanded = scale > 1 && arity < 3;
        let capacity = primitives
            .checked_mul(STRIDE * if expanded { 6 } else { arity })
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
        let matrix = normal_matrix(&state.model_view);
        for (i, &[x, y, z]) in batch.positions.iter().enumerate() {
            let w = batch
                .position_w
                .and_then(|values| values.get(i))
                .copied()
                .unwrap_or(1.0);
            let eye = mul(&state.model_view, [x, y, z, w]);
            let [x, y, z, w] = mul(&state.projection, eye);
            // Scissor clips to the guest viewport. Remap XY into the full
            // attachment to support guest viewports outside its bounds.
            let clip = [
                (f64::from(x) * sx + f64::from(w) * tx) as f32,
                (f64::from(y) * sy + f64::from(w) * ty) as f32,
                w * 0.5 + if reverse { -z * 0.5 } else { z * 0.5 },
                w,
            ];
            let [nx, ny, nz] = batch
                .normals
                .and_then(|values| values.get(i))
                .copied()
                .unwrap_or([0.0, 0.0, 1.0]);
            let normal =
                std::array::from_fn(|j| matrix[0][j] * nx + matrix[1][j] * ny + matrix[2][j] * nz);
            let color = batch
                .colors
                .and_then(|values| values.get(i))
                .copied()
                .unwrap_or(batch.default_color)
                .map(|channel| f32::from(channel) / 255.0);
            let texture = std::array::from_fn(|u| {
                let Some(unit) = state.textures[u] else {
                    return [0.0, 0.0, 1.0];
                };
                let st = if unit.tex_gen == TexGenMode::SphereMap {
                    let [nx, ny, _] = normalized(normal);
                    [0.5 + 0.5 * nx, 0.5 - 0.5 * ny, 0.0]
                } else {
                    match batch.tex_coords[u] {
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
                    }
                };
                let [s, t, _, q] = mul(&unit.matrix, [st[0], st[1], st[2], 1.0]);
                [s, t, q]
            });
            self.vertices.push(Vertex {
                clip,
                color,
                texture,
                eye,
                normal,
            });
        }
        let index = |i| {
            batch
                .indices
                .and_then(|values| values.get(i))
                .map_or(i, |n| usize::from(*n))
        };
        for i in 0..primitives {
            let slots = match batch.primitive {
                PrimitiveKind::Points => [i, i, i],
                PrimitiveKind::Lines => [2 * i, 2 * i + 1, i],
                PrimitiveKind::LineStrip => [i, i + 1, i],
                PrimitiveKind::LineLoop => [i, (i + 1) % count, i],
                PrimitiveKind::Triangles => [3 * i, 3 * i + 1, 3 * i + 2],
                PrimitiveKind::TriangleStrip if i % 2 == 1 => [i + 1, i, i + 2],
                PrimitiveKind::TriangleStrip => [i, i + 1, i + 2],
                PrimitiveKind::TriangleFan => [0, i + 1, i + 2],
            };
            let [Some(a), Some(b), Some(c)] =
                std::array::from_fn(|j| self.vertices.get(index(slots[j.min(arity - 1)])))
            else {
                return Err(RenderError3d::BackendFailure);
            };
            let vertices = [a, b, c];
            let vertices = &vertices[..arity];
            if vertices
                .iter()
                .any(|v| !v.clip.iter().all(|c| c.is_finite()))
                || vertices.iter().all(|v| v.clip[3] <= 0.0)
            {
                continue;
            }
            if expanded {
                let center_outside = |axis: usize, edge: f64, sign: f64| {
                    vertices.iter().all(|v| {
                        sign * (f64::from(v.clip[axis]) - edge * f64::from(v.clip[3])) > 0.0
                    })
                };
                if center_outside(0, tx - sx, -1.0)
                    || center_outside(0, tx + sx, 1.0)
                    || center_outside(1, ty - sy, -1.0)
                    || center_outside(1, ty + sy, 1.0)
                {
                    continue;
                }
                let corners = if arity == 1 {
                    point_quad(a.clip, width, height)
                } else {
                    line_quad(a.clip, b.clip, width, height)
                };
                if let Some(corners) = corners {
                    for i in [0, 1, 2, 2, 1, 3] {
                        let v = vertices[(i / 2).min(arity - 1)];
                        encode(
                            &mut self.bytes,
                            corners[i],
                            v,
                            shade_vertex(state, vertices, v),
                        );
                    }
                }
            } else {
                for &v in vertices {
                    encode(&mut self.bytes, v.clip, v, shade_vertex(state, vertices, v));
                }
            }
        }
        u32::try_from(self.bytes.len() / STRIDE).map_err(|_| RenderError3d::AllocationFailed)
    }
}

fn shade_vertex<'a>(
    state: &PipelineState3d,
    vertices: &[&'a Vertex],
    source: &'a Vertex,
) -> &'a Vertex {
    // The final submitted vertex supplies the lighting inputs for flat shading.
    if state.shading == ShadingMode::Flat {
        vertices[vertices.len() - 1]
    } else {
        source
    }
}

fn encode(bytes: &mut Vec<u8>, clip: [f32; 4], v: &Vertex, shade: &Vertex) {
    for c in clip
        .into_iter()
        .chain(shade.color)
        .chain(v.texture[0])
        .chain([-v.eye[2]])
        .chain(v.texture[1])
        .chain(cartesian(shade.eye))
        .chain(shade.normal)
    {
        bytes.extend_from_slice(&c.to_le_bytes());
    }
}

// A one-pixel guest point owns the logical cell containing its center.
fn point_quad([x, y, z, w]: [f32; 4], width: f64, height: f64) -> Option<[[f32; 4]; 4]> {
    if w <= 0.0 || z < 0.0 || z > w || x < -w || x > w || y < -w || y > w {
        return None;
    }
    let x = ((f64::from(x) / f64::from(w) + 1.0) * width * 0.5).floor();
    let y = ((1.0 - f64::from(y) / f64::from(w)) * height * 0.5).floor();
    Some(
        [[x, y], [x, y + 1.0], [x + 1.0, y], [x + 1.0, y + 1.0]].map(|[x, y]| {
            [
                ((2.0 * x / width - 1.0) * f64::from(w)) as f32,
                ((1.0 - 2.0 * y / height) * f64::from(w)) as f32,
                z,
                w,
            ]
        }),
    )
}

// A half logical pixel on either side of the segment. The homogeneous
// difference gives the projected direction even for endpoints behind the eye.
fn line_quad(a: [f32; 4], b: [f32; 4], width: f64, height: f64) -> Option<[[f32; 4]; 4]> {
    let aw = f64::from(a[3]);
    let bw = f64::from(b[3]);
    let dx = (f64::from(b[0]) * aw - f64::from(a[0]) * bw) * width;
    let dy = (f64::from(b[1]) * aw - f64::from(a[1]) * bw) * height;
    let length = dx.hypot(dy);
    if length == 0.0 {
        return None;
    }
    let shift = |[x, y, z, w]: [f32; 4], side: f64| {
        let shift = side * f64::from(w) / length;
        [
            (f64::from(x) - dy * shift / width) as f32,
            (f64::from(y) + dx * shift / height) as f32,
            z,
            w,
        ]
    };
    Some([shift(a, -1.0), shift(a, 1.0), shift(b, -1.0), shift(b, 1.0)])
}

fn mul(m: &[f32; 16], v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| m[i] * v[0] + m[4 + i] * v[1] + m[8 + i] * v[2] + m[12 + i] * v[3])
}

fn cartesian([x, y, z, w]: [f32; 4]) -> [f32; 3] {
    if w == 0.0 {
        [x, y, z]
    } else {
        [x / w, y / w, z / w]
    }
}

fn normalized(value: [f32; 3]) -> [f32; 3] {
    let square: f32 = value.iter().map(|&x| x * x).sum();
    if square.is_finite() && square > 1e-24 {
        let inv = square.sqrt().recip();
        value.map(|x| x * inv)
    } else {
        [0.0; 3]
    }
}

fn normal_matrix(m: &[f32; 16]) -> [[f32; 3]; 3] {
    let [a, b, c] = std::array::from_fn(|i| [m[i * 4], m[i * 4 + 1], m[i * 4 + 2]]);
    let cross = |u: [f32; 3], v: [f32; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let cofactor = [cross(b, c), cross(c, a), cross(a, b)];
    let det: f32 = a.into_iter().zip(cofactor[0]).map(|(x, y)| x * y).sum();
    if det.is_finite() && det.abs() >= 1e-12 {
        let inv = det.recip();
        cofactor.map(|col| col.map(|x| x * inv))
    } else {
        [a, b, c]
    }
}

pub(super) fn reserve<T>(vec: &mut Vec<T>, count: usize) -> Result<(), RenderError3d> {
    vec.try_reserve(count)
        .map_err(|_| RenderError3d::AllocationFailed)
}
