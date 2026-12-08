// SPDX-License-Identifier: GPL-3.0-only
//! Popular J2ME phone resolution presets and validated custom WxH parsing.

use std::ffi::CStr;

use kilox_host::MAX_PIXELS;

pub(crate) const DEFAULT_DIMENSIONS: (u32, u32) = (240, 320);
pub(crate) const MIN_DIMENSION: u32 = 64;
pub(crate) const MAX_DIMENSION: u32 = 1024;

/// Core Options v2 preset choices for `kilox_resolution` (default first).
pub(crate) const RESOLUTION_CHOICES: &[(&CStr, &CStr)] = &[
    (c"240x320", c"240x320 (QVGA Portrait - Default)"),
    (c"96x65", c"96x65 (Early Nokia)"),
    (c"128x128", c"128x128 (Nokia S40 v1)"),
    (c"128x160", c"128x160 (Nokia S40 v2 / SE)"),
    (c"132x176", c"132x176 (Siemens S65/CX65)"),
    (c"176x208", c"176x208 (Nokia S60 / N-Gage)"),
    (c"176x220", c"176x220 (SE K750i / Motorola)"),
    (c"208x208", c"208x208 (Nokia 6230i)"),
    (c"240x400", c"240x400 (WQVGA Portrait)"),
    (c"240x432", c"240x432 (SE Aino / Yari)"),
    (c"320x240", c"320x240 (QVGA Landscape)"),
    (c"352x416", c"352x416 (Nokia N80 / E60)"),
    (c"360x640", c"360x640 (nHD Portrait / S60v5)"),
    (c"400x240", c"400x240 (WQVGA Landscape)"),
    (c"480x640", c"480x640 (VGA Portrait)"),
    (c"480x800", c"480x800 (WVGA Portrait)"),
    (c"480x854", c"480x854 (FWVGA Portrait)"),
    (c"640x360", c"640x360 (nHD Landscape)"),
    (c"800x480", c"800x480 (WVGA Landscape)"),
    (c"custom", c"Custom (use Custom Width x Height)"),
];

/// Legacy SET_VARIABLES string mirroring `RESOLUTION_CHOICES`.
pub(crate) const LEGACY_RESOLUTION_VALUE: &CStr = c"Resolution (reload content); 240x320|96x65|128x128|128x160|132x176|176x208|176x220|208x208|240x400|240x432|320x240|352x416|360x640|400x240|480x640|480x800|480x854|640x360|800x480|custom";

/// Selectable choices for `kilox_custom_width` (arbitrary 64..=1024 also accepted in `.opt`).
pub(crate) const CUSTOM_WIDTH_CHOICES: &[(&CStr, &CStr)] = &[
    (c"240", c"240 (Default)"),
    (c"64", c"64"),
    (c"96", c"96"),
    (c"101", c"101"),
    (c"120", c"120"),
    (c"128", c"128"),
    (c"130", c"130"),
    (c"132", c"132"),
    (c"160", c"160"),
    (c"176", c"176"),
    (c"208", c"208"),
    (c"220", c"220"),
    (c"256", c"256"),
    (c"320", c"320"),
    (c"352", c"352"),
    (c"360", c"360"),
    (c"400", c"400"),
    (c"416", c"416"),
    (c"480", c"480"),
    (c"540", c"540"),
    (c"640", c"640"),
    (c"720", c"720"),
    (c"800", c"800"),
    (c"854", c"854"),
    (c"960", c"960"),
    (c"1024", c"1024"),
];

pub(crate) const LEGACY_CUSTOM_WIDTH_VALUE: &CStr = c"Custom width (reload content); 240|64|96|101|120|128|130|132|160|176|208|220|256|320|352|360|400|416|480|540|640|720|800|854|960|1024";

/// Selectable choices for `kilox_custom_height` (arbitrary 64..=1024 also accepted in `.opt`).
pub(crate) const CUSTOM_HEIGHT_CHOICES: &[(&CStr, &CStr)] = &[
    (c"320", c"320 (Default)"),
    (c"64", c"64"),
    (c"65", c"65"),
    (c"80", c"80"),
    (c"96", c"96"),
    (c"128", c"128"),
    (c"130", c"130"),
    (c"160", c"160"),
    (c"176", c"176"),
    (c"208", c"208"),
    (c"220", c"220"),
    (c"240", c"240"),
    (c"256", c"256"),
    (c"288", c"288"),
    (c"352", c"352"),
    (c"360", c"360"),
    (c"400", c"400"),
    (c"416", c"416"),
    (c"432", c"432"),
    (c"480", c"480"),
    (c"540", c"540"),
    (c"640", c"640"),
    (c"720", c"720"),
    (c"800", c"800"),
    (c"854", c"854"),
    (c"960", c"960"),
    (c"1024", c"1024"),
];

