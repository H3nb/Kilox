// SPDX-License-Identifier: GPL-3.0-only

@group(0) @binding(0) var<uniform> params: array<vec4u, 4>;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(1) @binding(0) var source_depth: texture_depth_2d;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let vertices = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(vertices[i], 0.0, 1.0);
}

@fragment
fn seed_color(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureLoad(source, vec2i(p.xy) / i32(params[0].x), 0);
}

@fragment
fn box_color(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let scale = i32(params[0].x);
    let base = vec2i(p.xy) * scale;
    // The 64 MiB attachment budget bounds the sum and rounding addend.
    var sum = vec4u(0u);
    for (var y = 0; y < scale; y++) {
        for (var x = 0; x < scale; x++) {
            sum += vec4u(round(textureLoad(source, base + vec2i(x, y), 0) * 255.0));
        }
    }
    let count = u32(scale * scale);
    // Round ties up in byte space. Identical blocks survive exactly.
    return vec4f((sum + vec4u(count / 2u)) / count) / 255.0;
}

fn representative(p: vec2f) -> vec2i {
    let scale = i32(params[0].x);
    return vec2i(p) * scale + vec2i(scale / 2);
}

@fragment
fn center_color(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureLoad(source, representative(p.xy), 0);
}

struct Resolved {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn center_pair(@builtin(position) p: vec4f) -> Resolved {
    let texel = representative(p.xy);
    return Resolved(textureLoad(source, texel, 0), textureLoad(source_depth, texel, 0));
}
