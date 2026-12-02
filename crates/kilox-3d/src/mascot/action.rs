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
    decoded_words: usize,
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

        // First scan validates all action/bone tracks and computes checked decoded words/offsets.
        let mut cursor = 8usize;
        let mut frames_per_action = Vec::with_capacity(num_actions);
        let mut offset = num_actions.checked_mul(2)?.checked_add(2)?;
        i32::try_from(offset).ok()?;
        for _ in 0..num_actions {
            let num_frames = read_u16(data, &mut cursor)?;
            if num_frames == 0 {
                return None;
            }
            frames_per_action.push(num_frames);
            let action_words = num_frames.checked_mul(num_bones)?.checked_mul(12)?;
            offset = offset.checked_add(action_words)?;
            i32::try_from(offset).ok()?;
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
        offset.checked_mul(std::mem::size_of::<i32>())?;
        Some(Self {
            num_actions,
            num_bones,
            frames_per_action,
            decoded_words: offset,
            body: data.get(8..cursor)?,
        })
    }

    /// Exact `int[]` length produced by [`Self::decode`], for VM heap pre-flight checks.
    pub fn decoded_words(&self) -> usize {
        self.decoded_words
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
        let mut out = Vec::new();
        out.try_reserve_exact(self.decoded_words).ok()?;
        out.push(self.num_actions as i32);
        out.push(self.num_bones as i32);
        for &frames in &self.frames_per_action {
            out.push(frames as i32);
        }
        let mut offset = 2usize.checked_add(self.num_actions.checked_mul(2)?)?;
        for &frames in &self.frames_per_action {
            out.push(i32::try_from(offset).ok()?);
            let action_words = frames.checked_mul(self.num_bones)?.checked_mul(12)?;
            offset = offset.checked_add(action_words)?;
        }

        let mut cursor = 0usize;
        for &num_frames in &self.frames_per_action {
            let _ = read_u16(self.body, &mut cursor)?;
            let action_start = out.len();
            let action_words = num_frames.checked_mul(self.num_bones)?.checked_mul(12)?;
            out.resize(action_start.checked_add(action_words)?, 0);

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
        (out.len() == self.decoded_words).then_some(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn push_u16(out: &mut Vec<i8>, v: u16) {
        for b in v.to_le_bytes() {
            out.push(b as i8);
        }
    }

    fn push_mat(out: &mut Vec<i8>, tx: i16) {
        let mat = [4096i16, 0, 0, tx, 0, 4096, 0, 0, 0, 0, 4096, 0];
        for v in mat {
            push_u16(out, v as u16);
        }
    }

    #[test]
    fn parse_rejects_huge_word_expansion_overflow_without_allocating() {
        // 1 action * 65535 frames * 4000 bones * 12 words = 3,145,680,000 > i32::MAX
        let mut data = Vec::new();
        data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
        push_u16(&mut data, 3);
        push_u16(&mut data, 1);
        push_u16(&mut data, 4000);
        push_u16(&mut data, 65535);
        data.resize(data.len() + 4000, 0);
        assert!(Mtra::parse(&data).is_none());
    }

    #[test]
    fn decoded_words_matches_decode_len_across_track_types() {
        let mut data = Vec::new();
        data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
        push_u16(&mut data, 3); // version
        push_u16(&mut data, 2); // 2 actions
        push_u16(&mut data, 2); // 2 bones

        // Action 0: 2 frames, bone 0 track 0 (identity), bone 1 track 1 (constant)
        push_u16(&mut data, 2);
        data.push(0);
        data.push(1);
        push_mat(&mut data, 7);

        // Action 1: 3 frames, bone 0 track 2 (per-frame), bone 1 track 3 (keyed)
        push_u16(&mut data, 3);
        data.push(2);
        push_mat(&mut data, 1);
        push_mat(&mut data, 2);
        push_mat(&mut data, 3);
        data.push(3);
        push_u16(&mut data, 2); // 2 keys
        push_u16(&mut data, 0);
        push_mat(&mut data, 0);
        push_u16(&mut data, 2);
        push_mat(&mut data, 10);

        let parsed = Mtra::parse(&data).expect("valid MTRA");
        let decoded = parsed.decode().expect("decode succeeds");
        assert_eq!(parsed.decoded_words(), decoded.len());
        let mats = evaluate_action_bones(&decoded, 1, 1 << 16).expect("eval frame 1");
        assert_eq!(mats[0][12], 2.0);
        assert_eq!(mats[1][12], 5.0);
    }

    #[test]
    fn parse_rejects_malformed_headers_and_tracks() {
        // Zero actions
        assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 0, 0, 1, 0]).is_none());
        // Zero bones
        assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 0, 0]).is_none());
        // Zero frames
        assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 0, 0, 0]).is_none());
        // Zero key count in track 3
        assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 2, 0, 3, 0, 0]).is_none());
        // Unknown track type 4
        assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 2, 0, 4]).is_none());
    }
}
