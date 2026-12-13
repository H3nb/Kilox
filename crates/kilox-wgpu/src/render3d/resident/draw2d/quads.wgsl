// SPDX-License-Identifier: GPL-3.0-only

struct QuadUniforms {
    dimensions: vec2f,
    scale: u32,
    _pad: u32,
}

@group(0) @binding(0) var<uniform> uniforms: QuadUniforms;
@group(1) @binding(0) var source_pixels: texture_2d<f32>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) origin: vec2i,
    @location(1) @interpolate(flat) src_size: vec2i,
    @location(2) @interpolate(flat) src_offset: vec2i,
    @location(3) @interpolate(flat) transform: u32,
}

@vertex
fn vertex(
    @builtin(vertex_index) i: u32,
    @location(0) bounds: vec4u,
    @location(1) origin_and_size: vec4i,
    @location(2) src_offset_and_transform: vec4u,
) -> Vertex {
    let corners = array(vec2u(0u, 0u), vec2u(1u, 0u), vec2u(0u, 1u), vec2u(1u, 1u));
    let pixel = vec2f(bounds.xy + corners[i] * bounds.zw);
    let ndc = pixel / uniforms.dimensions * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return Vertex(
        vec4f(ndc, 0.0, 1.0),
        origin_and_size.xy,
        origin_and_size.zw,
        vec2i(src_offset_and_transform.xy),
        src_offset_and_transform.z,
    );
}

fn blit_source(p: vec2i, source_size: vec2i, transform: u32) -> vec2i {
    var source = p;
    switch transform & 3u {
        case 1u: { source = vec2i(p.y, source_size.y - 1 - p.x); }
        case 2u: { source = source_size - 1 - p; }
        case 3u: { source = vec2i(source_size.x - 1 - p.y, p.x); }
        default: {}
    }
    if transform >= 4u { source.x = source_size.x - 1 - source.x; }
    return source;
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4f {
    let pixel = vec2u(in.position.xy);
    let p = vec2i(pixel / uniforms.scale) - in.origin;
    let src_pos = blit_source(p, in.src_size, in.transform) + in.src_offset;
    let source = textureLoad(source_pixels, src_pos, 0);
    if u32(round(source.a * 255.0)) == 0u {
        discard;
    }
    return source;
}
