// SPDX-License-Identifier: GPL-3.0-only
//! Guest-visible device identity supplied by the session host.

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

    pub(crate) fn system_property(self, key: &[u16]) -> Option<&'static [u8]> {
        let matches = |name: &str| key.iter().copied().eq(name.encode_utf16());
        if matches("com.nokia.mid.ui.version") && matches!(self, Self::NokiaS40 | Self::NokiaTouch)
        {
            return Some(b"1.1");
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
        for (profile, platform, nokia) in [
            (DeviceProfile::Generic, None, false),
            (
                DeviceProfile::SonyEricssonK800i,
                Some(b"SonyEricssonK800".as_slice()),
                false,
            ),
            (DeviceProfile::NokiaS40, Some(b"NokiaS40".as_slice()), true),
            (
                DeviceProfile::NokiaTouch,
                Some(b"NokiaS40Touch".as_slice()),
                true,
            ),
            (DeviceProfile::Siemens, Some(b"Siemens".as_slice()), false),
        ] {
            assert_eq!(prop(profile, "microedition.platform"), platform);
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.version"),
                nokia.then_some(b"1.1".as_slice())
            );
        }
    }
}
