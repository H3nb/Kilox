// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0-2.1 session, lifecycle (`MidletRuntime`), input timeline, pacing,
//! resource streams, and durable RMS storage boundary for Kilox.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_graphics::graphics;
pub use kilox_host::{presentation, surface};
pub mod execution {
    /// Profile-specific methods for VM machines and prepared programs.
    pub mod midp {
        pub use crate::profile::extensions::{
            AudioPlaybackExt, AudioPlaybackFailureExt, CanvasInputExt, DisplayInspectionExt,
            FormItemEditExt, MachineImagesExt, MidletLifecycleExt, MidletProgramExt,
            PresentationExt, RecordStoreExt, RendererExt, SchedulerImagesExt,
        };
    }

    pub use crate::profile::midp_media::{
        LiveMidiEvent, PlayingAac, PlayingAudio, PlayingLiveMidi, PlayingMidi, PlayingMp3,
    };
    pub use crate::profile::midp_profile::MidpPerfStats;
    pub use crate::profile::midp_ui::{
        ChoiceGroupKind, DisplayChoiceElement, DisplayChoiceGroup, DisplayCommand, DisplayList,
        DisplayListKind, DisplayTextField,
    };
    pub use crate::records::{RmsMutation, RmsServiceError};
    pub use kilox_vm::execution::ApplicationNotification as MidletNotification;
    pub use kilox_vm::execution::*;
}
pub use kilox_vm::snapshot;

mod profile;
pub(crate) use profile::records;
pub mod session;

const MIDP_CLASSLIB_JAR: &[u8] = include_bytes!("../../../classlib/kilox-classlib-midp.jar");
const SHARED_3D_CLASSLIB_JAR: &[u8] =
    include_bytes!("../../../classlib/kilox-classlib-shared-3d.jar");

/// Ordered classlib profile archives supplied by `kilox-midp` (`cldc`, `midp`, `shared-3d`).
pub fn midp_classlib_bundles() -> [execution::ClasslibBundle; 3] {
    [
        execution::ClasslibBundle::Cldc,
        execution::ClasslibBundle::ProfileArchive {
            bytes: MIDP_CLASSLIB_JAR,
            profile: profile::factory(),
        },
        execution::ClasslibBundle::StaticArchive(SHARED_3D_CLASSLIB_JAR),
    ]
}

/// Selects the MIDP Rust profile when preparing with caller-selected classlib archives.
pub fn midp_profile_bundle() -> execution::ClasslibBundle {
    execution::ClasslibBundle::Profile(profile::factory())
}

pub(crate) use kilox_vm::snapshot::crc32_ieee;

#[cfg(test)]
mod crc_tests {
    use super::crc32_ieee;

    #[test]
    fn crc32_ieee_matches_standard_check_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
    }
}
