// SPDX-License-Identifier: GPL-3.0-only
//! M3G light state as carried by the native draw packet.

use kilox_host::{Light3d, LightKind};

pub(super) fn decode_light(mode: i32, f: impl Fn(usize) -> f32) -> Light3d {
    let rgb = [f(9), f(10), f(11), 1.0];
    let kind = match mode {
        128 => LightKind::Ambient,
        130 => LightKind::Point,
        131 => LightKind::Spot,
        _ => LightKind::Directional,
    };
    Light3d {
        kind,
        position: [f(0), f(1), f(2), f(3)],
        spot_direction: [f(4), f(5), f(6)],
        spot_exponent: f(7),
        // M3G's spot parameters do not apply to its directional lights.
        // The shared contract can carry a GLES directional spotlight.
        spot_cutoff_deg: if kind == LightKind::Spot { f(8) } else { 180.0 },
        ambient: if kind == LightKind::Ambient {
            rgb
        } else {
            [0.0, 0.0, 0.0, 1.0]
        },
        diffuse: if kind == LightKind::Ambient {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            rgb
        },
        specular: if kind == LightKind::Ambient {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            rgb
        },
        attenuation: [f(13), f(14), f(15)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_cone_is_only_enabled_for_m3g_spot_lights() {
        let mut fields = [0.0; 20];
        fields[7] = 32.0;
        fields[8] = 25.0;
        let value = |i| fields[i];
        for (mode, kind) in [
            (128, LightKind::Ambient),
            (129, LightKind::Directional),
            (130, LightKind::Point),
        ] {
            let light = decode_light(mode, value);
            assert_eq!(light.kind, kind);
            assert_eq!(light.spot_cutoff_deg, 180.0);
        }
        let light = decode_light(131, value);
        assert_eq!(light.kind, LightKind::Spot);
        assert_eq!(light.spot_cutoff_deg, 25.0);
        assert_eq!(light.spot_exponent, 32.0);
    }
}
