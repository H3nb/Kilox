// SPDX-License-Identifier: GPL-3.0-only

struct Light {
    position_kind: vec4f,
    ambient: vec4f,
    diffuse: vec4f,
    specular: vec4f,
    spot_direction_cutoff: vec4f,
    attenuation_exponent: vec4f,
};

fn normalized(v: vec3f) -> vec3f {
    let squared = dot(v, v);
    if squared > 1e-24 && squared <= 3.402823e38 {
        return v * inverseSqrt(squared);
    }
    return vec3f(0.0);
}

fn flag(bit: u32) -> bool {
    return (state.options.x & (1u << bit)) != 0u;
}

fn light_vertex(eye: vec3f, eye_normal: vec3f, color: vec4f, back: bool) -> vec4f {
    if !flag(0u) {
        return color;
    }
    var normal = eye_normal;
    if flag(3u) {
        normal = normalized(normal);
    }
    normal = select(normal, -normal, back);
    let ambient = select(state.material_ambient, color, flag(4u));
    let diffuse = select(state.material_diffuse, color, flag(4u));
    let count = state.options.y;
    if flag(5u) {
        // Micro3D intensity selects one of two gains on the diffuse color.
        var intensity = state.global_ambient.r;
        for (var i = 0u; i < count; i += 1u) {
            let light = state.lights[i];
            if light.position_kind.w == 0.0 {
                intensity += light.ambient.r;
            } else if light.position_kind.w == 1.0 {
                intensity += light.diffuse.r * max(0.0, dot(normal, normalized(light.position_kind.xyz)));
            }
        }
        let gain = select(state.shine_toon.w, state.shine_toon.z, clamp(intensity, 0.0, 1.0) >= state.shine_toon.y);
        return clamp(vec4f(diffuse.rgb * gain, diffuse.a), vec4f(0.0), vec4f(1.0));
    }

    var rgb = state.material_emission.rgb + state.global_ambient.rgb * ambient.rgb;
    var viewer = vec3f(0.0, 0.0, 1.0);
    if flag(2u) {
        viewer = normalized(-eye);
    }
    for (var i = 0u; i < count; i += 1u) {
        let light = state.lights[i];
        let kind = light.position_kind.w;
        if kind == 0.0 {
            rgb += ambient.rgb * light.ambient.rgb;
            continue;
        }
        var direction = normalized(light.position_kind.xyz);
        var attenuation = 1.0;
        if kind >= 2.0 {
            let delta = light.position_kind.xyz - eye;
            let distance = length(delta);
            direction = vec3f(0.0, 0.0, 1.0);
            if distance > 1e-12 {
                direction = delta / distance;
            }
            let coef = light.attenuation_exponent.xyz;
            let denom = coef.x + coef.y * distance + coef.z * distance * distance;
            if denom > 1e-12 {
                attenuation = 1.0 / denom;
            }
        }
        if kind != 2.0 && light.spot_direction_cutoff.w >= 0.0 {
            let cosine = dot(-direction, normalized(light.spot_direction_cutoff.xyz));
            if cosine < light.spot_direction_cutoff.w {
                continue;
            }
            if light.attenuation_exponent.w > 0.0 {
                attenuation *= pow(max(0.0, cosine), light.attenuation_exponent.w);
            }
        }
        let cosine = max(0.0, dot(normal, direction));
        var specular = 0.0;
        if cosine > 0.0 && any(state.material_specular.rgb > vec3f(0.0)) {
            let half_cosine = max(0.0, dot(normal, normalized(direction + viewer)));
            specular = 1.0;
            if state.shine_toon.x > 0.0 {
                specular = pow(half_cosine, state.shine_toon.x);
            }
        }
        rgb += attenuation * (ambient.rgb * light.ambient.rgb
            + cosine * diffuse.rgb * light.diffuse.rgb
            + specular * state.material_specular.rgb * light.specular.rgb);
    }
    return clamp(vec4f(rgb, diffuse.a), vec4f(0.0), vec4f(1.0));
}
