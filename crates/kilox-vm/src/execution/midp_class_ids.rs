// SPDX-License-Identifier: GPL-3.0-only
//! Stable profile-class identities for the MIDP profile.
//!
//! The 39 MIDP classes that used to be dedicated `ClassId` variants are now
//! registered dynamically as `ClassId::User(idx)` in `ClassEnvironment`.
//! Their indices are pinned to the legacy snapshot wire tags (10..17,
//! 29..30, 45..47, 56..65, 72..77, 84..92, 94) so program layout digests and
//! snapshot bytes stay identical: `snapshot/objects/class_id.rs` maps wire
//! tag <-> `User(idx)` for these indices and keeps the CLDC kinds inline.
//!
//! Guest and library bundle classes live at indices `>= guest_offset`
//! (200 in bundle programs); the remaining indices below the stable set
//! are placeholder slots for profile registrations outside the stable set.

/// Returns the stable wire tag for a MIDP class index, if it is stable.
pub(in crate::execution) const fn midp_wire_tag(index: u16) -> Option<u16> {
    match index {
        10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 29 | 30 | 45 | 46 | 47 | 56 | 57 | 58 | 59 | 60
        | 61 | 62 | 63 | 64 | 65 | 72 | 73 | 74 | 75 | 76 | 77 | 84 | 85 | 86 | 87 | 88 | 89
        | 90 | 91 | 92 | 94 => Some(index),
        _ => None,
    }
}
