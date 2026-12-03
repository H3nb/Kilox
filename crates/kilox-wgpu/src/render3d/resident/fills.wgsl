// SPDX-License-Identifier: GPL-3.0-only

@group(0) @binding(0) var<uniform> dimensions: vec2f;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) color: u32,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @location(0) bounds: vec4u, @location(1) color: u32) -> Vertex {
    let corners = array(vec2u(0, 0), vec2u(1, 0), vec2u(0, 1), vec2u(1, 1));
    let pixel = vec2f(bounds.xy + corners[i] * bounds.zw);
    let ndc = pixel / dimensions * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return Vertex(vec4f(ndc, 0.0, 1.0), color);
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4f {
    return vec4f(unpack_argb(in.color)) / 255.0;
}
