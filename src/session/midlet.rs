// SPDX-License-Identifier: GPL-3.0-only
//! Single-MIDlet lifecycle control for the local bootstrap subset.

use super::{CallbackArgument, HeadlessSession, SessionError, SpeedError, TimelineError};
use crate::execution::{
    ObjectId, SchedulerActivationError, SchedulerFailure, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome,
};
use crate::surface::Surface;

const MAGIC: &[u8; 8] = b"J2MMID\0\0";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 16;
const CHECKSUM_BYTES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidletState {
    Paused,
    Active,
    Destroyed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidletOperation {
    Construct,
    Start,
    Pause,
    Destroy { unconditional: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidletFault {
    Execution(SchedulerFailure),
    UnsupportedException(ObjectId),
    Activation(SchedulerActivationError),
    InvalidCompletion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidletError {
    Session(SessionError),
    Timeline(TimelineError),
    Activation(SchedulerActivationError),
    InvalidState,
    TransitionPending,
    Fault(MidletFault),
    InvalidImage,
    UnsupportedVersion,
    ChecksumMismatch,
    AllocationFailed,
}

#[derive(Clone, Copy)]
struct Lifecycle {
    state: Option<MidletState>,
    pending: Option<MidletOperation>,
}

/// Drives one MIDlet's constructor and serialized AMS lifecycle requests.
///
/// Hooks execute as budgeted guest frames. `RuntimeException` from start/pause
/// schedules unconditional cleanup; a VM execution failure is a host fault.
/// MIDlet notification methods and `MIDletStateChangeException` are not yet
/// available in this bootstrap subset. This is not a complete AMS or MIDP API.
pub struct MidletRuntime<'a> {
    session: HeadlessSession<'a>,
    jar: &'a [u8],
    class: Vec<u8>,
    lifecycle: Lifecycle,
    fault: Option<MidletFault>,
}

impl<'a> MidletRuntime<'a> {
    pub fn new(jar: &'a [u8], class: &[u8], surface: Surface) -> Result<Self, MidletError> {
        let session =
            HeadlessSession::new_for_midlet(jar, class, surface).map_err(MidletError::Session)?;
        let mut owned_class = Vec::new();
        owned_class
            .try_reserve_exact(class.len())
            .map_err(|_| MidletError::AllocationFailed)?;
        owned_class.extend_from_slice(class);
        Ok(Self {
            session,
            jar,
            class: owned_class,
            lifecycle: Lifecycle {
                state: None,
                pending: Some(MidletOperation::Construct),
            },
            fault: None,
        })
    }

    /// Read-only access prevents bypassing lifecycle ordering through raw hooks.
    pub fn session(&self) -> &HeadlessSession<'a> {
        &self.session
    }

    /// No MIDlet state is reported until construction completes.
    pub fn state(&self) -> Option<MidletState> {
        self.lifecycle.state
    }

    pub fn pending_operation(&self) -> Option<MidletOperation> {
        self.lifecycle.pending
    }

    pub fn fault(&self) -> Option<MidletFault> {
        self.fault
    }

    pub fn request_start(&mut self) -> Result<(), MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Paused) {
            return Err(MidletError::InvalidState);
        }
        self.begin(MidletOperation::Start)?;
        // MIDP 2.0 package lifecycle: Active immediately before startApp.
        self.lifecycle.state = Some(MidletState::Active);
        Ok(())
    }

    pub fn request_pause(&mut self) -> Result<(), MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.begin(MidletOperation::Pause)
    }

    pub fn request_destroy(&mut self, unconditional: bool) -> Result<(), MidletError> {
        self.check_request()?;
        if !matches!(
            self.state(),
            Some(MidletState::Paused | MidletState::Active)
        ) {
            return Err(MidletError::InvalidState);
        }
        self.begin(MidletOperation::Destroy { unconditional })
    }

    fn check_request(&self) -> Result<(), MidletError> {
        self.check_fault()?;
        if self.session.is_paused() {
            return Err(MidletError::Activation(SchedulerActivationError::Paused));
        }
        if self.lifecycle.pending.is_some() {
            return Err(MidletError::TransitionPending);
        }
        Ok(())
    }

    fn begin(&mut self, operation: MidletOperation) -> Result<(), MidletError> {
        let receiver = self
            .session
            .scheduler()
            .launch_receiver()
            .ok_or(MidletError::InvalidState)?;
        let (name, argument) = match operation {
            MidletOperation::Start => (b"startApp".as_slice(), CallbackArgument::None),
            MidletOperation::Pause => (b"pauseApp".as_slice(), CallbackArgument::None),
            MidletOperation::Destroy { unconditional } => (
                b"destroyApp".as_slice(),
                CallbackArgument::Boolean(unconditional),
            ),
            MidletOperation::Construct => return Err(MidletError::InvalidState),
        };
        self.session
            .activate_typed_callback(0, receiver, name, argument)
            .map_err(MidletError::Activation)?;
        self.lifecycle.pending = Some(operation);
        Ok(())
    }

    /// Pauses VM execution independently of the MIDlet's lifecycle state.
    pub fn pause(&mut self) {
        self.session.pause();
    }

    pub fn resume(&mut self) {
        self.session.resume();
    }

    pub fn set_speed_percent(&mut self, percent: u16) -> Result<(), SpeedError> {
        self.session.set_speed_percent(percent)
    }

    pub fn step(&mut self) -> Result<SchedulerStep, MidletError> {
        self.check_fault()?;
        if self.session.is_paused() {
            return Ok(SchedulerStep::Paused);
        }
        if self.finished() {
            return Ok(SchedulerStep::Complete);
        }
        let step = self.session.step();
        if let SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) =
            step
        {
            return self.fail(MidletFault::Execution(failure));
        }
        self.reconcile()?;
        Ok(step)
    }

    pub fn run(&mut self, budget: usize) -> Result<SchedulerRunStop, MidletError> {
        self.check_fault()?;
        if self.session.is_paused() {
            return Ok(SchedulerRunStop::Paused);
        }
        if self.finished() {
            return Ok(SchedulerRunStop::Complete);
        }
        let stop = self.session.run(budget);
        self.finish_run(stop)
    }

    pub fn drive(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
    ) -> Result<SchedulerRunStop, MidletError> {
        self.check_fault()?;
        if self.session.is_paused() {
            return Ok(SchedulerRunStop::Paused);
        }
        if self.finished() {
            return Ok(SchedulerRunStop::Complete);
        }
        let stop = self
            .session
            .drive(elapsed_nanos, budget)
            .map_err(MidletError::Timeline)?;
        self.finish_run(stop)
    }

    fn finished(&self) -> bool {
        self.state() == Some(MidletState::Destroyed) && self.lifecycle.pending.is_none()
    }

    fn finish_run(&mut self, stop: SchedulerRunStop) -> Result<SchedulerRunStop, MidletError> {
        if let SchedulerRunStop::ExecutionFailed(failure) = stop {
            return self.fail(MidletFault::Execution(failure));
        }
        self.reconcile()?;
        // Cleanup is a new guest activation; it must use a later caller budget.
        Ok(
            if stop == SchedulerRunStop::Complete && self.lifecycle.pending.is_some() {
                SchedulerRunStop::BudgetExhausted
            } else {
                stop
            },
        )
    }

    fn reconcile(&mut self) -> Result<(), MidletError> {
        let Some(operation) = self.lifecycle.pending else {
            return Ok(());
        };
        let scheduler = self.session.scheduler();
        let id = scheduler.thread_id_at(0).expect("MIDlet root slot");
        let Some(outcome) = scheduler.thread_terminal_outcome(id) else {
            return Ok(());
        };
        let state = match outcome {
            SchedulerTerminalOutcome::ReturnedVoid => match operation {
                MidletOperation::Construct | MidletOperation::Pause => MidletState::Paused,
                MidletOperation::Start => MidletState::Active,
                MidletOperation::Destroy { .. } => MidletState::Destroyed,
            },
            SchedulerTerminalOutcome::Uncaught(object) => match operation {
                MidletOperation::Construct => MidletState::Destroyed,
                MidletOperation::Destroy { .. } if scheduler.is_runtime_exception(object) => {
                    MidletState::Destroyed
                }
                MidletOperation::Start | MidletOperation::Pause
                    if scheduler.is_runtime_exception(object) =>
                {
                    self.lifecycle.state = Some(MidletState::Destroyed);
                    if let Err(error) = self.begin(MidletOperation::Destroy {
                        unconditional: true,
                    }) {
                        return match error {
                            MidletError::Activation(error) => {
                                self.fail(MidletFault::Activation(error))
                            }
                            _ => self.fail(MidletFault::InvalidCompletion),
                        };
                    }
                    return Ok(());
                }
                _ => return self.fail(MidletFault::UnsupportedException(object)),
            },
            _ => return self.fail(MidletFault::InvalidCompletion),
        };
        self.lifecycle.state = Some(state);
        self.lifecycle.pending = None;
        Ok(())
    }

    fn check_fault(&self) -> Result<(), MidletError> {
        self.fault
            .map_or(Ok(()), |fault| Err(MidletError::Fault(fault)))
    }

    fn fail<T>(&mut self, fault: MidletFault) -> Result<T, MidletError> {
        self.fault = Some(fault);
        Err(MidletError::Fault(fault))
    }

    /// Saves lifecycle state with its exact session image after construction.
    /// Faulted runtimes are checkpoint-ineligible.
    pub fn checkpoint(&self) -> Result<Vec<u8>, MidletError> {
        self.check_fault()?;
        let inner = self.session.checkpoint().map_err(MidletError::Session)?;
        validate_lifecycle(&self.session, self.lifecycle)?;
        let state = match self.state() {
            Some(MidletState::Paused) => 1,
            Some(MidletState::Active) => 2,
            Some(MidletState::Destroyed) => 3,
            None => return Err(MidletError::InvalidState),
        };
        let operation = match self.lifecycle.pending {
            None => 0,
            Some(MidletOperation::Start) => 1,
            Some(MidletOperation::Pause) => 2,
            Some(MidletOperation::Destroy {
                unconditional: false,
            }) => 3,
            Some(MidletOperation::Destroy {
                unconditional: true,
            }) => 4,
            Some(MidletOperation::Construct) => return Err(MidletError::InvalidState),
        };
        let mut image = Vec::new();
        image
            .try_reserve_exact(HEADER_BYTES + inner.len() + CHECKSUM_BYTES)
            .map_err(|_| MidletError::AllocationFailed)?;
        image.extend_from_slice(MAGIC);
        image.extend_from_slice(&VERSION.to_be_bytes());
        image.extend_from_slice(&[state, operation]);
        image.extend_from_slice(&(inner.len() as u32).to_be_bytes());
        image.extend_from_slice(&inner);
        image.extend_from_slice(&rawzip::crc32(&image).to_be_bytes());
        Ok(image)
    }

    /// Stages a fresh session and validates lifecycle/core consistency before
    /// replacing the target. Target pause/rate controls survive; pacing credit
    /// resets, as for ordinary session restore.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), MidletError> {
        let (lifecycle, inner) = decode_image(image)?;
        let surface = Surface::new(1, 1, 0)
            .map_err(|error| MidletError::Session(SessionError::Surface(error)))?;
        let mut candidate = HeadlessSession::new_for_midlet(self.jar, &self.class, surface)
            .map_err(MidletError::Session)?;
        candidate
            .restore_checkpoint(inner)
            .map_err(MidletError::Session)?;
        validate_lifecycle(&candidate, lifecycle)?;
        candidate
            .set_speed_percent(self.session.speed_percent())
            .expect("existing valid host rate");
        if self.session.is_paused() {
            candidate.pause();
        }
        self.session = candidate;
        self.lifecycle = lifecycle;
        self.fault = None;
        Ok(())
    }
}

