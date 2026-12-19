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

use super::{midlet::Lifecycle, MidletOperation, MidletRuntime, MidletState};

impl BootPhase {
    pub(super) fn accepts(self, life: Lifecycle) -> bool {
        use MidletOperation::{Construct, Destroy, Pause, Start};
        use MidletState::{Active, Destroyed};
        let destroyed = life.state == Some(Destroyed);
        let notified = life.notified_state;
        if notified == Some(Active)
            || (notified.is_some() && notified != life.state)
            || (destroyed && life.resume_requested)
        {
            return false;
        }
        let ended = notified == Some(Destroyed);
        let cleanup = destroyed
            && notified.is_none()
            && life.pending
                == Some(Destroy {
                    unconditional: true,
                });
        match life.pending {
            Some(Construct) => self == Self::Construct && (life.state.is_none() || ended),
            Some(Start) => {
                self != Self::Construct && (life.state == Some(Active) || notified.is_some())
            }
            Some(Pause) => {
                self == Self::Ready && (life.state == Some(Active) || notified.is_some())
            }
            Some(Destroy { .. }) if cleanup => self != Self::Construct,
            Some(Destroy { .. }) => {
                self == Self::Ready && life.state.is_some() && (!destroyed || ended)
            }
            None => self == Self::Ready && life.state.is_some(),
        }
    }
}

impl MidletRuntime {
    /// A host without a startup tag cannot distinguish initial start from restart.
    pub fn completed_boot_phase(&self) -> Result<BootPhase, kilox_vm::snapshot::SnapshotError> {
        if self.lifecycle.pending.is_some()
            || !BootPhase::Ready.accepts(self.lifecycle)
            || self
                .session
                .scheduler()
                .launch_method_signature(0)
                .is_none_or(|(name, _)| name == b"<init>")
        {
            return Err(kilox_vm::snapshot::SnapshotError::IncompatibleBootPhase);
        }
        Ok(BootPhase::Ready)
    }
}
