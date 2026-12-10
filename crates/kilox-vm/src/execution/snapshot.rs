// SPDX-License-Identifier: GPL-3.0-only
//! Binary snapshot serialization, validation, and atomic staged restore for
//! VM state, heap objects, media players, and LCDUI state.

mod media;
mod objects;
mod ui;
mod vm;

pub use vm::{
    read_activation_error, read_object_id, read_scheduler_failure_unchecked,
    write_activation_error, write_object_id, write_scheduler_failure, StagedSchedulerSnapshot,
};

pub(super) use objects::{read_profile_arena, write_profile_arena};
pub(super) use ui::{read_ui_state, write_ui_state};

use crate::execution::vm::{
    profile_handle, ProfileSnapshotSection, SnapshotStageContext, StagedProfileSnapshot,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

const EMPTY_V4_HEAP_PROFILE: [u8; 7] = [0; 7];

pub(super) fn write_empty_profile(
    enc: &mut Encoder<'_>,
    section: ProfileSnapshotSection,
) -> Result<(), SnapshotError> {
    match section {
        ProfileSnapshotSection::Heap => enc.write_bytes(&EMPTY_V4_HEAP_PROFILE),
        ProfileSnapshotSection::Runtime => enc.write_bool(false),
    }
}

pub(super) fn read_empty_profile(
    dec: &mut Decoder<'_>,
    ctx: &SnapshotStageContext<'_>,
) -> Result<StagedProfileSnapshot, SnapshotError> {
    match ctx.section {
        ProfileSnapshotSection::Heap => {
            if dec.read_array::<{ EMPTY_V4_HEAP_PROFILE.len() }>()? != EMPTY_V4_HEAP_PROFILE
                || ctx
                    .records
                    .iter()
                    .any(|record| profile_handle(&record.body).is_some())
            {
                return Err(SnapshotError::InvalidState);
            }
        }
        ProfileSnapshotSection::Runtime => {
            if dec.read_bool()? {
                return Err(SnapshotError::ProgramMismatch);
            }
        }
    }
    Ok(StagedProfileSnapshot::default())
}
