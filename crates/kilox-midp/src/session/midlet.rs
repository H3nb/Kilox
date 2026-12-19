// SPDX-License-Identifier: MPL-2.0
//! Single-MIDlet lifecycle control for the local bootstrap subset.

use super::{CallbackArgument, HeadlessSession, MidletHeapProfile};
use crate::descriptor::{
    open_standalone_suite_archive_with_limits, ApplicationDescriptor, SUITE_IDENTITY,
};
use crate::execution::{
    ObjectId, SchedulerActivationError, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::surface::Surface;

pub(super) use super::midlet_types::Lifecycle;
use super::midlet_types::{package_midlet_class, trim_attribute};
pub use super::midlet_types::{
    MidletError, MidletFault, MidletLimits, MidletOperation, MidletPackageError, MidletState,
};

/// Host-only evidence from the callback that terminated this MIDlet.
/// Frames identify Throwable creation sites (innermost first) in the current program, without heap handles.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LifecycleException {
    pub operation: MidletOperation,
    pub exception_class: Option<String>,
    pub exception_message: Option<String>,
    pub frames: Vec<crate::execution::ThrowableTraceFrame>,
}

/// Drives one MIDlet's constructor and serialized AMS lifecycle requests.
///
/// Hooks execute as budgeted guest frames. `RuntimeException` from start/pause
/// schedules unconditional cleanup; a VM execution failure is a host fault.
/// Lifecycle refusal uses `MIDletStateChangeException`. Guest notifications
/// update the owned lifecycle synchronously; other class-library APIs still
/// require implementation.
/// This is not a complete AMS or MIDP API.
pub struct MidletRuntime {
    pub(super) session: HeadlessSession,
    // Host ownership boundary, never reopened by snapshot restore.
    pub(super) fresh: bool,
    pub(super) lifecycle: Lifecycle,
    pub(super) fault: Option<MidletFault>,
    pub(super) lifecycle_exception: Option<LifecycleException>,
}

impl MidletRuntime {
    pub fn new(jar: &[u8], class: &[u8], surface: Surface) -> Result<Self, MidletError> {
        Self::new_with_heap_profile(jar, class, surface, MidletHeapProfile::Legacy)
    }

    /// Creates a MIDlet runtime with the selected bounded heap-record profile.
    pub fn new_with_heap_profile(
        jar: &[u8],
        class: &[u8],
        surface: Surface,
        heap_profile: MidletHeapProfile,
    ) -> Result<Self, MidletError> {
        Self::new_with_limits(jar, class, surface, heap_profile.into())
    }

    pub fn new_with_limits(
        jar: &[u8],
        class: &[u8],
        surface: Surface,
        limits: MidletLimits,
    ) -> Result<Self, MidletError> {
        let session = HeadlessSession::new_for_midlet_with_limits(jar, class, surface, limits)
            .map_err(MidletError::Session)?;
        Ok(Self::from_session(session))
    }

    /// Prepare one numbered MIDlet from a caller-supplied JAR and optional UTF-8 JAD.
    ///
    /// Accepts CLDC-1.1 and MIDP-2.0 or MIDP-2.1 declarations for the bounded pilot.
    /// JAD attributes take precedence under the untrusted packaging rules.
    /// The first missing ordinal ends the list. The JAR URL is metadata.
    /// Untrusted descriptor attributes override manifest values for guest lookup.
    pub fn new_from_package(
        jar: &[u8],
        jad: Option<&[u8]>,
        number: u16,
        surface: Surface,
    ) -> Result<Self, MidletError> {
        Self::new_from_package_with_heap_profile(
            jar,
            jad,
            number,
            surface,
            MidletHeapProfile::Legacy,
        )
    }

    /// Prepares a numbered package MIDlet with the selected bounded heap profile.
    pub fn new_from_package_with_heap_profile(
        jar: &[u8],
        jad: Option<&[u8]>,
        number: u16,
        surface: Surface,
        heap_profile: MidletHeapProfile,
    ) -> Result<Self, MidletError> {
        Self::new_from_package_with_limits(jar, jad, number, surface, heap_profile.into())
    }