pub(crate) const LEGACY_CUSTOM_HEIGHT_VALUE: &CStr = c"Custom height (reload content); 320|64|65|80|96|128|130|160|176|208|220|240|256|288|352|360|400|416|432|480|540|640|720|800|854|960|1024";

/// Parses a single axis (`64..=1024`), returning `None` if malformed or out of range.
pub(crate) fn parse_axis(raw: &CStr) -> Option<u32> {
    let text = raw.to_str().ok()?.trim();
    let value: u32 = text.parse().ok()?;
    (MIN_DIMENSION..=MAX_DIMENSION)
        .contains(&value)
        .then_some(value)
}

/// Validates `(width, height)` against both axis bounds and `kilox_host::MAX_PIXELS`.
pub(crate) fn validate_dimensions(width: u32, height: u32) -> Option<(u32, u32)> {
    if !(MIN_DIMENSION..=MAX_DIMENSION).contains(&width)
        || !(MIN_DIMENSION..=MAX_DIMENSION).contains(&height)
    {
        return None;
    }
    let pixels = u64::from(width) * u64::from(height);
    (pixels <= MAX_PIXELS as u64).then_some((width, height))
}

/// Resolves `kilox_resolution` (preset, arbitrary `WxH`, or `custom` using custom W/H).
pub(crate) fn resolve(
    resolution: Option<&CStr>,
    custom_width: Option<u32>,
    custom_height: Option<u32>,
) -> (u32, u32) {
    let Some(raw) = resolution.and_then(|value| value.to_str().ok()) else {
        return DEFAULT_DIMENSIONS;
    };
    let text = raw.trim();
    if text.eq_ignore_ascii_case("custom") {
        let width = custom_width.unwrap_or(DEFAULT_DIMENSIONS.0);
        let height = custom_height.unwrap_or(DEFAULT_DIMENSIONS.1);
        return validate_dimensions(width, height).unwrap_or(DEFAULT_DIMENSIONS);
    }
    parse_wxh(text).unwrap_or(DEFAULT_DIMENSIONS)
}

fn parse_wxh(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.split_once(['x', 'X'])?;
    let width: u32 = w.trim().parse().ok()?;
    let height: u32 = h.trim().parse().ok()?;
    validate_dimensions(width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_advertised_preset_parses_within_surface_bounds() {
        for &(value, _) in RESOLUTION_CHOICES {
            if value == c"custom" {
                continue;
            }
            let dims = parse_wxh(value.to_str().unwrap()).unwrap();
            assert!(u64::from(dims.0) * u64::from(dims.1) <= MAX_PIXELS as u64);
        }
    }

    #[test]
    fn resolves_arbitrary_wxh_custom_pairs_and_rejects_invalid_bounds() {
        assert_eq!(resolve(Some(c"176x208"), None, None), (176, 208));
        assert_eq!(resolve(Some(c"480x800"), None, None), (480, 800));
        // Rare MIDlet resolution directly in kilox_resolution.
        assert_eq!(resolve(Some(c"101x80"), None, None), (101, 80));
        // Custom mode combines kilox_custom_width and kilox_custom_height.
        assert_eq!(resolve(Some(c"custom"), Some(220), Some(176)), (220, 176));
        // Out-of-bounds falls back safely to default.
        assert_eq!(resolve(Some(c"32x32"), None, None), DEFAULT_DIMENSIONS);
        assert_eq!(resolve(Some(c"2048x2048"), None, None), DEFAULT_DIMENSIONS);
        assert_eq!(
            resolve(Some(c"custom"), Some(2000), Some(1000)),
            DEFAULT_DIMENSIONS
        );
        assert_eq!(parse_axis(c"101"), Some(101));
        assert_eq!(parse_axis(c"63"), None);
        assert_eq!(parse_axis(c"1025"), None);
    }
}
