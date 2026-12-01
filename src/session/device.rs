// SPDX-License-Identifier: GPL-3.0-only
//! Guest-visible device identity supplied by the session host.

/// Selects the device identity reported by `System.getProperty`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeviceProfile {
    #[default]
    Generic,
    SonyEricssonK800i,
}

impl DeviceProfile {
    pub(crate) fn system_property(self, key: &[u16]) -> Option<&'static [u8]> {
        let matches = |name: &str| key.iter().copied().eq(name.encode_utf16());
        // Keypad profiles advertise Nokia UI 1.1 only (never 1.6/2.0 touch APIs).
        if matches("com.nokia.mid.ui.version") {
            return Some(b"1.1");
        }
        if self == Self::Generic {
            return None;
        }
        if matches("microedition.platform") {
            Some(b"SonyEricssonK800")
        } else if matches("microedition.profiles") {
            Some(b"MIDP-2.0")
        } else if matches("microedition.locale") {
            Some(b"en")
        } else if matches("com.sonyericsson.java.platform") {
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
    fn k800i_uses_english_as_its_default_locale() {
        assert_eq!(
            prop(DeviceProfile::SonyEricssonK800i, "microedition.locale"),
            Some(b"en".as_slice())
        );
        assert_eq!(prop(DeviceProfile::Generic, "microedition.locale"), None);
    }

    #[test]
    fn keypad_profiles_advertise_nokia_ui_1_1_only() {
        for profile in [DeviceProfile::Generic, DeviceProfile::SonyEricssonK800i] {
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.version"),
                Some(b"1.1".as_slice())
            );
        }
    }
}
