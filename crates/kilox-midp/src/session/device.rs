// SPDX-License-Identifier: GPL-3.0-only
//! Guest-visible device identity supplied by the session host.

#[allow(unused_imports)]
use crate::profile::extensions::*;
/// Selects the device identity reported by `System.getProperty`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeviceProfile {
    #[default]
    Generic,
    SonyEricssonK800i,
    NokiaS40,
    NokiaTouch,
    Siemens,
}

impl DeviceProfile {
    pub(crate) fn pointer_supported(self) -> bool {
        self != Self::NokiaS40
    }

    pub(crate) fn multitouch_supported(self) -> bool {
        self == Self::NokiaTouch
    }

    /// Creates a profile-appropriate in-memory JSR-75 [`kilox_host::MemoryVfs`]
    /// (`c/` + `e/` for phone profiles, `root1/` for `Generic`).
    pub fn default_memory_vfs(self, quota_bytes: u64) -> kilox_host::MemoryVfs {
        match self {
            Self::Generic => kilox_host::MemoryVfs::standard_generic_layout(quota_bytes),
            Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch | Self::Siemens => {
                kilox_host::MemoryVfs::standard_phone_layout(quota_bytes)
            }
        }
    }

    pub(crate) fn system_property(self, key: &[u16]) -> Option<&'static [u8]> {
        let matches = |name: &str| key.iter().copied().eq(name.encode_utf16());
        if matches("com.nokia.mid.ui.version") {
            return match self {
                Self::NokiaS40 => Some(b"1.4"),
                Self::NokiaTouch => Some(b"1.6"),
                _ => None,
            };
        }
        if matches!(self, Self::NokiaS40 | Self::NokiaTouch) {
            if matches("com.nokia.mid.ui.softnotification")
                || matches("com.nokia.mid.ui.categorybar")
            {
                return Some(b"false");
            }
            if matches("com.nokia.mid.ui.gestures") || matches("com.nokia.mid.ui.multipointtouch") {
                return Some(if self == Self::NokiaTouch {
                    b"true"
                } else {
                    b"false"
                });
            }
        }
        if matches("microedition.platform") {
            match self {
                Self::Generic => None,
                Self::SonyEricssonK800i => Some(b"SonyEricssonK800"),
                Self::NokiaS40 => Some(b"NokiaS40"),
                Self::NokiaTouch => Some(b"NokiaS40Touch"),
                Self::Siemens => Some(b"Siemens"),
            }
        } else if self == Self::SonyEricssonK800i && matches("microedition.profiles") {
            Some(b"MIDP-2.0")
        } else if self == Self::SonyEricssonK800i && matches("com.sonyericsson.java.platform") {
            Some(b"JP-7.0")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DeviceProfile;

    fn prop(profile: DeviceProfile, key: &str) -> Option<&'static [u8]> {
        let units: Vec<u16> = key.encode_utf16().collect();
        profile.system_property(&units)
    }

    #[test]
    fn profiles_report_vendor_properties_only_on_matching_devices() {
        for (profile, platform, nokia_ver, touch) in [
            (DeviceProfile::Generic, None, None, None),
            (
                DeviceProfile::SonyEricssonK800i,
                Some(b"SonyEricssonK800".as_slice()),
                None,
                None,
            ),
            (
                DeviceProfile::NokiaS40,
                Some(b"NokiaS40".as_slice()),
                Some(b"1.4".as_slice()),
                Some(b"false".as_slice()),
            ),
            (
                DeviceProfile::NokiaTouch,
                Some(b"NokiaS40Touch".as_slice()),
                Some(b"1.6".as_slice()),
                Some(b"true".as_slice()),
            ),
            (
                DeviceProfile::Siemens,
                Some(b"Siemens".as_slice()),
                None,
                None,
            ),
        ] {
            assert_eq!(prop(profile, "microedition.platform"), platform);
            assert_eq!(prop(profile, "com.nokia.mid.ui.version"), nokia_ver);
            assert_eq!(prop(profile, "com.nokia.mid.ui.gestures"), touch);
            assert_eq!(prop(profile, "com.nokia.mid.ui.multipointtouch"), touch);
            let expected_os_stub = nokia_ver.map(|_| b"false".as_slice());
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.softnotification"),
                expected_os_stub
            );
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.categorybar"),
                expected_os_stub
            );
        }
    }
}
