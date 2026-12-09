// SPDX-License-Identifier: GPL-3.0-only
/// Evaluates local 4x4 column-major bone transforms for `(action, frame_fixed_16_16)`
/// from a decoded `ActionTable` `int[]` buffer.
pub fn evaluate_action_bones(
    table: &[i32],
    action: usize,
    frame_fixed: i32,
) -> Option<Vec<[f32; 16]>> {
    evaluate_action_posture(table, action, frame_fixed).map(|(bones, _)| bones)
}

/// Evaluates local 4x4 column-major bone transforms and optional MTRA v5 dynamic-polygon
/// visibility mask for `(action, frame_fixed_16_16)` from a decoded `ActionTable` `int[]` buffer.
pub fn evaluate_action_posture(
    table: &[i32],
    action: usize,
    frame_fixed: i32,
) -> Option<(Vec<[f32; 16]>, Option<u32>)> {
    let num_actions = usize::try_from(*table.first()?).ok()?;
    let num_bones = usize::try_from(*table.get(1)?).ok()?;
    if action >= num_actions || num_bones == 0 {
        return None;
    }
    let num_frames = usize::try_from(*table.get(2 + action)?).ok()?;
    let base = usize::try_from(*table.get(2 + num_actions + action)?).ok()?;
    if num_frames == 0 {
        return None;
    }

    let clamped = frame_fixed.max(0) as u32;
    let f0 = ((clamped >> 16) as usize).min(num_frames - 1);
    let f1 = (f0 + 1).min(num_frames - 1);
    let t = (clamped & 0xffff) as f32 / 65536.0;

    let mut mats = Vec::with_capacity(num_bones);
    for bone in 0..num_bones {
        let off0 = base + (f0 * num_bones + bone) * 12;
        let off1 = base + (f1 * num_bones + bone) * 12;
        let m0 = table.get(off0..off0 + 12)?;
        let m1 = table.get(off1..off1 + 12)?;
        let mut mat = [0.0f32; 16];
        mat[15] = 1.0;
        for row in 0..3 {
            for col in 0..4 {
                let idx = row * 4 + col;
                let v0 = m0[idx] as f32;
                let v1 = m1[idx] as f32;
                let v = if f0 == f1 { v0 } else { v0 + (v1 - v0) * t };
                mat[col * 4 + row] = if col == 3 { v } else { v / 4096.0 };
            }
        }
        mats.push(mat);
    }

    let bone_words = num_frames.checked_mul(num_bones)?.checked_mul(12)?;
    let bone_end = base.checked_add(bone_words)?;
    let action_end = if action + 1 < num_actions {
        usize::try_from(*table.get(2 + num_actions + action + 1)?).ok()?
    } else {
        table.len()
    };
    let dyn_mask = if action_end == bone_end.checked_add(num_frames)? {
        table.get(bone_end + f0).map(|&w| w as u32)
    } else {
        None
    };

    Some((mats, dyn_mask))
}

/// Composes a TRA4/MTRA v5 bone transform in HI Corp spec order: `Scale -> Roll(Z) -> Rotate(aim) -> Translate`.
pub(super) fn compose_tra4_matrix(
    t: [f32; 3],
    s: [f32; 3],
    rot: [f32; 3],
    roll_q12: f32,
) -> [i32; 12] {
    let rlen = (rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2]).sqrt();
    let [zx, zy, zz] = if rlen > 1e-6 {
        [rot[0] / rlen, rot[1] / rlen, rot[2] / rlen]
    } else {
        [0.0, 0.0, 1.0]
    };
    let horiz = (zx * zx + zz * zz).sqrt();
    let (ax, ay) = if horiz > 1e-6 {
        let x = [zz / horiz, 0.0, -zx / horiz];
        let y = [-zx * zy / horiz, horiz, -zz * zy / horiz];
        (x, y)
    } else {
        let sign = if zy >= 0.0 { 1.0 } else { -1.0 };
        ([1.0, 0.0, 0.0], [0.0, 0.0, -sign])
    };

    let angle = roll_q12 * (std::f32::consts::TAU / 4096.0);
    let (sin_r, cos_r) = angle.sin_cos();
    let rx = [
        ax[0] * cos_r + ay[0] * sin_r,
        ax[1] * cos_r + ay[1] * sin_r,
        ax[2] * cos_r + ay[2] * sin_r,
    ];
    let ry = [
        -ax[0] * sin_r + ay[0] * cos_r,
        -ax[1] * sin_r + ay[1] * cos_r,
        -ax[2] * sin_r + ay[2] * cos_r,
    ];

    let sx = s[0];
    let sy = s[1];
    let sz = s[2];
    let q = |v: f32| v.round().clamp(-32768.0, 32767.0) as i32;
    [
        q(rx[0] * sx),
        q(ry[0] * sy),
        q(zx * sz),
        q(t[0]),
        q(rx[1] * sx),
        q(ry[1] * sy),
        q(zy * sz),
        q(t[1]),
        q(rx[2] * sx),
        q(ry[2] * sy),
        q(zz * sz),
        q(t[2]),
    ]
}

pub(super) fn skip_key_stream(data: &[i8], cursor: &mut usize, entry_bytes: usize) -> Option<()> {
    let count = read_u16(data, cursor)?;
    let bytes = count.checked_mul(entry_bytes)?;
    *cursor = cursor.checked_add(bytes)?;
    Some(())
}