    pub fn new_from_package_with_limits(
        jar: &[u8],
        jad: Option<&[u8]>,
        number: u16,
        surface: Surface,
        limits: MidletLimits,
    ) -> Result<Self, MidletError> {
        use MidletPackageError as PackageError;

        let descriptor = jad
            .map(ApplicationDescriptor::parse)
            .transpose()
            .map_err(|error| MidletError::Package(PackageError::Descriptor(error)))?;
        let (archive, manifest) = match &descriptor {
            Some(descriptor) => descriptor.open_matching_suite_with_limits(jar, limits.archive),
            None => open_standalone_suite_archive_with_limits(jar, limits.archive),
        }
        .map_err(|error| MidletError::Package(PackageError::Match(error)))?;
        if descriptor.is_some() {
            for name in SUITE_IDENTITY {
                if manifest
                    .get(name)
                    .map(trim_attribute)
                    .is_none_or(str::is_empty)
                {
                    return Err(MidletError::Package(PackageError::MissingAttribute(name)));
                }
            }
        }

        let attribute = |name: &str| {
            descriptor
                .as_ref()
                .and_then(|descriptor| descriptor.get(name))
                .or_else(|| manifest.get(name))
                .map(trim_attribute)
        };
        let config = attribute("MicroEdition-Configuration").filter(|value| !value.is_empty());
        let profile = attribute("MicroEdition-Profile").filter(|value| !value.is_empty());
        // Some standalone suites omit both prefixes. Match only observed pairs
        // here so getAppProperty still sees the original manifest values.
        let numeric_pair =
            descriptor.is_none() && config == Some("1.0") && matches!(profile, Some("1.0" | "2.0"));
        match config {
            _ if numeric_pair => {}
            None if descriptor.is_none() => {}
            None => {
                return Err(MidletError::Package(PackageError::MissingAttribute(
                    "MicroEdition-Configuration",
                )));
            }
            Some(v)
                if ["CLDC-1.0", "CLDC-1.1", "CLDC-1.1.1", "CLDC 1.0", "CLDC 1.1"]
                    .iter()
                    .any(|c| v.eq_ignore_ascii_case(c)) => {}
            Some(_) => return Err(MidletError::Package(PackageError::UnsupportedConfiguration)),
        }
        match profile.map(|v| {
            if v.contains(':') && v.is_char_boundary(8) {
                &v[..8]
            } else {
                v
            }
        }) {
            _ if numeric_pair => {}
            None if descriptor.is_none() => {}
            None => {
                return Err(MidletError::Package(PackageError::MissingAttribute(
                    "MicroEdition-Profile",
                )));
            }
            Some(v)
                if ["MIDP-1.0", "MIDP-2.0", "MIDP 1.0", "MIDP 2.0"]
                    .iter()
                    .any(|p| v.eq_ignore_ascii_case(p)) => {}
            Some(v) if v.eq_ignore_ascii_case("MIDP-2.1") || v.eq_ignore_ascii_case("MIDP 2.1") => {
                if attribute("Runtime-Execution-Environment").unwrap_or("MIDP.CLDC") != "MIDP.CLDC"
                {
                    return Err(MidletError::Package(
                        PackageError::UnsupportedRuntimeEnvironment,
                    ));
                }
            }
            Some(_) => return Err(MidletError::Package(PackageError::UnsupportedProfile)),
        }
        if number == 0 {
            return Err(MidletError::Package(PackageError::InvalidEntryNumber));
        }
        for ordinal in 1..number {
            if attribute(&format!("MIDlet-{ordinal}")).is_none() {
                return Err(MidletError::Package(PackageError::MissingEntry(ordinal)));
            }
        }
        let entry = attribute(&format!("MIDlet-{number}"))
            .ok_or(MidletError::Package(PackageError::MissingEntry(number)))?;
        let class = package_midlet_class(entry)
            .ok_or(MidletError::Package(PackageError::InvalidEntry(number)))?
            .replace('.', "/");
        let session = HeadlessSession::from_midlet_archive(
            archive,
            class.as_bytes(),
            surface,
            limits.heap,
            limits.records,
            &manifest,
            descriptor.as_ref(),
        )
        .map_err(MidletError::Session)?;
        Ok(Self::from_session(session))
    }

