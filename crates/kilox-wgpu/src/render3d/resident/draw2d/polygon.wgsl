// SPDX-License-Identifier: GPL-3.0-only

struct PolygonParams {
    scale: u32,
    color: u32,
    filled: u32,
    vertex_count: u32,
    verts: array<vec4f, 127>,
}

@group(0) @binding(0) var<uniform> params: PolygonParams;
@group(0) @binding(1) var previous_pixels: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let points = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(points[index], 0.0, 1.0);
}

fn poly_vertex(index: u32) -> vec2f {
    let pair = params.verts[index >> 1u];
    return select(pair.xy, pair.zw, (index & 1u) != 0u);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let p = position.xy / f32(params.scale);
    let n = params.vertex_count;
    var hit = false;
    var inside = false;
    var i = 0u;
    loop {
        if i >= n {
            break;
        }
        let next = select(i + 1u, 0u, i + 1u == n);
        let a = poly_vertex(i);
        let b = poly_vertex(next);
        if line_hit(p, a, b, false) {
            hit = true;
        }
        if params.filled != 0u {
            let crosses = (a.y <= p.y && b.y > p.y) || (b.y <= p.y && a.y > p.y);
            if crosses {
                let x_cross = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if x_cross > p.x {
                    inside = !inside;
                }
            }
        }
        i += 1u;
    }
    if !hit && !inside {
        discard;
    }
    let src = unpack_argb(params.color);
    if src.a == 0u {
        discard;
    }
    if src.a == 255u {
        return vec4f(src) / 255.0;
    }
    let dst = vec4u(round(textureLoad(previous_pixels, vec2u(position.xy), 0) * 255.0));
    return source_over(src, dst);
}