fn decode_image(image: &[u8]) -> Result<(Lifecycle, &[u8]), MidletError> {
    if image.len() < HEADER_BYTES + CHECKSUM_BYTES
        || image.len() > HEADER_BYTES + super::MAX_IMAGE_BYTES + CHECKSUM_BYTES
    {
        return Err(MidletError::InvalidImage);
    }
    let (body, checksum) = image
        .split_last_chunk::<4>()
        .ok_or(MidletError::InvalidImage)?;
    if rawzip::crc32(body) != u32::from_be_bytes(*checksum) {
        return Err(MidletError::ChecksumMismatch);
    }
    if &body[..8] != MAGIC {
        return Err(MidletError::InvalidImage);
    }
    if u16::from_be_bytes([body[8], body[9]]) != VERSION {
        return Err(MidletError::UnsupportedVersion);
    }
    let state = match body[10] {
        1 => MidletState::Paused,
        2 => MidletState::Active,
        3 => MidletState::Destroyed,
        _ => return Err(MidletError::InvalidImage),
    };
    let pending = match body[11] {
        0 => None,
        1 => Some(MidletOperation::Start),
        2 => Some(MidletOperation::Pause),
        3 => Some(MidletOperation::Destroy {
            unconditional: false,
        }),
        4 => Some(MidletOperation::Destroy {
            unconditional: true,
        }),
        _ => return Err(MidletError::InvalidImage),
    };
    let inner = &body[HEADER_BYTES..];
    if super::read_word(&body[12..16]) as usize != inner.len() {
        return Err(MidletError::InvalidImage);
    }
    Ok((
        Lifecycle {
            state: Some(state),
            pending,
        },
        inner,
    ))
}

