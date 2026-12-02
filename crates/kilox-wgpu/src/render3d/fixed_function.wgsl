// SPDX-License-Identifier: GPL-3.0-only

struct State {
    env_color: vec4f,
    // min filter, mag filter, texture env mode, format channel model
    texture: vec4u,
    // perspective correction, alpha compare, byte alpha reference, texture enabled
    fragment: vec4u,
    padding: vec4u,
};
@group(0) @binding(0) var<uniform> state: State;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var nearest_sampler: sampler;
@group(1) @binding(2) var linear_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(perspective) color: vec4f,
    @location(1) @interpolate(perspective) stq: vec3f,
    @location(2) @interpolate(linear) affine_color: vec4f,
    @location(3) @interpolate(linear) affine_stq: vec3f,
};

@vertex
fn vs(@location(0) clip: vec4f, @location(1) color: vec4f, @location(2) stq: vec3f) -> VertexOut {
    return VertexOut(clip, color, stq, color, stq);
}

fn texel(uv: vec2f, level: f32, linear: bool) -> vec4f {
    if linear {
        return textureSampleLevel(image, linear_sampler, uv, level);
    }
    return textureSampleLevel(image, nearest_sampler, uv, level);
}

fn texture_color(uv: vec2f, lod: f32) -> vec4f {
    let min_filter = state.texture.x;
    let linear_mag = state.texture.y == 1u;
    let crossover = select(0.0, 0.5, linear_mag && (min_filter == 2u || min_filter == 4u));
    if lod <= crossover {
        return texel(uv, 0.0, linear_mag);
    }
    let level = min(lod, f32(textureNumLevels(image) - 1u));
    let linear = min_filter == 1u || min_filter == 3u || min_filter == 5u;
    if min_filter < 2u {
        return texel(uv, 0.0, linear);
    }
    if min_filter < 4u {
        return texel(uv, ceil(level - 0.5), linear);
    }
    return mix(texel(uv, floor(level), linear), texel(uv, ceil(level), linear), fract(level));
}

fn combine(previous: vec4f, tex: vec4f) -> vec4f {
    let model = state.texture.w;
    let mode = state.texture.z;
    let alpha = select(previous.a * tex.a, previous.a, model == 0u);
    if model == 2u {
        if mode == 1u { return previous; }
        return vec4f(previous.rgb, select(alpha, tex.a, mode == 3u));
    }
    switch mode {
        case 1u: {
            return vec4f(mix(previous.rgb, tex.rgb, tex.a), previous.a);
        }
        case 2u: {
            return vec4f(mix(previous.rgb, state.env_color.rgb, tex.rgb), alpha);
        }
        case 3u: {
            return vec4f(tex.rgb, select(tex.a, previous.a, model == 0u));
        }
        case 4u: {
            return vec4f(min(previous.rgb + tex.rgb, vec3f(1.0)), alpha);
        }
        default: { return vec4f(previous.rgb * tex.rgb, alpha); }
    }
}

fn compare(incoming: u32, reference: u32) -> bool {
    switch state.fragment.y {
        case 0u: { return false; }
        case 1u: { return incoming < reference; }
        case 2u: { return incoming == reference; }
        case 3u: { return incoming <= reference; }
        case 4u: { return incoming > reference; }
        case 5u: { return incoming != reference; }
        case 6u: { return incoming >= reference; }
        default: { return true; }
    }
}

@fragment
fn fs(input: VertexOut) -> @location(0) vec4f {
    let perspective = state.fragment.x != 0u;
    var color = select(input.affine_color, input.color, perspective);
    if state.fragment.w != 0u {
        let stq = select(input.affine_stq, input.stq, perspective);
        // (s/w,t/w,q/w) is affine in framebuffer space. Differentiate its
        // quotient to evaluate the ES footprint at this fragment.
        let numerators = select(stq, stq * input.position.w, perspective);
        let dx = dpdx(numerators);
        let dy = dpdy(numerators);
        var uv = stq.xy;
        var lod = -100.0;
        if numerators.z != 0.0 && abs(numerators.z) <= 3.402823e38 {
            uv = numerators.xy / numerators.z;
            let du = (dx.xy - uv * dx.z) / numerators.z;
            let dv = (dy.xy - uv * dy.z) / numerators.z;
            let size = vec2f(textureDimensions(image));
            let footprint = max(length(du * size), length(dv * size));
            lod = log2(max(footprint, 1e-30));
        }
        uv = select(vec2f(0.0), uv, abs(uv) <= vec2f(3.402823e38));
        color = combine(color, texture_color(uv, lod));
    }
    if !compare(u32(floor(clamp(color.a, 0.0, 1.0) * 255.0 + 0.5)), state.fragment.z) {
        discard;
    }
    return color;
}
