// SPDX-License-Identifier: GPL-3.0-only

struct Params {
    scale: u32,
    mode: u32,
    color: u32,
    mask: u32,
    bounds: vec4f,
    detail: vec4f,
}
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var source_pixels: texture_2d<f32>;
@group(0) @binding(2) var previous_pixels: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let points = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(points[index], 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pixel = vec2u(position.xy);
    if params.mode == 3u {
        var raw = params.color;
        if params.mask != 0xffffffffu {
            let previous = vec4u(round(textureLoad(previous_pixels, pixel, 0) * 255.0));
            let packed = (previous.a << 24u) | (previous.r << 16u) | (previous.g << 8u) | previous.b;
            raw = (packed & ~params.mask) | (params.color & params.mask);
        }
        return vec4f(f32((raw >> 16u) & 255u), f32((raw >> 8u) & 255u), f32(raw & 255u), f32(raw >> 24u)) / 255.0;
    }
    var source: vec4f;
    if params.mode >= 4u && params.mode <= 11u {
        if !covers_shape(params.mode, params.mask, position.xy / f32(params.scale), params.bounds, params.detail) {
            discard;
        }
        source = vec4f(unpack_argb(params.color)) / 255.0;
    } else if params.mode == 12u {
        let p = vec2i(pixel / params.scale) - vec2i(params.bounds.xy);
        source = textureLoad(source_pixels, blit_source(p, vec2i(params.bounds.zw), params.mask) + vec2i(params.detail.xy), 0);
    } else if params.mode == 13u {
        let s = i32(params.scale);
        let p = vec2i(pixel) - vec2i(params.bounds.xy) * s;
        let src_pos = blit_source(p, vec2i(params.bounds.zw) * s, params.mask) + vec2i(params.detail.xy) * s;
        source = textureLoad(source_pixels, src_pos, 0);
    } else {
        source = textureLoad(source_pixels, pixel / params.scale, 0);
    }
    if params.mode == 1u {
        return source;
    }
    if params.mode == 2u {
        return vec4f(source.rgb, 1.0);
    }
    let src = vec4u(round(source * 255.0));
    if src.a == 0u {
        discard;
    }
    if src.a == 255u {
        return source;
    }
    let dst = vec4u(round(textureLoad(previous_pixels, pixel, 0) * 255.0));
    return source_over(src, dst);
}
