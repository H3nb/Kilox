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

    #[test]
    fn k800i_uses_english_as_its_default_locale() {
        let key: Vec<_> = "microedition.locale".encode_utf16().collect();
        assert_eq!(
            DeviceProfile::SonyEricssonK800i.system_property(&key),
            Some(b"en".as_slice())
        );
        assert_eq!(DeviceProfile::Generic.system_property(&key), None);
    }
}
