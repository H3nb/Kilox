// SPDX-License-Identifier: GPL-3.0-only
use super::sampling::{
    compose_tra4_matrix, read_i16, read_mat3x4, read_scalar_keys, read_u16, read_u32, read_u8,
    read_vec3, read_vec3_keys, sample_scalar, sample_step_u32, sample_vec3, skip_key_stream,
    write_bone_mat,
};
use super::Mtra;
use super::{MtraVariant, IDENTITY_3X4, MTRA_V45_HEADER, MTRA_V45_TRAILER};

impl<'a> Mtra<'a> {
    pub(super) fn parse_v45(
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

    pub(super) fn decode_v45(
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
