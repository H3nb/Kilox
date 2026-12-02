// SPDX-License-Identifier: GPL-3.0-only

@group(0) @binding(0) var framebuffer: texture_2d<f32>;
@group(0) @binding(1) var framebuffer_sampler: sampler;

override encode_srgb: bool = false;
override crt: bool = false;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> Vertex {
    let positions = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let point = positions[index];
    return Vertex(vec4f(point, 0.0, 1.0), point * vec2f(0.5, -0.5) + vec2f(0.5));
}

fn to_srgb(linear: vec3f) -> vec3f {
    let low = linear * 12.92;
    let high = 1.055 * pow(linear, vec3f(1.0 / 2.4)) - vec3f(0.055);
    return select(high, low, linear <= vec3f(0.0031308));
}

@fragment
fn fragment_main(vertex: Vertex) -> @location(0) vec4f {
    // The sRGB input texture decodes before filtering. Effects operate on linear light.
    var rgb = textureSample(framebuffer, framebuffer_sampler, vertex.uv).rgb;
    if crt && (u32(vertex.position.y) & 1u) == 1u {
        rgb *= 0.72;
    }
    // An sRGB target encodes on write. Plain UNORM needs the equivalent conversion here.
    if encode_srgb {
        rgb = to_srgb(rgb);
    }
    return vec4f(rgb, 1.0);
}
