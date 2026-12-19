// SPDX-License-Identifier: MPL-2.0
#[derive(Clone, Copy, PartialEq, Eq)]
/// Startup continuation carried by a v4 frontend save.
#[non_exhaustive]
pub enum BootPhase {
    Construct,
    Start,
    Ready,
}

impl BootPhase {
    pub(super) fn to_byte(self) -> u8 {
        match self {
            Self::Construct => 0,
            Self::Start => 1,
            Self::Ready => 2,
        }
    }

    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Construct),
            1 => Some(Self::Start),
            2 => Some(Self::Ready),
            _ => None,
        }
    }
}
