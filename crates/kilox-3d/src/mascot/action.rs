// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MTRA (`ActionTable`) binary parser and posture evaluator.
//!
//! Supports both the real HI Corporation MTRA v4/v5 7-track animation stream (with v5 dynamic
//! polygon pattern keyframes) and legacy matrix-track v2–v5 streams.

const IDENTITY_3X4: [i32; 12] = [
    4096, 0, 0, 0, //
    0, 4096, 0, 0, //
    0, 0, 4096, 0, //
];

const MTRA_V45_HEADER: usize = 28;
const MTRA_V45_TRAILER: usize = 20;

enum MtraVariant<'a> {
    /// Legacy matrix-track stream (v2–v5 simple format).
    Legacy { body: &'a [i8] },
    /// Real Mascot Capsule MTRA v4/v5 stream with 7 bone track types and optional v5 dynamic polygons.
    V45 {
        has_dynamic_polygons: bool,
        body: &'a [i8],
    },
}

/// Parsed MTRA (`ActionTable`) header and bounded track stream.
pub struct Mtra<'a> {
    num_actions: usize,
    num_bones: usize,
    frames_per_action: Vec<usize>,
    decoded_words: usize,
    variant: MtraVariant<'a>,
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

        if (version == 4 || version == 5) && data.len() >= MTRA_V45_HEADER + MTRA_V45_TRAILER {
            if let Some(parsed) = Self::parse_v45(data, version, num_actions, num_bones) {
                return Some(parsed);
            }
        }
        Self::parse_legacy(data, num_actions, num_bones)
    }

    fn parse_v45(
        data: &'a [i8],
        version: u16,
        num_actions: usize,
        num_bones: usize,
    ) -> Option<Self> {
        let total_tracks = num_actions.checked_mul(num_bones)?;
        let mut track_sum = 0usize;
        for i in 0..7 {
            let mut off = 8 + i * 2;
            track_sum = track_sum.checked_add(read_u16(data, &mut off)?)?;
        }
        if track_sum != total_tracks {
            return None;
        }
        let body_end = data.len().checked_sub(MTRA_V45_TRAILER)?;
        if body_end < MTRA_V45_HEADER {
            return None;
        }
        let has_dynamic_polygons = version == 5;

        let mut cursor = MTRA_V45_HEADER;
        let mut frames_per_action = Vec::with_capacity(num_actions);
        let mut offset = num_actions.checked_mul(2)?.checked_add(2)?;
        i32::try_from(offset).ok()?;
        for _ in 0..num_actions {
            let num_frames = read_u16(data, &mut cursor)?;
            if num_frames == 0 {
                return None;
            }
            frames_per_action.push(num_frames);
            let bone_words = num_frames.checked_mul(num_bones)?.checked_mul(12)?;
            let dyn_words = if has_dynamic_polygons { num_frames } else { 0 };
            offset = offset.checked_add(bone_words)?.checked_add(dyn_words)?;
            i32::try_from(offset).ok()?;
            for _ in 0..num_bones {
                let track_type = read_u8(data, &mut cursor)?;
                match track_type {
                    0 => cursor = cursor.checked_add(24)?,
                    1 => {}
                    2 => {
                        skip_key_stream(data, &mut cursor, 8)?; // translate
                        skip_key_stream(data, &mut cursor, 8)?; // scale
                        skip_key_stream(data, &mut cursor, 8)?; // rotate
                        skip_key_stream(data, &mut cursor, 4)?; // roll
                    }
                    3 => {
                        cursor = cursor.checked_add(6)?; // static translate
                        skip_key_stream(data, &mut cursor, 8)?; // rotate
                        cursor = cursor.checked_add(2)?; // static roll
                    }
                    4 => {
                        skip_key_stream(data, &mut cursor, 8)?; // rotate
                        skip_key_stream(data, &mut cursor, 4)?; // roll
                    }
                    5 => {
                        skip_key_stream(data, &mut cursor, 8)?; // rotate
                    }
                    6 => {
                        skip_key_stream(data, &mut cursor, 8)?; // translate
                        skip_key_stream(data, &mut cursor, 8)?; // rotate
                        skip_key_stream(data, &mut cursor, 4)?; // roll
                    }
                    _ => return None,
                }
                if cursor > body_end {
                    return None;
                }
            }
            if has_dynamic_polygons {
                skip_key_stream(data, &mut cursor, 6)?; // u16 frame + u32 pattern mask
                if cursor > body_end {
                    return None;
                }
            }
        }
        if cursor != body_end {
            return None;
        }
        offset.checked_mul(std::mem::size_of::<i32>())?;
        Some(Self {
            num_actions,
            num_bones,
            frames_per_action,
            decoded_words: offset,
            variant: MtraVariant::V45 {
                has_dynamic_polygons,
                body: data.get(MTRA_V45_HEADER..body_end)?,
            },
        })
    }

    fn parse_legacy(data: &'a [i8], num_actions: usize, num_bones: usize) -> Option<Self> {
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
            variant: MtraVariant::Legacy {
                body: data.get(8..cursor)?,
            },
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
    /// - payload per action: `[frame][bone][12]` 3x4 fixed-point matrices, optionally followed
    ///   (for MTRA v5) by `num_frames` dynamic-polygon pattern mask words.
    pub fn decode(&self) -> Option<Vec<i32>> {
        let has_dyn = matches!(
            self.variant,
            MtraVariant::V45 {
                has_dynamic_polygons: true,
                ..
            }
        );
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
            let bone_words = frames.checked_mul(self.num_bones)?.checked_mul(12)?;
            let dyn_words = if has_dyn { frames } else { 0 };
            offset = offset.checked_add(bone_words)?.checked_add(dyn_words)?;
        }

        match self.variant {
            MtraVariant::Legacy { body } => self.decode_legacy(body, &mut out)?,
            MtraVariant::V45 {
                has_dynamic_polygons,
                body,
            } => self.decode_v45(body, has_dynamic_polygons, &mut out)?,
        }
        (out.len() == self.decoded_words).then_some(out)
    }

    fn decode_legacy(&self, body: &[i8], out: &mut Vec<i32>) -> Option<()> {
        let mut cursor = 0usize;
        for &num_frames in &self.frames_per_action {
            let _ = read_u16(body, &mut cursor)?;
            let action_start = out.len();
            let action_words = num_frames.checked_mul(self.num_bones)?.checked_mul(12)?;
            out.resize(action_start.checked_add(action_words)?, 0);

            for bone in 0..self.num_bones {
                let track_type = read_u8(body, &mut cursor)?;
                match track_type {
                    0 => {
                        for frame in 0..num_frames {
                            write_bone_mat(
                                out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &IDENTITY_3X4,
                            );
                        }
                    }
                    1 => {
                        let mat = read_mat3x4(body, &mut cursor)?;
                        for frame in 0..num_frames {
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    2 => {
                        for frame in 0..num_frames {
                            let mat = read_mat3x4(body, &mut cursor)?;
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    3 => {
                        let key_count = read_u16(body, &mut cursor)?;
                        let mut keys = Vec::with_capacity(key_count);
                        for _ in 0..key_count {
                            let key_frame = read_u16(body, &mut cursor)?;
                            let mat = read_mat3x4(body, &mut cursor)?;
                            keys.push((key_frame, mat));
                        }
                        keys.sort_by_key(|&(f, _)| f);
                        for frame in 0..num_frames {
                            let mat = sample_keyframes(&keys, frame);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    _ => return None,
                }
            }
        }
        Some(())
    }

    fn decode_v45(
        &self,
        body: &[i8],
        has_dynamic_polygons: bool,
        out: &mut Vec<i32>,
    ) -> Option<()> {
        let mut cursor = 0usize;
        for &num_frames in &self.frames_per_action {
            let _ = read_u16(body, &mut cursor)?;
            let action_start = out.len();
            let bone_words = num_frames.checked_mul(self.num_bones)?.checked_mul(12)?;
            out.resize(action_start.checked_add(bone_words)?, 0);

            for bone in 0..self.num_bones {
                let track_type = read_u8(body, &mut cursor)?;
                match track_type {
                    0 => {
                        let mat = read_mat3x4(body, &mut cursor)?;
                        for frame in 0..num_frames {
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    1 => {
                        for frame in 0..num_frames {
                            write_bone_mat(
                                out,
                                action_start,
                                self.num_bones,
                                frame,
                                bone,
                                &IDENTITY_3X4,
                            );
                        }
                    }
                    2 => {
                        let trans = read_vec3_keys(body, &mut cursor)?;
                        let scale = read_vec3_keys(body, &mut cursor)?;
                        let rot = read_vec3_keys(body, &mut cursor)?;
                        let roll = read_scalar_keys(body, &mut cursor)?;
                        for frame in 0..num_frames {
                            let t = sample_vec3(&trans, frame, [0.0, 0.0, 0.0]);
                            let s = sample_vec3(&scale, frame, [4096.0, 4096.0, 4096.0]);
                            let r = sample_vec3(&rot, frame, [0.0, 0.0, 4096.0]);
                            let rl = sample_scalar(&roll, frame, 0.0);
                            let mat = compose_tra4_matrix(t, s, r, rl);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    3 => {
                        let t_static = read_vec3(body, &mut cursor)?;
                        let rot = read_vec3_keys(body, &mut cursor)?;
                        let rl_static = read_i16(body, &mut cursor)? as f32;
                        let t = [t_static[0] as f32, t_static[1] as f32, t_static[2] as f32];
                        let s = [4096.0, 4096.0, 4096.0];
                        for frame in 0..num_frames {
                            let r = sample_vec3(&rot, frame, [0.0, 0.0, 4096.0]);
                            let mat = compose_tra4_matrix(t, s, r, rl_static);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    4 => {
                        let rot = read_vec3_keys(body, &mut cursor)?;
                        let roll = read_scalar_keys(body, &mut cursor)?;
                        let t = [0.0, 0.0, 0.0];
                        let s = [4096.0, 4096.0, 4096.0];
                        for frame in 0..num_frames {
                            let r = sample_vec3(&rot, frame, [0.0, 0.0, 4096.0]);
                            let rl = sample_scalar(&roll, frame, 0.0);
                            let mat = compose_tra4_matrix(t, s, r, rl);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    5 => {
                        let rot = read_vec3_keys(body, &mut cursor)?;
                        let t = [0.0, 0.0, 0.0];
                        let s = [4096.0, 4096.0, 4096.0];
                        for frame in 0..num_frames {
                            let r = sample_vec3(&rot, frame, [0.0, 0.0, 4096.0]);
                            let mat = compose_tra4_matrix(t, s, r, 0.0);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    6 => {
                        let trans = read_vec3_keys(body, &mut cursor)?;
                        let rot = read_vec3_keys(body, &mut cursor)?;
                        let roll = read_scalar_keys(body, &mut cursor)?;
                        let s = [4096.0, 4096.0, 4096.0];
                        for frame in 0..num_frames {
                            let t = sample_vec3(&trans, frame, [0.0, 0.0, 0.0]);
                            let r = sample_vec3(&rot, frame, [0.0, 0.0, 4096.0]);
                            let rl = sample_scalar(&roll, frame, 0.0);
                            let mat = compose_tra4_matrix(t, s, r, rl);
                            write_bone_mat(out, action_start, self.num_bones, frame, bone, &mat);
                        }
                    }
                    _ => return None,
                }
            }

            if has_dynamic_polygons {
                let key_count = read_u16(body, &mut cursor)?;
                let mut dyn_keys = Vec::with_capacity(key_count);
                for _ in 0..key_count {
                    let key_frame = read_u16(body, &mut cursor)?;
                    let mask = read_u32(body, &mut cursor)?;
                    dyn_keys.push((key_frame, mask));
                }
                dyn_keys.sort_by_key(|&(f, _)| f);
                for frame in 0..num_frames {
                    out.push(sample_step_u32(&dyn_keys, frame) as i32);
                }
            }
        }
        Some(())
    }
}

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
fn compose_tra4_matrix(t: [f32; 3], s: [f32; 3], rot: [f32; 3], roll_q12: f32) -> [i32; 12] {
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

fn skip_key_stream(data: &[i8], cursor: &mut usize, entry_bytes: usize) -> Option<()> {
    let count = read_u16(data, cursor)?;
    let bytes = count.checked_mul(entry_bytes)?;
    *cursor = cursor.checked_add(bytes)?;
    Some(())
}

fn read_vec3_keys(data: &[i8], cursor: &mut usize) -> Option<Vec<(usize, [i32; 3])>> {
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

fn read_scalar_keys(data: &[i8], cursor: &mut usize) -> Option<Vec<(usize, i32)>> {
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

fn sample_vec3(keys: &[(usize, [i32; 3])], frame: usize, default: [f32; 3]) -> [f32; 3] {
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

fn sample_scalar(keys: &[(usize, i32)], frame: usize, default: f32) -> f32 {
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

fn sample_step_u32(keys: &[(usize, u32)], frame: usize) -> u32 {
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

fn read_i16(data: &[i8], cursor: &mut usize) -> Option<i32> {
    let &[lo, hi] = data.get(*cursor..*cursor + 2)?.first_chunk()?;
    *cursor += 2;
    Some(i32::from(i16::from_le_bytes([lo as u8, hi as u8])))
}

fn read_u32(data: &[i8], cursor: &mut usize) -> Option<u32> {
    let &[b0, b1, b2, b3] = data.get(*cursor..*cursor + 4)?.first_chunk()?;
    *cursor += 4;
    Some(u32::from_le_bytes([b0 as u8, b1 as u8, b2 as u8, b3 as u8]))
}

fn read_vec3(data: &[i8], cursor: &mut usize) -> Option<[i32; 3]> {
    Some([
        read_i16(data, cursor)?,
        read_i16(data, cursor)?,
        read_i16(data, cursor)?,
    ])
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

    fn push_u32(out: &mut Vec<i8>, v: u32) {
        for b in v.to_le_bytes() {
            out.push(b as i8);
        }
    }

    fn push_i16(out: &mut Vec<i8>, v: i16) {
        push_u16(out, v as u16);
    }

    #[test]
    fn mtra_v5_decodes_all_seven_track_types_and_dynamic_polygons() {
        // 1 action, 7 bones (one of each track type 0..=6), 3 frames
        let mut data = Vec::new();
        data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
        push_u16(&mut data, 5); // version 5
        push_u16(&mut data, 1); // num_actions
        push_u16(&mut data, 7); // num_bones
        for count in [1u16, 1, 1, 1, 1, 1, 1, 0] {
            push_u16(&mut data, count);
        }
        push_u32(&mut data, 0); // keyframe hint

        // Action 0: 3 frames
        push_u16(&mut data, 3);
        // Bone 0: type 0 (static 3x4 matrix with tx=5)
        data.push(0);
        push_mat(&mut data, 5);
        // Bone 1: type 1 (identity)
        data.push(1);
        // Bone 2: type 2 (T, S, R, Roll) -> translate (0->20), scale 2.0, aim +Z, roll 0
        data.push(2);
        push_u16(&mut data, 2);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 0] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 2);
        for v in [20i16, 0, 0] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [8192i16, 4096, 4096] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 4096] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        push_i16(&mut data, 0);
        // Bone 3: type 3 (static T=(3,4,5), keyed R=(0,0,4096), static roll=1024 (+90 deg Z))
        data.push(3);
        for v in [3i16, 4, 5] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 4096] {
            push_i16(&mut data, v);
        }
        push_i16(&mut data, 1024);
        // Bone 4: type 4 (keyed R + keyed Roll 0 -> 2048 (+180 deg Z))
        data.push(4);
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 4096] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 2);
        push_u16(&mut data, 0);
        push_i16(&mut data, 0);
        push_u16(&mut data, 2);
        push_i16(&mut data, 2048);
        // Bone 5: type 5 (keyed R: aim +X = (4096, 0, 0))
        data.push(5);
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [4096i16, 0, 0] {
            push_i16(&mut data, v);
        }
        // Bone 6: type 6 (keyed T=(0,9,0), keyed R=(0,0,4096), keyed Roll=0)
        data.push(6);
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 9, 0] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 4096] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        push_i16(&mut data, 0);

        // Dynamic polygon keyframes: frame 0 -> 0x2, frame 2 -> 0x4
        push_u16(&mut data, 2);
        push_u16(&mut data, 0);
        push_u32(&mut data, 0x2);
        push_u16(&mut data, 2);
        push_u32(&mut data, 0x4);
        // 20-byte trailer
        data.resize(data.len() + MTRA_V45_TRAILER, 0);

        let parsed = Mtra::parse(&data).expect("valid MTRA v5");
        let decoded = parsed.decode().expect("decode succeeds");
        assert_eq!(parsed.decoded_words(), decoded.len());

        let (mats0, dyn0) = evaluate_action_posture(&decoded, 0, 0).expect("frame 0");
        assert_eq!(dyn0, Some(0x2));
        assert_eq!(mats0[0][12], 5.0);
        assert_eq!(mats0[1][0], 1.0);
        assert_eq!(mats0[2][0], 2.0); // scale X = 2.0
        assert_eq!(mats0[2][12], 0.0); // translate X = 0 at frame 0
        assert_eq!(mats0[3][12], 3.0);
        assert_eq!(mats0[3][13], 4.0);
        assert_eq!(mats0[3][14], 5.0);
        assert!((mats0[3][1] - 1.0).abs() < 1e-3); // +90 deg Z roll: col0 = (0, 1, 0)
        assert!((mats0[5][8] - 1.0).abs() < 1e-3); // aim +X: col2 = (1, 0, 0)
        assert_eq!(mats0[6][13], 9.0);

        let (mats1, dyn1) = evaluate_action_posture(&decoded, 0, 1 << 16).expect("frame 1");
        assert_eq!(dyn1, Some(0x2));
        assert_eq!(mats1[2][12], 10.0); // midpoint of 0..20
        assert!((mats1[4][1] - 1.0).abs() < 1e-3); // midpoint of 0..180 = +90 deg Z

        let (mats2, dyn2) = evaluate_action_posture(&decoded, 0, 2 << 16).expect("frame 2");
        assert_eq!(dyn2, Some(0x4));
        assert_eq!(mats2[2][12], 20.0);
        assert!((mats2[4][0] + 1.0).abs() < 1e-3); // +180 deg Z: col0 = (-1, 0, 0)
    }

    #[test]
    fn mtra_v4_decodes_without_dynamic_polygon_section() {
        let mut data = Vec::new();
        data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
        push_u16(&mut data, 4); // version 4
        push_u16(&mut data, 1); // num_actions
        push_u16(&mut data, 1); // num_bones
        for count in [0u16, 0, 0, 0, 0, 0, 1, 0] {
            push_u16(&mut data, count);
        }
        push_u32(&mut data, 0);
        push_u16(&mut data, 2); // 2 frames
        data.push(6); // type 6: T + R + Roll
        push_u16(&mut data, 2);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 0] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        for v in [6i16, 0, 0] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        for v in [0i16, 0, 4096] {
            push_i16(&mut data, v);
        }
        push_u16(&mut data, 1);
        push_u16(&mut data, 0);
        push_i16(&mut data, 0);
        data.resize(data.len() + MTRA_V45_TRAILER, 0);

        let parsed = Mtra::parse(&data).expect("valid MTRA v4");
        let decoded = parsed.decode().expect("decode succeeds");
        assert_eq!(parsed.decoded_words(), decoded.len());
        let (mats, dyn_mask) = evaluate_action_posture(&decoded, 0, 1 << 16).expect("frame 1");
        assert_eq!(dyn_mask, None);
        assert_eq!(mats[0][12], 6.0);
    }
}
