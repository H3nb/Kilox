// SPDX-License-Identifier: GPL-3.0-only

struct TextParams {
    dimensions: vec2f,
    color: u32,
    underline: i32,
    scale: i32,
}
@group(0) @binding(0) var<uniform> params: TextParams;
@group(0) @binding(1) var glyphs: texture_2d_array<f32>;
@group(0) @binding(2) var previous: texture_2d<f32>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) origin: vec2i,
    @location(1) @interpolate(flat) atlas: vec3u,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @location(0) bounds: vec4i, @location(1) atlas: vec4u) -> Vertex {
    let corners = array(vec2i(0, 0), vec2i(1, 0), vec2i(0, 1), vec2i(1, 1));
    let pixel = vec2f(bounds.xy + corners[i] * bounds.zw);
    let ndc = pixel / params.dimensions * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return Vertex(vec4f(ndc, 0.0, 1.0), bounds.xy, atlas.xyz);
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4f {
    let pixel = vec2i(in.position.xy);
    var source = unpack_argb(params.color);
    if in.atlas.z != 0xffffffffu {
        // The underline quad owns this row, so translucent text blends once.
        if pixel.y >= params.underline && pixel.y < params.underline + params.scale {
            discard;
        }
        let local = pixel - in.origin;
        let coverage = textureLoad(glyphs, local + vec2i(in.atlas.xy), i32(in.atlas.z), 0).r;
        source.a = (source.a * u32(round(coverage * 255.0)) + 127u) / 255u;
    }
    if source.a == 0u { discard; }
    if source.a == 255u { return vec4f(source) / 255.0; }
    return source_over(source, vec4u(round(textureLoad(previous, pixel, 0) * 255.0)));
}