    fn from_session(mut session: HeadlessSession) -> Self {
        session.scheduler.enable_lifecycle_ui_control();
        Self {
            session,
            lifecycle: Lifecycle {
                state: None,
                pending: Some(MidletOperation::Construct),
                notified_state: None,
                resume_requested: false,
            },
            fault: None,
            lifecycle_exception: None,
            fresh: true,
        }
    }

    /// First fatal lifecycle exception observed since creation or snapshot restore.
    pub fn lifecycle_exception(&self) -> Option<&LifecycleException> {
        self.lifecycle_exception.as_ref()
    }

    pub fn request_start(&mut self) -> Result<(), MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Paused) {
            return Err(MidletError::InvalidState);
        }
        self.begin(MidletOperation::Start)?;
        self.session.scheduler.mark_ui_started();
        // MIDP 2.0 package lifecycle: Active immediately before startApp.
        self.lifecycle.state = Some(MidletState::Active);
        self.lifecycle.resume_requested = false;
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

    pub(super) fn check_request(&self) -> Result<(), MidletError> {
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
        self.lifecycle.notified_state = None;
        Ok(())
    }

    /// Pauses VM execution independently of the MIDlet's lifecycle state.
    pub fn pause(&mut self) {
        self.fresh = false;
        self.session.pause();
    }

    pub fn resume(&mut self) {
        self.session.resume();
    }

    pub fn step(&mut self) -> Result<SchedulerStep, MidletError> {
        self.fresh = false;
        self.check_fault()?;
        if self.session.is_paused() {
            return Ok(SchedulerStep::Paused);
        }
        if self.finished() {
            return Ok(SchedulerStep::Complete);
        }
        let step = self.session.step_inner(Some(&mut self.lifecycle));
        if let SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) =
            step
        {
            return self.fail(MidletFault::Execution(failure));
        }
        self.reconcile()?;
        Ok(step)
    }

    pub fn is_painting(&self) -> bool {
        self.session.is_painting()
    }

    pub fn run(&mut self, budget: usize) -> Result<SchedulerRunStop, MidletError> {
        self.fresh = false;
        self.check_fault()?;
        if self.session.is_paused() {
            return Ok(SchedulerRunStop::Paused);
        }
        if self.finished() {
            return Ok(SchedulerRunStop::Complete);
        }
        let stop = self.session.run_inner(budget, Some(&mut self.lifecycle));
        self.finish_run(stop)
    }

    pub fn drive(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
    ) -> Result<SchedulerRunStop, MidletError> {
        self.fresh = false;
        self.check_fault()?;
        if self.finished() && !self.session.is_paused() {
            return Ok(SchedulerRunStop::Complete);
        }
        let stop = self
            .session
            .drive_inner(elapsed_nanos, budget, Some(&mut self.lifecycle))
            .map_err(MidletError::Timeline)?;
        if stop == SchedulerRunStop::Paused {
            return Ok(stop);
        }
        self.finish_run(stop)
    }

    pub(super) fn finished(&self) -> bool {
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
        let Some(id) = scheduler.thread_id_at(0) else {
            return self.fail(MidletFault::InvalidCompletion);
        };
        let Some(outcome) = scheduler.thread_terminal_outcome(id) else {
            return Ok(());
        };
        if self.lifecycle.notified_state == Some(MidletState::Destroyed) {
            match outcome {
                SchedulerTerminalOutcome::ReturnedVoid => {}
                SchedulerTerminalOutcome::Uncaught(object) => {
                    let Some((name, _)) = scheduler.launch_method_signature(0) else {
                        return self.fail(MidletFault::InvalidCompletion);
                    };
                    if !notification_exception_supported(scheduler, name, object) {
                        return self.fail(MidletFault::UnsupportedException(object));
                    }
                }
                _ => return self.fail(MidletFault::InvalidCompletion),
            }
            self.lifecycle.pending = None;
            self.session.stop_audio();
            return Ok(());
        }
        // Cleanup reuses the lifecycle thread. Copy evidence before begin() replaces
        // its terminal outcome, and never replace the original cause during cleanup.
        let mut record_exception = || {
            if self.lifecycle_exception.is_some() {
                return;
            }
            if let Some(ex) = scheduler.thread_uncaught_exception(id) {
                self.lifecycle_exception = Some(LifecycleException {
                    operation,
                    exception_class: scheduler
                        .object_class_name(ex)
                        .map(|name| String::from_utf8_lossy(name).into_owned())
                        .or_else(|| scheduler.exception_class_name(ex).map(str::to_owned)),
                    exception_message: scheduler.throwable_message_string(ex),
                    frames: scheduler
                        .throwable_trace(ex)
                        .unwrap_or_default()
                        .iter()
                        .rev()
                        .take(24)
                        .copied()
                        .collect(),
                });
            }
        };
        let state = match outcome {
            SchedulerTerminalOutcome::ReturnedVoid => match operation {
                MidletOperation::Construct | MidletOperation::Pause => MidletState::Paused,
                MidletOperation::Start => {
                    self.lifecycle.notified_state.unwrap_or(MidletState::Active)
                }
                MidletOperation::Destroy { .. } => MidletState::Destroyed,
            },
            SchedulerTerminalOutcome::Uncaught(object) => match operation {
                MidletOperation::Construct => {
                    record_exception();
                    MidletState::Destroyed
                }
                MidletOperation::Start if scheduler.is_midlet_state_change_exception(object) => {
                    MidletState::Paused
                }
                MidletOperation::Destroy { unconditional }
                    if scheduler.is_midlet_state_change_exception(object) =>
                {
                    let prior = self.lifecycle.state.ok_or(MidletError::InvalidState)?;
                    if unconditional {
                        MidletState::Destroyed
                    } else {
                        prior
                    }
                }
                MidletOperation::Destroy { .. } if scheduler.is_runtime_exception(object) => {
                    record_exception();
                    MidletState::Destroyed
                }
                MidletOperation::Start | MidletOperation::Pause
                    if scheduler.is_runtime_exception(object) =>
                {
                    record_exception();
                    self.lifecycle.state = Some(MidletState::Destroyed);
                    self.lifecycle.resume_requested = false;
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
                _ => {
                    record_exception();
                    return self.fail(MidletFault::UnsupportedException(object));
                }
            },
            _ => return self.fail(MidletFault::InvalidCompletion),
        };
        self.lifecycle.state = Some(state);
        self.lifecycle.pending = None;
        if state == MidletState::Destroyed {
            self.session.stop_audio();
            self.lifecycle.notified_state = None;
            self.lifecycle.resume_requested = false;
        }
        Ok(())
    }

    pub(super) fn check_fault(&self) -> Result<(), MidletError> {
        self.fault
            .map_or(Ok(()), |fault| Err(MidletError::Fault(fault)))
    }

    fn fail<T>(&mut self, fault: MidletFault) -> Result<T, MidletError> {
        self.session.stop_audio();
        self.fault = Some(fault);
        Err(MidletError::Fault(fault))
    }
}

fn notification_exception_supported(
    scheduler: &SchedulerMachine,
    name: &[u8],
    object: ObjectId,
) -> bool {
    name == b"<init>"
        || scheduler.is_runtime_exception(object)
        || matches!(name, b"startApp" | b"destroyApp")
            && scheduler.is_midlet_state_change_exception(object)
}
