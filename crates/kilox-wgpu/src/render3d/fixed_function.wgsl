// SPDX-License-Identifier: GPL-3.0-only

struct TextureState {
    env_color: vec4f,
    // min filter, mag filter, texture env mode, format channel model
    modes: vec4u,
};
struct State {
    units: array<TextureState, 2>,
    // perspective correction, alpha compare, byte alpha reference, texture mask
    fragment: vec4u,
    fog_color: vec4f,
    // start or density, end, offset factor, offset units
    fog_offset: vec4f,
    // lighting flags, light count, fog mode, primitive class
    options: vec4u,
    global_ambient: vec4f,
    material_ambient: vec4f,
    material_diffuse: vec4f,
    material_specular: vec4f,
    material_emission: vec4f,
    shine_toon: vec4f,
    lights: array<Light, 8>,
};
@group(0) @binding(0) var<uniform> state: State;
@group(1) @binding(0) var image0: texture_2d<f32>;
@group(1) @binding(1) var nearest0: sampler;
@group(1) @binding(2) var linear0: sampler;
@group(2) @binding(0) var image1: texture_2d<f32>;
@group(2) @binding(1) var nearest1: sampler;
@group(2) @binding(2) var linear1: sampler;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(perspective) front: vec4f,
    @location(1) @interpolate(perspective) back: vec4f,
    @location(2) @interpolate(perspective) tex0_depth: vec4f,
    @location(3) @interpolate(perspective) tex1: vec3f,
    @location(4) @interpolate(linear) front_affine: vec4f,
    @location(5) @interpolate(linear) back_affine: vec4f,
    @location(6) @interpolate(linear) tex0_depth_affine: vec4f,
    @location(7) @interpolate(linear) tex1_affine: vec3f,
};

@vertex
fn vs(
    @location(0) clip: vec4f, @location(1) color: vec4f,
    @location(2) tex0_depth: vec4f, @location(3) tex1: vec3f,
    @location(4) eye: vec3f, @location(5) normal: vec3f,
) -> VertexOut {
    let front = light_vertex(eye, normal, color, false);
    var back = front;
    if flag(0u) && flag(1u) {
        back = light_vertex(eye, normal, color, true);
    }
    return VertexOut(clip, front, back, tex0_depth, tex1, front, back, tex0_depth, tex1);
}

fn texel(
    image: texture_2d<f32>, nearest: sampler, filtered: sampler,
    uv: vec2f, level: f32, linear: bool,
) -> vec4f {
    if linear {
        return textureSampleLevel(image, filtered, uv, level);
    }
    return textureSampleLevel(image, nearest, uv, level);
}

fn texture_color(
    image: texture_2d<f32>, nearest: sampler, filtered: sampler, unit: TextureState, uv: vec2f, lod: f32,
) -> vec4f {
    let min_filter = unit.modes.x;
    let linear_mag = unit.modes.y == 1u;
    let crossover = select(0.0, 0.5, linear_mag && (min_filter == 2u || min_filter == 4u));
    if lod <= crossover {
        return texel(image, nearest, filtered, uv, 0.0, linear_mag);
    }
    let level = min(lod, f32(textureNumLevels(image) - 1u));
    let linear = min_filter == 1u || min_filter == 3u || min_filter == 5u;
    if min_filter < 2u {
        return texel(image, nearest, filtered, uv, 0.0, linear);
    }
    if min_filter < 4u {
        return texel(image, nearest, filtered, uv, ceil(level - 0.5), linear);
    }
    return mix(texel(image, nearest, filtered, uv, floor(level), linear), texel(image, nearest, filtered, uv, ceil(level), linear), fract(level));
}

fn combine(unit: TextureState, previous: vec4f, tex: vec4f) -> vec4f {
    let model = unit.modes.w;
    let mode = unit.modes.z;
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
            return vec4f(mix(previous.rgb, unit.env_color.rgb, tex.rgb), alpha);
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

fn texture_stage(
    image: texture_2d<f32>, nearest: sampler, filtered: sampler, unit: TextureState,
    color: vec4f, stq: vec3f, inverse_w: f32,
) -> vec4f {
    let numerators = stq * inverse_w;
    // (s/w,t/w,q/w) is affine in framebuffer space. Differentiate its
    // quotient to evaluate the OpenGL ES footprint at this fragment.
    let dx = dpdx(numerators);
    let dy = dpdy(numerators);
    var uv = stq.xy;
    var lod = 0.0;
    if numerators.z != 0.0 && abs(numerators.z) <= 3.402823e38 {
        uv = numerators.xy / numerators.z;
        if state.options.w != 2u {
            let du = (dx.xy - uv * dx.z) / numerators.z;
            let dv = (dy.xy - uv * dy.z) / numerators.z;
            let size = vec2f(textureDimensions(image));
            let gradients = vec2f(length(du * size), length(dv * size));
            let footprint = select(max(gradients.x, gradients.y), length(gradients), state.options.w == 1u);
            lod = log2(max(footprint, 1e-30));
        }
    }
    uv = select(vec2f(0.0), uv, abs(uv) <= vec2f(3.402823e38));
    return combine(unit, color, texture_color(image, nearest, filtered, unit, uv, lod));
}

fn fog_color(color: vec4f, eye_depth: f32) -> vec4f {
    let distance = abs(eye_depth);
    let start = state.fog_offset.x;
    let end = state.fog_offset.y;
    var factor = 1.0;
    switch state.options.z {
        case 1u: {
            factor = select(1.0, 0.0, distance >= end);
            if start != end {
                factor = clamp((end - distance) / (end - start), 0.0, 1.0);
            }
        }
        case 2u: { factor = exp(-start * distance); }
        case 3u: {
            let scaled = start * distance;
            factor = exp(-scaled * scaled);
        }
        default: { return color; }
    }
    return vec4f(mix(state.fog_color.rgb, color.rgb, factor), color.a);
}

fn fragment(input: VertexOut, front_facing: bool) -> vec4f {
    let perspective = state.fragment.x != 0u;
    let front = front_facing || state.options.w != 0u;
    var color = select(
        select(input.back_affine, input.front_affine, front),
        select(input.back, input.front, front),
        perspective,
    );
    let coords0 = select(input.tex0_depth_affine, input.tex0_depth, perspective);
    let inverse_w = select(1.0, input.position.w, perspective);
    if (state.fragment.w & 1u) != 0u {
        color = texture_stage(image0, nearest0, linear0, state.units[0], color, coords0.xyz, inverse_w);
    }
    if (state.fragment.w & 2u) != 0u {
        let coords1 = select(input.tex1_affine, input.tex1, perspective);
        color = texture_stage(image1, nearest1, linear1, state.units[1], color, coords1, inverse_w);
    }
    color = fog_color(color, coords0.w);
    if !compare(u32(floor(clamp(color.a, 0.0, 1.0) * 255.0 + 0.5)), state.fragment.z) {
        discard;
    }
    return color;
}

@fragment
fn fs(input: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    return fragment(input, front);
}

struct DepthFragment {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_offset(input: VertexOut, @builtin(front_facing) front: bool) -> DepthFragment {
    // The guest's logical depth increment is shared with the software renderer.
    // A uniform offset avoids baking arbitrary factors into pipeline keys.
    let slope = max(abs(dpdx(input.position.z)), abs(dpdy(input.position.z)));
    let offset = state.fog_offset.z * slope + state.fog_offset.w / 65535.0;
    return DepthFragment(fragment(input, front), clamp(input.position.z + offset, 0.0, 1.0));
}
