// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MTRA (`ActionTable`) binary parser and posture evaluator.

const IDENTITY_3X4: [i32; 12] = [
    4096, 0, 0, 0, //
    0, 4096, 0, 0, //
    0, 0, 4096, 0, //
];

/// Parsed MTRA (`ActionTable`) header and bounded track stream.
pub struct Mtra<'a> {
    num_actions: usize,
    num_bones: usize,
    frames_per_action: Vec<usize>,
    total_frame_bones: usize,
    body: &'a [i8],
}

impl<'a> Mtra<'a> {
    /// Parses and validates an MTRA binary buffer (`magic == "MT"`, `version` in `2..=5`).
    pub fn parse(data: &'a [i8]) -> Option<Self> {
        let &[77, 84, ver_lo, ver_hi, act_lo, act_hi, bone_lo, bone_hi] =
            data.first_chunk::<8>()?
        else {
            return None;
        };
        let version = u16::from_le_bytes([ver_lo as u8, ver_hi as u8]);
        if !(2..=5).contains(&version) {
            return None;
        }
        let num_actions = usize::from(u16::from_le_bytes([act_lo as u8, act_hi as u8]));
        let num_bones = usize::from(u16::from_le_bytes([bone_lo as u8, bone_hi as u8]));
        if num_actions == 0 || num_bones == 0 {
            return None;
        }

        // First scan validates all action/bone tracks and counts total decoded words.
        let mut cursor = 8usize;
        let mut frames_per_action = Vec::with_capacity(num_actions);
        let mut total_frame_bones = 0usize;
        for _ in 0..num_actions {
            let num_frames = read_u16(data, &mut cursor)?;
            if num_frames == 0 {
                return None;
            }
            frames_per_action.push(num_frames);
            total_frame_bones =
                total_frame_bones.checked_add(num_frames.checked_mul(num_bones)?)?;
            for _ in 0..num_bones {
                let track_type = read_u8(data, &mut cursor)?;
                match track_type {
                    0 => {} // Identity
                    1 => {
                        cursor = cursor.checked_add(24)?; // Constant 3x4 i16 matrix
                    }
                    2 => {
                        let bytes = num_frames.checked_mul(24)?;
                        cursor = cursor.checked_add(bytes)?;
                    }
                    3 => {
                        let key_count = read_u16(data, &mut cursor)?;
                        if key_count == 0 {
                            return None;
                        }
                        let bytes = key_count.checked_mul(26)?; // u16 frame + 12*i16 matrix
                        cursor = cursor.checked_add(bytes)?;
                    }
                    _ => return None,
                }
                if cursor > data.len() {
                    return None;
                }
            }
        }
        Some(Self {
            num_actions,
            num_bones,
            frames_per_action,
            total_frame_bones,
            body: data.get(8..cursor)?,
        })
    }

    /// Exact `int[]` length produced by [`Self::decode`], for VM heap pre-flight checks.
    pub fn decoded_words(&self) -> usize {
        2 + self.num_actions * 2 + self.total_frame_bones * 12
    }

    /// Decodes all actions and bone tracks into a flat `Vec<i32>` stored in `ActionTable`.
    ///
    /// Layout:
    /// - `[0]`: `num_actions`
    /// - `[1]`: `num_bones`
    /// - `[2 .. 2 + num_actions]`: `num_frames` per action
    /// - `[2 + num_actions .. 2 + 2*num_actions]`: payload word offset per action
    /// - payload: per-action `[frame][bone][12]` 3x4 fixed-point matrices
    pub fn decode(&self) -> Option<Vec<i32>> {
        let mut out = Vec::with_capacity(self.decoded_words());
        out.push(self.num_actions as i32);
        out.push(self.num_bones as i32);
        for &frames in &self.frames_per_action {
            out.push(frames as i32);
        }
        let mut offset = 2 + self.num_actions * 2;
        for &frames in &self.frames_per_action {
            out.push(offset as i32);
            offset = offset.checked_add(frames.checked_mul(self.num_bones)?.checked_mul(12)?)?;
        }

        let mut cursor = 0usize;
        for &num_frames in &self.frames_per_action {
            let _ = read_u16(self.body, &mut cursor)?;
            let action_start = out.len();
            out.resize(action_start + num_frames * self.num_bones * 12, 0);

            for bone in 0..self.num_bones {
                let track_type = read_u8(self.body, &mut cursor)?;
                match track_type {
                    0 => {
                        for frame in 0..num_frames {
                            write_bone_mat(
                                &mut out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &IDENTITY_3X4,
                            );
                        }
                    }
                    1 => {
                        let mat = read_mat3x4(self.body, &mut cursor)?;
                        for frame in 0..num_frames {
                            write_bone_mat(
                                &mut out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &mat,
                            );
                        }
                    }
                    2 => {
                        for frame in 0..num_frames {
                            let mat = read_mat3x4(self.body, &mut cursor)?;
                            write_bone_mat(
                                &mut out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &mat,
                            );
                        }
                    }
                    3 => {
                        let key_count = read_u16(self.body, &mut cursor)?;
                        let mut keys = Vec::with_capacity(key_count);
                        for _ in 0..key_count {
                            let key_frame = read_u16(self.body, &mut cursor)?;
                            let mat = read_mat3x4(self.body, &mut cursor)?;
                            keys.push((key_frame, mat));
                        }
                        keys.sort_by_key(|&(f, _)| f);
                        for frame in 0..num_frames {
                            let mat = sample_keyframes(&keys, frame);
                            write_bone_mat(
                                &mut out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &mat,
                            );
                        }
                    }
                    _ => return None,
                }
            }
        }
        Some(out)
    }
}

/// Evaluates local 4x4 column-major bone transforms for `(action, frame_fixed_16_16)`
/// from a decoded `ActionTable` `int[]` buffer.
pub fn evaluate_action_bones(
    table: &[i32],
    action: usize,
    frame_fixed: i32,
) -> Option<Vec<[f32; 16]>> {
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
    Some(mats)
}

fn write_bone_mat(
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

fn sample_keyframes(keys: &[(usize, [i32; 12])], frame: usize) -> [i32; 12] {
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

fn read_u8(data: &[i8], cursor: &mut usize) -> Option<u8> {
    let byte = *data.get(*cursor)? as u8;
    *cursor += 1;
    Some(byte)
}

fn read_u16(data: &[i8], cursor: &mut usize) -> Option<usize> {
    let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
    *cursor += 2;
    Some(usize::from(u16::from_le_bytes([lo as u8, hi as u8])))
}

fn read_mat3x4(data: &[i8], cursor: &mut usize) -> Option<[i32; 12]> {
    let mut mat = [0i32; 12];
    for slot in &mut mat {
        let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
        *cursor += 2;
        *slot = i32::from(i16::from_le_bytes([lo as u8, hi as u8]));
    }
    Some(mat)
}
