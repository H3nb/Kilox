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

use crate::profile::{extensions::MidpClassLookupExt, midp_profile::MidpClass};
use kilox_vm::execution::vm::ClassId;
use kilox_vm::execution::{SchedulerMachine, SchedulerTerminalOutcome, StagedSchedulerSnapshot};

impl Lifecycle {
    pub(super) fn matches_callback(
        self,
        scheduler: &SchedulerMachine,
        staged: &StagedSchedulerSnapshot,
        name: &[u8],
        descriptor: &[u8],
        outcome: Option<SchedulerTerminalOutcome>,
    ) -> bool {
        use crate::execution::SchedulerTerminalOutcome::{ReturnedVoid, Uncaught};
        use MidletOperation::{Construct, Destroy, Pause, Start};
        use MidletState::{Active, Destroyed, Paused};
        let ended = self.notified_state == Some(Destroyed);
        let (runtime, refusal) = if let Some(Uncaught(id)) = outcome {
            let Some(class) = staged.object_class(id) else {
                return false;
            };
            let env = &scheduler.engine.program.class_environment;
            if !env.is_throwable(class) {
                return false;
            }
            (
                env.is_class_assignable(class, ClassId::RuntimeException),
                env.is_class_assignable(
                    class,
                    scheduler
                        .engine
                        .midp_id(MidpClass::MidletStateChangeException),
                ),
            )
        } else {
            (false, false)
        };
        match (name, descriptor, self.pending, outcome) {
            (b"<init>", b"()V", Some(Construct), None)
            | (b"startApp", b"()V", Some(Start), None)
            | (b"pauseApp", b"()V", Some(Pause), None)
            | (b"destroyApp", b"(Z)V", Some(Destroy { .. }), None) => true,
            (b"<init>", b"()V", None, Some(ReturnedVoid)) => ended,
            (b"<init>", b"()V", None, Some(Uncaught(_))) => self.state == Some(Destroyed),
            (b"startApp", b"()V", None, Some(ReturnedVoid)) => {
                self.state == Some(Active) || self.notified_state.is_some()
            }
            (b"startApp", b"()V", None, Some(Uncaught(_))) => {
                refusal && (self.state == Some(Paused) || ended) || runtime && ended
            }
            (b"pauseApp", b"()V", None, Some(Uncaught(_))) => runtime && ended,
            (b"pauseApp", b"()V", None, Some(ReturnedVoid)) => self.state == Some(Paused) || ended,
            (b"destroyApp", b"(Z)V", None, Some(ReturnedVoid)) => self.state == Some(Destroyed),
            // v4 drops the unconditional flag on completion. Only a refusal
            // can preserve the prior state, never a RuntimeException.
            (b"destroyApp", b"(Z)V", None, Some(Uncaught(_))) => {
                refusal || runtime && self.state == Some(Destroyed)
            }
            _ => false,
        }
    }
}
