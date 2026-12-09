// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MTRA (`ActionTable`) binary parser and posture evaluator.
//!
//! Supports both the real HI Corporation MTRA v4/v5 7-track animation stream (with v5 dynamic
//! polygon pattern keyframes) and legacy matrix-track v2–v5 streams.

mod sampling;
mod v5;

pub use sampling::{evaluate_action_bones, evaluate_action_posture};
use sampling::{read_mat3x4, read_u16, read_u8, sample_keyframes, write_bone_mat};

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
}

#[cfg(test)]
mod tests;
