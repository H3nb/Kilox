// SPDX-License-Identifier: GPL-3.0-only
//! Guest-visible device identity supplied by the session host.

#[allow(unused_imports)]
use crate::profile::extensions::*;
const PRINTABLE_ASCII: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

const MICROEDITION_PLATFORM_UTF16: &[u16] = &[
    b'm' as u16,
    b'i' as u16,
    b'c' as u16,
    b'r' as u16,
    b'o' as u16,
    b'e' as u16,
    b'd' as u16,
    b'i' as u16,
    b't' as u16,
    b'i' as u16,
    b'o' as u16,
    b'n' as u16,
    b'.' as u16,
    b'p' as u16,
    b'l' as u16,
    b'a' as u16,
    b't' as u16,
    b'f' as u16,
    b'o' as u16,
    b'r' as u16,
    b'm' as u16,
];

fn printable_ascii_name(code: i32) -> Option<&'static str> {
    (32..=126).contains(&code).then(|| {
        let offset = (code - 32) as usize;
        &PRINTABLE_ASCII[offset..offset + 1]
    })
}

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

    pub(crate) fn from_services(
        services: Option<&dyn crate::execution::SessionServiceHandler>,
    ) -> Self {
        match services.and_then(|s| s.system_property(MICROEDITION_PLATFORM_UTF16)) {
            Some(b"SonyEricssonK800") => Self::SonyEricssonK800i,
            Some(b"NokiaS40") => Self::NokiaS40,
            Some(b"NokiaS40Touch") => Self::NokiaTouch,
            Some(b"Siemens") => Self::Siemens,
            _ => Self::Generic,
        }
    }

    /// Left softkey keycode for this device profile (`-1` on Siemens, `-6` on Nokia/SE/Generic).
    pub const fn softkey_left_code(self) -> i32 {
        match self {
            Self::Siemens => -1,
            Self::Generic | Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch => -6,
        }
    }

    /// Right softkey keycode for this device profile (`-4` on Siemens, `-7` on Nokia/SE/Generic).
    pub const fn softkey_right_code(self) -> i32 {
        match self {
            Self::Siemens => -4,
            Self::Generic | Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch => -7,
        }
    }

    /// Translates Kilox canonical key codes (`-1..-5` D-pad/fire, `-6..-7` softkeys,
    /// `-10..-11` send/end) into device-native key codes for this profile.
    pub const fn map_canonical_key(self, code: i32) -> i32 {
        match self {
            Self::Siemens => match code {
                -1 => -59,  // UP
                -2 => -60,  // DOWN
                -3 => -61,  // LEFT
                -4 => -62,  // RIGHT
                -5 => -26,  // SELECT / FIRE
                -6 => -1,   // Left softkey
                -7 => -4,   // Right softkey
                -10 => -11, // SEND
                -11 => -12, // END
                other => other,
            },
            Self::Generic | Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch => code,
        }
    }

    /// Returns the JSR-118 `Canvas.getKeyName(int)` label for a valid key code on this profile.
    pub fn key_name(self, code: i32) -> Option<&'static str> {
        match self {
            Self::Siemens => match code {
                -1 => Some("SOFT1"),
                -4 => Some("SOFT2"),
                -59 => Some("UP"),
                -60 => Some("DOWN"),
                -61 => Some("LEFT"),
                -62 => Some("RIGHT"),
                -26 => Some("SELECT"),
                -11 => Some("SEND"),
                -12 => Some("END"),
                _ => printable_ascii_name(code),
            },
            Self::SonyEricssonK800i => match code {
                -1 => Some("UP"),
                -2 => Some("DOWN"),
                -3 => Some("LEFT"),
                -4 => Some("RIGHT"),
                -5 => Some("SELECT"),
                -6 => Some("SOFT1"),
                -7 => Some("SOFT2"),
                -8 => Some("CLEAR"),
                -9 => Some("MENU"),
                -10 => Some("SEND"),
                -11 => Some("BACK"),
                _ => printable_ascii_name(code),
            },
            Self::Generic | Self::NokiaS40 | Self::NokiaTouch => match code {
                -1 => Some("UP"),
                -2 => Some("DOWN"),
                -3 => Some("LEFT"),
                -4 => Some("RIGHT"),
                -5 => Some("SELECT"),
                -6 => Some("SOFT1"),
                -7 => Some("SOFT2"),
                -8 => Some("CLEAR"),
                -9 => Some("MENU"),
                -10 => Some("SEND"),
                -11 => Some("END"),
                _ => printable_ascii_name(code),
            },
        }
    }

    /// Returns the JSR-118 `Canvas.getGameAction(int)` value (`0` for valid non-game keys,
    /// `None` for invalid key codes, consistent with [`Self::key_name`]).
    pub const fn game_action(self, code: i32) -> Option<i32> {
        match self {
            Self::Siemens => match code {
                -59 | 50 => Some(1), // UP / '2'
                -60 | 56 => Some(6), // DOWN / '8'
                -61 | 52 => Some(2), // LEFT / '4'
                -62 | 54 => Some(5), // RIGHT / '6'
                -26 | 53 => Some(8), // FIRE / '5'
                49 => Some(9),       // GAME_A / '1'
                51 => Some(10),      // GAME_B / '3'
                55 => Some(11),      // GAME_C / '7'
                57 => Some(12),      // GAME_D / '9'
                -1 | -4 | -11 | -12 | 32..=126 => Some(0),
                _ => None,
            },
            Self::Generic | Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch => {
                match code {
                    -1 | 50 => Some(1), // UP / '2'
                    -2 | 56 => Some(6), // DOWN / '8'
                    -3 | 52 => Some(2), // LEFT / '4'
                    -4 | 54 => Some(5), // RIGHT / '6'
                    -5 | 53 => Some(8), // FIRE / '5'
                    -6 => Some(9),      // GAME_A
                    -7 => Some(10),     // GAME_B
                    -8 => Some(11),     // GAME_C
                    -9 => Some(12),     // GAME_D
                    -10 | -11 | 32..=126 => Some(0),
                    _ => None,
                }
            }
        }
    }

    /// Returns the JSR-118 `Canvas.getKeyCode(int)` canonical key code for a game action.
    pub const fn key_code(self, action: i32) -> Option<i32> {
        match self {
            Self::Siemens => match action {
                1 => Some(-59),
                6 => Some(-60),
                2 => Some(-61),
                5 => Some(-62),
                8 => Some(-26),
                9 => Some(49),
                10 => Some(51),
                11 => Some(55),
                12 => Some(57),
                _ => None,
            },
            Self::Generic | Self::SonyEricssonK800i | Self::NokiaS40 | Self::NokiaTouch => {
                match action {
                    1 => Some(-1),
                    6 => Some(-2),
                    2 => Some(-3),
                    5 => Some(-4),
                    8 => Some(-5),
                    9 => Some(-6),
                    10 => Some(-7),
                    11 => Some(-8),
                    12 => Some(-9),
                    _ => None,
                }
            }
        }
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
            if matches("com.nokia.mid.ui.softnotification") {
                return Some(b"false");
            }
            if matches("com.nokia.mid.ui.gestures")
                || matches("com.nokia.mid.ui.multipointtouch")
                || matches("com.nokia.mid.ui.categorybar")
            {
                return Some(if self == Self::NokiaTouch {
                    b"true"
                } else {
                    b"false"
                });
            }
            if matches("com.nokia.mid.ui.multipointtouch.version") {
                return (self == Self::NokiaTouch).then_some(b"1.0".as_slice());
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
        } else if matches!(self, Self::SonyEricssonK800i | Self::Siemens)
            && matches("microedition.profiles")
        {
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
            let expected_mpt_ver =
                (profile == DeviceProfile::NokiaTouch).then_some(b"1.0".as_slice());
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.multipointtouch.version"),
                expected_mpt_ver
            );
            let expected_os_stub = nokia_ver.map(|_| b"false".as_slice());
            assert_eq!(
                prop(profile, "com.nokia.mid.ui.softnotification"),
                expected_os_stub
            );
            assert_eq!(prop(profile, "com.nokia.mid.ui.categorybar"), touch);
        }
        assert_eq!(
            prop(DeviceProfile::SonyEricssonK800i, "microedition.profiles"),
            Some(b"MIDP-2.0".as_slice())
        );
        assert_eq!(
            prop(
                DeviceProfile::SonyEricssonK800i,
                "com.sonyericsson.java.platform"
            ),
            Some(b"JP-7.0".as_slice())
        );
        assert_eq!(
            prop(DeviceProfile::Siemens, "microedition.profiles"),
            Some(b"MIDP-2.0".as_slice())
        );
        assert_eq!(prop(DeviceProfile::NokiaS40, "microedition.profiles"), None);
    }

    #[test]
    fn key_name_and_game_action_are_consistent_across_all_profiles() {
        for profile in [
            DeviceProfile::Generic,
            DeviceProfile::SonyEricssonK800i,
            DeviceProfile::NokiaS40,
            DeviceProfile::NokiaTouch,
            DeviceProfile::Siemens,
        ] {
            // Every key code with a name must also be accepted by getGameAction (returning >= 0),
            // and invalid key codes must be rejected by both.
            for code in -70..=130 {
                assert_eq!(
                    profile.key_name(code).is_some(),
                    profile.game_action(code).is_some(),
                    "profile={profile:?} code={code}"
                );
            }
            for action in [1, 2, 5, 6, 8, 9, 10, 11, 12] {
                let code = profile.key_code(action).expect("valid game action");
                assert_eq!(profile.game_action(code), Some(action));
            }
            assert_eq!(profile.key_code(0), None);
            assert_eq!(profile.game_action(-1000), None);
            assert_eq!(profile.key_name(-1000), None);
        }

        // Siemens softkeys & D-pad follow SMTK keycodes.
        assert_eq!(DeviceProfile::Siemens.softkey_left_code(), -1);
        assert_eq!(DeviceProfile::Siemens.softkey_right_code(), -4);
        assert_eq!(DeviceProfile::Siemens.key_name(-1), Some("SOFT1"));
        assert_eq!(DeviceProfile::Siemens.key_name(-4), Some("SOFT2"));
        assert_eq!(DeviceProfile::Siemens.game_action(-1), Some(0));
        assert_eq!(DeviceProfile::Siemens.game_action(-59), Some(1));
        assert_eq!(DeviceProfile::Siemens.key_code(8), Some(-26));
        assert_eq!(DeviceProfile::Siemens.map_canonical_key(-6), -1);
        assert_eq!(DeviceProfile::Siemens.map_canonical_key(-7), -4);
        assert_eq!(DeviceProfile::Siemens.map_canonical_key(-5), -26);

        // SE K800i uses -6/-7 softkeys and -11 BACK; Nokia/Generic use -11 END.
        assert_eq!(DeviceProfile::SonyEricssonK800i.softkey_left_code(), -6);
        assert_eq!(DeviceProfile::SonyEricssonK800i.softkey_right_code(), -7);
        assert_eq!(DeviceProfile::SonyEricssonK800i.key_name(-11), Some("BACK"));
        assert_eq!(DeviceProfile::SonyEricssonK800i.game_action(-11), Some(0));
        assert_eq!(DeviceProfile::NokiaS40.key_name(-11), Some("END"));
        assert_eq!(DeviceProfile::NokiaTouch.key_name(-10), Some("SEND"));
    }
}