fn validate_lifecycle(
    session: &HeadlessSession<'_>,
    lifecycle: Lifecycle,
) -> Result<(), MidletError> {
    let scheduler = session.scheduler();
    if scheduler.thread_count() != 1 || scheduler.midlet_instance_count() != 1 {
        return Err(MidletError::InvalidImage);
    }
    let (name, descriptor) = scheduler
        .launch_method_signature(0)
        .ok_or(MidletError::InvalidImage)?;
    let id = scheduler.thread_id_at(0).ok_or(MidletError::InvalidImage)?;
    let terminal = scheduler.thread_terminal_outcome(id);
    let expected_descriptor = if name == b"destroyApp" {
        b"(Z)V".as_slice()
    } else {
        b"()V"
    };
    if descriptor != expected_descriptor
        || name != b"<init>" && !scheduler.launch_callback_is_selected(0)
        || terminal.is_none()
            && scheduler
                .thread_frames(id)
                .and_then(|frames| frames.first())
                .and_then(|frame| frame.invocation_receiver())
                != scheduler.launch_receiver()
    {
        return Err(MidletError::InvalidImage);
    }
    let valid = match (lifecycle.state, lifecycle.pending, terminal) {
        (Some(MidletState::Paused), None, Some(SchedulerTerminalOutcome::ReturnedVoid)) => {
            name == b"<init>" || name == b"pauseApp"
        }
        (Some(MidletState::Active), None, Some(SchedulerTerminalOutcome::ReturnedVoid)) => {
            name == b"startApp"
        }
        (Some(MidletState::Destroyed), None, Some(outcome)) => {
            (name == b"destroyApp"
                && match outcome {
                    SchedulerTerminalOutcome::ReturnedVoid => true,
                    SchedulerTerminalOutcome::Uncaught(object) => {
                        scheduler.is_runtime_exception(object)
                    }
                    _ => false,
                })
                || (name == b"<init>" && matches!(outcome, SchedulerTerminalOutcome::Uncaught(_)))
        }
        (Some(MidletState::Active), Some(MidletOperation::Start), None) => name == b"startApp",
        (Some(MidletState::Active), Some(MidletOperation::Pause), None) => name == b"pauseApp",
        (
            Some(MidletState::Paused | MidletState::Active),
            Some(MidletOperation::Destroy { .. }),
            None,
        )
        | (
            Some(MidletState::Destroyed),
            Some(MidletOperation::Destroy {
                unconditional: true,
            }),
            None,
        ) => name == b"destroyApp",
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(MidletError::InvalidImage)
    }
}
