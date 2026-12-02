// SPDX-License-Identifier: GPL-3.0-only

struct Params {
    rgba: vec4f,
    viewport: vec4f,
    crop: vec4f,
    options: vec4f,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var image: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let vertices = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(vertices[index], 0.0, 1.0);
}

@fragment
fn color() -> @location(0) vec4f {
    return params.rgba;
}

struct ClearOut {
    @location(0) rgba: vec4f,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn color_depth() -> ClearOut {
    return ClearOut(params.rgba, params.options.x);
}

@fragment
fn depth_seed(@builtin(position) position: vec4f) -> ClearOut {
    return ClearOut(vec4f(0.0), textureLoad(image, vec2i(position.xy) / i32(params.options.w), 0).r);
}

@fragment
fn background(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let dims = vec2i(textureDimensions(image));
    let relative = (floor(position.xy / params.options.w) - params.viewport.xy) / params.viewport.zw;
    // Resolve crop and border per axis in top-left pixel coordinates.
    let pos = vec2i(params.crop.xy + floor(relative * params.crop.zw));
    let wrap = params.options.yz != vec2f(0.0);
    if any((!wrap) & ((pos < vec2i(0)) | (pos >= dims))) {
        discard;
    }
    return textureLoad(image, ((pos % dims) + dims) % dims, 0);
}
