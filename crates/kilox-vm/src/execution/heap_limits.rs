// SPDX-License-Identifier: GPL-3.0-only
//! Host policies for the guest heap.

use super::*;

/// Bounded guest heap budgets for a MIDlet session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MidletHeapProfile {
    /// Existing 64-record behavior, including the current checkpoint identity.
    #[default]
    Legacy,
    /// A 256-record heap.
    Expanded,
    /// Compatibility preset for larger MIDlets, with a 32 MiB array budget.
    Large,
}

impl MidletHeapProfile {
    /// Returns the preset limit on simultaneous guest and VM-owned object records.
    pub const fn max_object_records(self) -> usize {
        match self {
            Self::Legacy => crate::execution::DEFAULT_HEAP_OBJECT_RECORDS,
            Self::Expanded => crate::execution::EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
            Self::Large => crate::execution::LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        }
    }

    /// Returns the preset limit on aggregate user-instance field slots.
    pub const fn max_user_instance_field_slots(self) -> Option<usize> {
        match self {
            Self::Large => Some(crate::execution::LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS),
            Self::Legacy | Self::Expanded => None,
        }
    }
}

/// Resource ceilings for one MIDlet. The profile selects its compatibility
/// behavior independently of the host's allocation limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidletHeapLimits {
    pub profile: MidletHeapProfile,
    pub object_records: usize,
    pub array_bytes: usize,
    pub image_bytes: usize,
    pub instance_field_slots: Option<usize>,
}

impl From<MidletHeapProfile> for MidletHeapLimits {
    fn from(profile: MidletHeapProfile) -> Self {
        Self {
            profile,
            object_records: profile.max_object_records(),
            array_bytes: match profile {
                MidletHeapProfile::Large => 32 * 1024 * 1024,
                _ => MAX_ARRAY_PAYLOAD_BYTES,
            },
            image_bytes: match profile {
                MidletHeapProfile::Large => 8 * 1024 * 1024,
                _ => 4 * 1024 * 1024,
            },
            instance_field_slots: profile.max_user_instance_field_slots(),
        }
    }
}

impl Default for MidletHeapLimits {
    fn default() -> Self {
        MidletHeapProfile::Legacy.into()
    }
}

#[cfg(test)]
pub(super) fn test_heap_limits(object_records: usize) -> MidletHeapLimits {
    let profile = match object_records {
        EXPANDED_MIDLET_HEAP_OBJECT_RECORDS => MidletHeapProfile::Expanded,
        LARGE_MIDLET_HEAP_OBJECT_RECORDS => MidletHeapProfile::Large,
        _ => MidletHeapProfile::Legacy,
    };
    MidletHeapLimits {
        object_records,
        ..profile.into()
    }
}
