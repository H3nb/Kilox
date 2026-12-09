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
