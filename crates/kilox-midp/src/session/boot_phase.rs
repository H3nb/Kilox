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

use super::{midlet::Lifecycle, MidletFault, MidletOperation, MidletRuntime, MidletState};

impl BootPhase {
    pub(super) fn accepts(self, life: Lifecycle, fault: Option<MidletFault>) -> bool {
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
        // Failure to activate cleanup leaves the original operation pending.
        let invoking = life.state == Some(Active)
            || notified.is_some()
            || (destroyed && matches!(fault, Some(MidletFault::Activation(_))));
        match life.pending {
            Some(Construct) => self == Self::Construct && (life.state.is_none() || ended),
            Some(Start) => self != Self::Construct && invoking,
            Some(Pause) => self == Self::Ready && invoking,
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
            || !BootPhase::Ready.accepts(self.lifecycle, self.fault)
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
    pub(super) fn matches_staged(
        self,
        scheduler: &SchedulerMachine,
        staged: &StagedSchedulerSnapshot,
        fault: Option<MidletFault>,
        allow_pre_start: bool,
    ) -> bool {
        let execution = match fault {
            Some(MidletFault::Execution(failure)) => Some(failure),
            _ => None,
        };
        if staged.failure() != execution {
            return false;
        }
        scheduler.staged_launch_matches(staged, |name, descriptor, outcome| {
            use MidletOperation::{Construct, Destroy, Pause, Start};
            match (name, descriptor, self.pending) {
                (b"<init>", b"()V", None | Some(Construct))
                | (b"startApp", b"()V", None | Some(Start))
                | (b"pauseApp", b"()V", None | Some(Pause))
                | (b"destroyApp", b"(Z)V", None | Some(Destroy { .. })) => {}
                _ => return false,
            }
            let exception = match outcome {
                Some(SchedulerTerminalOutcome::Uncaught(id)) => {
                    let Some(class) = staged.object_class(id) else {
                        return false;
                    };
                    let env = &scheduler.engine.program.class_environment;
                    if !env.is_throwable(class) {
                        return false;
                    }
                    if env.is_class_assignable(class, ClassId::RuntimeException) {
                        Exception::Runtime
                    } else if env.is_class_assignable(
                        class,
                        scheduler
                            .engine
                            .midp_id(MidpClass::MidletStateChangeException),
                    ) {
                        Exception::Refusal
                    } else {
                        Exception::Other
                    }
                }
                _ => Exception::None,
            };
            self.matches_callback(name, outcome, exception, fault, allow_pre_start)
        })
    }

    fn matches_callback(
        self,
        callback: &[u8],
        outcome: Option<SchedulerTerminalOutcome>,
        exception: Exception,
        fault: Option<MidletFault>,
        allow_pre_start: bool,
    ) -> bool {
        use MidletState::{Active, Destroyed, Paused};
        use SchedulerTerminalOutcome::{HostTerminated, Returned, ReturnedVoid, Uncaught};
        let ended = self.notified_state == Some(Destroyed);
        let runtime = exception == Exception::Runtime;
        let refusal = exception == Exception::Refusal;
        if self.pending.is_some() {
            // Execution failures stop the scheduler before reconcile(), including
            // a worker failing after the launch callback returned in this budget.
            return match fault {
                Some(MidletFault::Execution(_)) => true,
                None => outcome.is_none(),
                Some(MidletFault::UnsupportedException(id)) => {
                    outcome == Some(Uncaught(id))
                        && callback != b"<init>"
                        && !runtime
                        && (!refusal || callback == b"pauseApp")
                }
                Some(MidletFault::Activation(_)) => {
                    matches!(callback, b"startApp" | b"pauseApp")
                        && runtime
                        && !ended
                        && self.state == Some(Destroyed)
                }
                Some(MidletFault::InvalidCompletion) => {
                    matches!(outcome, Some(Returned(_) | HostTerminated(_)))
                }
            };
        }
        if !matches!(fault, None | Some(MidletFault::Execution(_))) {
            return false;
        }
        match (callback, outcome) {
            (b"<init>", Some(ReturnedVoid)) => {
                ended || (allow_pre_start && self.state == Some(Paused))
            }
            (b"<init>", Some(Uncaught(_))) => self.state == Some(Destroyed),
            (b"startApp", Some(ReturnedVoid)) => {
                self.state == Some(Active) || self.notified_state.is_some()
            }
            (b"startApp", Some(Uncaught(_))) => {
                refusal && (self.state == Some(Paused) || ended) || runtime && ended
            }
            (b"pauseApp", Some(Uncaught(_))) => runtime && ended,
            (b"pauseApp", Some(ReturnedVoid)) => self.state == Some(Paused) || ended,
            (b"destroyApp", Some(ReturnedVoid)) => self.state == Some(Destroyed),
            // v4 drops the unconditional flag on completion. Only a refusal
            // can preserve the prior state, never a RuntimeException.
            (b"destroyApp", Some(Uncaught(_))) => {
                refusal || runtime && self.state == Some(Destroyed)
            }
            _ => false,
        }
    }
}

#[derive(PartialEq)]
enum Exception {
    None,
    Runtime,
    Refusal,
    Other,
}