pub(super) fn read_vec3_keys(data: &[i8], cursor: &mut usize) -> Option<Vec<(usize, [i32; 3])>> {
    let count = read_u16(data, cursor)?;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        let frame = read_u16(data, cursor)?;
        let vec = read_vec3(data, cursor)?;
        keys.push((frame, vec));
    }
    keys.sort_by_key(|&(f, _)| f);
    Some(keys)
}

pub(super) fn read_scalar_keys(data: &[i8], cursor: &mut usize) -> Option<Vec<(usize, i32)>> {
    let count = read_u16(data, cursor)?;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        let frame = read_u16(data, cursor)?;
        let val = read_i16(data, cursor)?;
        keys.push((frame, val));
    }
    keys.sort_by_key(|&(f, _)| f);
    Some(keys)
}

pub(super) fn sample_vec3(keys: &[(usize, [i32; 3])], frame: usize, default: [f32; 3]) -> [f32; 3] {
    if keys.is_empty() {
        return default;
    }
    if keys.len() == 1 || frame <= keys[0].0 {
        return keys[0].1.map(|v| v as f32);
    }
    let last = keys.len() - 1;
    if frame >= keys[last].0 {
        return keys[last].1.map(|v| v as f32);
    }
    for pair in keys.windows(2) {
        let (f0, v0) = pair[0];
        let (f1, v1) = pair[1];
        if frame >= f0 && frame <= f1 {
            if f1 == f0 {
                return v0.map(|v| v as f32);
            }
            let alpha = (frame - f0) as f32 / (f1 - f0) as f32;
            return std::array::from_fn(|i| v0[i] as f32 + (v1[i] - v0[i]) as f32 * alpha);
        }
    }
    keys[last].1.map(|v| v as f32)
}

pub(super) fn sample_scalar(keys: &[(usize, i32)], frame: usize, default: f32) -> f32 {
    if keys.is_empty() {
        return default;
    }
    if keys.len() == 1 || frame <= keys[0].0 {
        return keys[0].1 as f32;
    }
    let last = keys.len() - 1;
    if frame >= keys[last].0 {
        return keys[last].1 as f32;
    }
    for pair in keys.windows(2) {
        let (f0, v0) = pair[0];
        let (f1, v1) = pair[1];
        if frame >= f0 && frame <= f1 {
            if f1 == f0 {
                return v0 as f32;
            }
            let alpha = (frame - f0) as f32 / (f1 - f0) as f32;
            return v0 as f32 + (v1 - v0) as f32 * alpha;
        }
    }
    keys[last].1 as f32
}

pub(super) fn sample_step_u32(keys: &[(usize, u32)], frame: usize) -> u32 {
    if keys.is_empty() {
        return 0;
    }
    let mut selected = keys[0].1;
    for &(f, mask) in keys {
        if f <= frame {
            selected = mask;
        } else {
            break;
        }
    }
    selected
}

pub(super) fn write_bone_mat(
    out: &mut [i32],
    action_start: usize,
    num_bones: usize,
    frame: usize,
    bone: usize,
    mat: &[i32; 12],
) {
    let dst = action_start + (frame * num_bones + bone) * 12;
    out[dst..dst + 12].copy_from_slice(mat);
}

pub(super) fn sample_keyframes(keys: &[(usize, [i32; 12])], frame: usize) -> [i32; 12] {
    if keys.len() == 1 || frame <= keys[0].0 {
        return keys[0].1;
    }
    let last = keys.len() - 1;
    if frame >= keys[last].0 {
        return keys[last].1;
    }
    for pair in keys.windows(2) {
        let (f0, m0) = pair[0];
        let (f1, m1) = pair[1];
        if frame >= f0 && frame <= f1 {
            if f1 == f0 {
                return m0;
            }
            let num = (frame - f0) as i64;
            let den = (f1 - f0) as i64;
            return std::array::from_fn(|i| {
                let a = i64::from(m0[i]);
                let b = i64::from(m1[i]);
                (a + (b - a) * num / den) as i32
            });
        }
    }
    keys[last].1
}

pub(super) fn read_u8(data: &[i8], cursor: &mut usize) -> Option<u8> {
    let byte = *data.get(*cursor)? as u8;
    *cursor += 1;
    Some(byte)
}

pub(super) fn read_u16(data: &[i8], cursor: &mut usize) -> Option<usize> {
    let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
    *cursor += 2;
    Some(usize::from(u16::from_le_bytes([lo as u8, hi as u8])))
}

pub(super) fn read_i16(data: &[i8], cursor: &mut usize) -> Option<i32> {
    let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
    *cursor += 2;
    Some(i32::from(i16::from_le_bytes([lo as u8, hi as u8])))
}

pub(super) fn read_u32(data: &[i8], cursor: &mut usize) -> Option<u32> {
    let &[b0, b1, b2, b3] = data.get(*cursor..*cursor + 4)?.first_chunk()?;
    *cursor += 4;
    Some(u32::from_le_bytes([b0 as u8, b1 as u8, b2 as u8, b3 as u8]))
}

pub(super) fn read_vec3(data: &[i8], cursor: &mut usize) -> Option<[i32; 3]> {
    Some([
        read_i16(data, cursor)?,
        read_i16(data, cursor)?,
        read_i16(data, cursor)?,
    ])
}

pub(super) fn read_mat3x4(data: &[i8], cursor: &mut usize) -> Option<[i32; 12]> {
    let mut mat = [0i32; 12];
    for slot in &mut mat {
        let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
        *cursor += 2;
        *slot = i32::from(i16::from_le_bytes([lo as u8, hi as u8]));
    }
    Some(mat)
}
