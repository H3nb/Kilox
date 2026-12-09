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
pub use kilox_vm::execution;
pub use kilox_vm::snapshot;

pub mod session;

const MIDP_CLASSLIB_JAR: &[u8] = include_bytes!("../../../classlib/kilox-classlib-midp.jar");
const SHARED_3D_CLASSLIB_JAR: &[u8] =
    include_bytes!("../../../classlib/kilox-classlib-shared-3d.jar");

/// Ordered classlib profile archives supplied by `kilox-midp` (`cldc`, `midp`, `shared-3d`).
pub fn midp_classlib_bundles() -> [execution::ClasslibBundle; 3] {
    [
        execution::ClasslibBundle::Cldc,
        execution::ClasslibBundle::StaticArchive(MIDP_CLASSLIB_JAR),
        execution::ClasslibBundle::StaticArchive(SHARED_3D_CLASSLIB_JAR),
    ]
}

/// Standard IEEE 802.3 CRC-32 checksum (bit-for-bit compatible with ZIP/PNG CRC-32).
pub(crate) fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod crc_tests {
    use super::crc32_ieee;

    #[test]
    fn crc32_ieee_matches_standard_check_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
    }
}
