// SPDX-License-Identifier: MPL-2.0
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn convert(pixels: &[u32], out: &mut Vec<u8>) -> bool {
    let Some(len) = pixels.len().checked_mul(4) else {
        return false;
    };
    if len > 4194304 {
        return false;
    }
    out.clear();
    if out.try_reserve(len).is_err() {
        return false;
    }
    for pixel in pixels {
        let [a, r, g, b] = pixel.to_be_bytes();
        out.extend_from_slice(&[r, g, b, a]);
    }
    true
}

#[cfg(test)]
#[test]
fn rgba_preserves_alpha_and_reuses_storage() {
    let mut bytes = Vec::new();
    assert!(convert(&[0xffff0000, 0x800000ff, 0x0100ff00], &mut bytes));
    assert_eq!(bytes, [255, 0, 0, 255, 0, 0, 255, 128, 0, 255, 0, 1]);
    let ptr = bytes.as_ptr();
    assert!(convert(&[0], &mut bytes));
    assert_eq!(ptr, bytes.as_ptr());
    assert_eq!(bytes, [0; 4]);
}
