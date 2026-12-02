// SPDX-License-Identifier: GPL-3.0-only
//! Serializes the fixed-function state into WGSL's uniform layout.

use kilox_host::{
    CompareFunc, FilterMode, FogMode, LightKind, PipelineState3d, ShadingMode, TexEnvMode,
    MAX_LIGHTS, MAX_TEX_UNITS,
};

const LIGHT_WORDS: usize = 24;
const HEADER_WORDS: usize = 56;
pub(super) const UNIFORM_SIZE: usize = (HEADER_WORDS + LIGHT_WORDS * MAX_LIGHTS) * 4;

pub(super) fn encode(
    state: &PipelineState3d,
    models: [u32; MAX_TEX_UNITS],
    topology: wgpu::PrimitiveTopology,
    scale: u32,
) -> [u8; UNIFORM_SIZE] {
    let mut bytes = [0; UNIFORM_SIZE];
    let mut store = |word: usize, values: [u32; 4]| {
        for (dst, value) in bytes.as_chunks_mut::<4>().0[word..word + 4]
            .iter_mut()
            .zip(values)
        {
            *dst = value.to_le_bytes();
        }
    };
    let mut texture_mask = 0;
    for (i, (unit, model)) in state.textures.iter().zip(models).enumerate() {
        if let Some(unit) = unit {
            texture_mask |= 1 << i;
            store(i * 8, unit.env_color.map(f32::to_bits));
            store(
                i * 8 + 4,
                [
                    filter(unit.min_filter),
                    filter(unit.mag_filter),
                    env(unit.env_mode),
                    model,
                ],
            );
        }
    }
    let (compare, reference) = state.alpha_test.unwrap_or((CompareFunc::Always, 0.0));
    store(
        16,
        [
            u32::from(state.perspective_correction),
            compare_code(compare),
            (reference.clamp(0.0, 1.0) * 255.0).round() as u32,
            texture_mask,
        ],
    );
    let (fog_mode, a, b) = if let Some(fog) = state.fog {
        store(20, fog.color.map(f32::to_bits));
        match fog.mode {
            FogMode::Linear { start, end } => (1, start, end),
            FogMode::Exp { density } => (2, density.max(0.0), 0.0),
            FogMode::Exp2 { density } => (3, density.max(0.0), 0.0),
            _ => (0, 0.0, 0.0),
        }
    } else {
        (0, 0.0, 0.0)
    };
    store(
        24,
        [
            a,
            b,
            state.polygon_offset_factor * scale as f32,
            state.polygon_offset_units,
        ]
        .map(f32::to_bits),
    );
    let (toon, threshold, high, low) = match state.shading {
        ShadingMode::Toon {
            threshold,
            high,
            low,
        } => (true, threshold, high, low),
        _ => (false, 0.0, 0.0, 0.0),
    };
    let light_flags = u32::from(state.lighting_enabled)
        | (u32::from(
            state.two_sided_lighting && topology == wgpu::PrimitiveTopology::TriangleList,
        ) << 1)
        | (u32::from(state.local_viewer) << 2)
        | (u32::from(state.normalize_normals) << 3)
        | (u32::from(state.color_material) << 4)
        | (u32::from(toon) << 5);
    let light_count = usize::from(state.light_count).min(MAX_LIGHTS);
    let primitive = match topology {
        wgpu::PrimitiveTopology::PointList => 2,
        wgpu::PrimitiveTopology::LineList => 1,
        _ => 0,
    };
    store(28, [light_flags, light_count as u32, fog_mode, primitive]);
    if state.lighting_enabled {
        store(32, state.global_ambient.map(f32::to_bits));
        store(36, state.material.ambient.map(f32::to_bits));
        store(40, state.material.diffuse.map(f32::to_bits));
        store(44, state.material.specular.map(f32::to_bits));
        store(48, state.material.emissive.map(f32::to_bits));
        store(
            52,
            [state.material.shininess, threshold, high, low].map(f32::to_bits),
        );
        for (i, light) in state.lights[..light_count].iter().enumerate() {
            let offset = HEADER_WORDS + i * LIGHT_WORDS;
            let kind = match light.kind {
                LightKind::Ambient => 0.0,
                LightKind::Directional => 1.0,
                LightKind::Point => 2.0,
                LightKind::Spot => 3.0,
            };
            let [mut x, mut y, mut z, w] = light.position;
            if matches!(light.kind, LightKind::Point | LightKind::Spot) && w != 0.0 {
                [x, y, z] = [x / w, y / w, z / w];
            }
            store(offset, [x, y, z, kind].map(f32::to_bits));
            store(offset + 4, light.ambient.map(f32::to_bits));
            store(offset + 8, light.diffuse.map(f32::to_bits));
            store(offset + 12, light.specular.map(f32::to_bits));
            let [x, y, z] = light.spot_direction;
            let cutoff = if light.spot_cutoff_deg < 180.0 {
                light
                    .spot_cutoff_deg
                    .clamp(0.0, 90.0)
                    .to_radians()
                    .cos()
                    .max(0.0)
            } else {
                -1.0
            };
            store(offset + 16, [x, y, z, cutoff].map(f32::to_bits));
            let [constant, linear, quadratic] = light.attenuation;
            store(
                offset + 20,
                [constant, linear, quadratic, light.spot_exponent].map(f32::to_bits),
            );
        }
    }
    bytes
}

fn env(value: TexEnvMode) -> u32 {
    match value {
        TexEnvMode::Modulate => 0,
        TexEnvMode::Decal => 1,
        TexEnvMode::Blend => 2,
        TexEnvMode::Replace => 3,
        TexEnvMode::Add => 4,
    }
}

fn filter(value: FilterMode) -> u32 {
    match value {
        FilterMode::Nearest => 0,
        FilterMode::Linear => 1,
        FilterMode::NearestMipmapNearest => 2,
        FilterMode::LinearMipmapNearest => 3,
        FilterMode::NearestMipmapLinear => 4,
        FilterMode::LinearMipmapLinear => 5,
    }
}

fn compare_code(value: CompareFunc) -> u32 {
    match value {
        CompareFunc::Never => 0,
        CompareFunc::Less => 1,
        CompareFunc::Equal => 2,
        CompareFunc::Lequal => 3,
        CompareFunc::Greater => 4,
        CompareFunc::Notequal => 5,
        CompareFunc::Gequal => 6,
        CompareFunc::Always => 7,
    }
}
