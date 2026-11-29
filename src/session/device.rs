// SPDX-License-Identifier: GPL-3.0-only
//! Guest-visible device identity supplied by the session host.

/// Selects the device identity reported by `System.getProperty`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceProfile {
    #[default]
    Generic,
    SonyEricssonK800i,
}

impl DeviceProfile {
    pub(crate) fn system_property(self, key: &[u16]) -> Option<&'static [u8]> {
        if self == Self::Generic {
            return None;
        }
        let matches = |name: &str| key.iter().copied().eq(name.encode_utf16());
        if matches("microedition.platform") {
            Some(b"SonyEricssonK800")
        } else if matches("microedition.profiles") {
            Some(b"MIDP-2.0")
        } else if matches("com.sonyericsson.java.platform") {
            Some(b"JP-7.0")
        } else {
            None
        }
    }
}
