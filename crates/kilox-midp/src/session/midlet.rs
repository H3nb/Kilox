// SPDX-License-Identifier: GPL-3.0-only
//! Single-MIDlet lifecycle control for the local bootstrap subset.

#[cfg(feature = "fs")]
use super::RecordSlot;
use super::{
    CallbackArgument, DeviceProfile, HeadlessSession, HttpTransport, PlatformRequest,
    PlatformRequestError, PlatformRequestPolicy, RecordSlotError, RecordStorage, SessionError,
    SpeedError, TimelineError,
};
use super::{MidletHeapLimits, MidletHeapProfile};
use crate::archive::ArchiveLimits;
use crate::descriptor::{
    open_standalone_suite_archive_with_limits, ApplicationDescriptor, DescriptorError,
    PackageMatchError, SUITE_IDENTITY,
};
use crate::execution::{
    ExecutionError, HostObjectHandle, MidletNotification, ObjectId, SchedulerActivationError,
    SchedulerFailure, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};
use crate::surface::Surface;

/// Package and guest heap limits chosen by the host for a MIDlet.
#[derive(Debug, Default, Clone, Copy)]
pub struct MidletLimits {
    pub archive: ArchiveLimits,
    pub heap: MidletHeapLimits,
}

impl MidletLimits {
    /// Admission policy shared by desktop and the embedding facade.
    pub fn frontend_defaults() -> Self {
        Self {
            archive: ArchiveLimits {
                archive_bytes: 64 * 1024 * 1024,
                expanded_bytes: 256 * 1024 * 1024,
                ..ArchiveLimits::default()
            },
            heap: MidletHeapProfile::Large.into(),
        }
    }
}

impl From<MidletHeapProfile> for MidletLimits {
    fn from(profile: MidletHeapProfile) -> Self {
        Self {
            heap: profile.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletState {
    Paused,
    Active,
    Destroyed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletOperation {
    Construct,
    Start,
    Pause,
    Destroy { unconditional: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletFault {
    Execution(SchedulerFailure),
    UnsupportedException(ObjectId),
    Activation(SchedulerActivationError),
    InvalidCompletion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletPackageError {
    Descriptor(DescriptorError),
    Match(PackageMatchError),
    MissingAttribute(&'static str),
    UnsupportedConfiguration,
    UnsupportedProfile,
    UnsupportedRuntimeEnvironment,
    InvalidEntryNumber,
    MissingEntry(u16),
    InvalidEntry(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletError {
    Package(MidletPackageError),
    Session(SessionError),
    Timeline(TimelineError),
    Activation(SchedulerActivationError),
    InvalidState,
    TransitionPending,
    Fault(MidletFault),
}

#[derive(Clone, Copy)]
pub(super) struct Lifecycle {
    pub(super) state: Option<MidletState>,
    pub(super) pending: Option<MidletOperation>,
    pub(super) notified_state: Option<MidletState>,
    pub(super) resume_requested: bool,
}

impl Lifecycle {
    pub(super) fn notify(&mut self, notification: MidletNotification) {
        if self.state == Some(MidletState::Destroyed) {
            return;
        }
        match notification {
            MidletNotification::Paused if self.state == Some(MidletState::Active) => {
                self.state = Some(MidletState::Paused);
                self.notified_state = Some(MidletState::Paused);
            }
            MidletNotification::Destroyed => {
                self.state = Some(MidletState::Destroyed);
                self.notified_state = Some(MidletState::Destroyed);
                self.resume_requested = false;
            }
            MidletNotification::ResumeRequested => self.resume_requested = true,
            MidletNotification::Paused => {}
        }
    }
}

fn trim_attribute(value: &str) -> &str {
    value.trim_matches([' ', '\t'])
}

fn package_midlet_class(entry: &str) -> Option<&str> {
    let mut fields = entry.split(',').map(trim_attribute);
    let name = fields.next()?;
    let _icon = fields.next()?;
    let class = fields.next()?;
    if name.is_empty() || fields.next().is_some() {
        return None;
    }
    let identifier_start = |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$');
    class
        .split('.')
        .all(|component| {
            let mut bytes = component.bytes();
            bytes.next().is_some_and(identifier_start)
                && bytes.all(|byte| identifier_start(byte) || byte.is_ascii_digit())
        })
        .then_some(class)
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
    pub(super) lifecycle: Lifecycle,
    pub(super) fault: Option<MidletFault>,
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
        match config {
            None if descriptor.is_none() => {}
            None => {
                return Err(MidletError::Package(PackageError::MissingAttribute(
                    "MicroEdition-Configuration",
                )));
            }
            Some(value)
                if value.eq_ignore_ascii_case("CLDC-1.0")
                    || value.eq_ignore_ascii_case("CLDC-1.1")
                    || value.eq_ignore_ascii_case("CLDC-1.1.1")
                    || value.eq_ignore_ascii_case("CLDC 1.0")
                    || value.eq_ignore_ascii_case("CLDC 1.1") => {}
            Some(_) => return Err(MidletError::Package(PackageError::UnsupportedConfiguration)),
        }
        let profile = attribute("MicroEdition-Profile").filter(|value| !value.is_empty());
        match profile {
            None if descriptor.is_none() => {}
            None => {
                return Err(MidletError::Package(PackageError::MissingAttribute(
                    "MicroEdition-Profile",
                )));
            }
            Some(value)
                if value.eq_ignore_ascii_case("MIDP-1.0")
                    || value.eq_ignore_ascii_case("MIDP-2.0")
                    || value.eq_ignore_ascii_case("MIDP 1.0")
                    || value.eq_ignore_ascii_case("MIDP 2.0") => {}
            Some(value)
                if value.eq_ignore_ascii_case("MIDP-2.1")
                    || value.eq_ignore_ascii_case("MIDP 2.1") =>
            {
                // JSR 118 MR2 change 22 defines MIDP.CLDC as the implicit environment.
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
        }
    }

    /// Requests an AMS foreground change at the next UI event boundary.
    /// This does not invoke MIDlet pause/start hooks; system-screen occlusion is outside this slice.
    pub fn set_foreground(&mut self, foreground: bool) -> Result<(), MidletError> {
        self.check_fault()?;
        self.session
            .set_foreground(foreground)
            .map_err(MidletError::Activation)
    }

    /// Read-only access prevents bypassing lifecycle ordering through raw hooks.
    pub fn session(&self) -> &HeadlessSession {
        &self.session
    }

    /// Synchronizes the working raster and returns its logical pixels.
    pub fn read_surface(&mut self) -> Result<&Surface, ExecutionError> {
        self.session.read_surface()
    }

    /// Explicitly resolves the completed frame for CPU consumers such as PPM export.
    pub fn read_presented_surface(&mut self) -> Result<Option<&Surface>, ExecutionError> {
        self.session.read_presented_surface()
    }

    /// Releases live MIDI backlog through each synthesizer's delivered sequence.
    pub fn acknowledge_midi_delivery(&mut self, delivered: impl FnMut(HostObjectHandle) -> u64) {
        self.session.acknowledge_midi_delivery(delivered);
    }

    /// Forwards a terminal decoder failure for a compressed voice published by this MIDlet.
    pub fn report_audio_playback_failure(
        &mut self,
        player: HostObjectHandle,
    ) -> Result<bool, ExecutionError> {
        if self.state() == Some(MidletState::Destroyed) {
            return Ok(false);
        }
        self.session.report_audio_playback_failure(player)
    }

    /// Attaches an explicit HTTP adapter for guest GCF requests.
    pub fn set_http_transport<T: HttpTransport + 'static>(&mut self, transport: T) {
        self.session.set_http_transport(transport);
    }

    /// Removes the adapter. Buffered guest responses remain usable.
    pub fn clear_http_transport(&mut self) {
        self.session.clear_http_transport();
    }

    pub fn set_platform_request_policy<P: PlatformRequestPolicy + 'static>(&mut self, policy: P) {
        self.session.set_platform_request_policy(policy);
    }

    pub fn clear_platform_request_policy(&mut self) {
        self.session.clear_platform_request_policy();
    }

    /// Attaches an optional host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback<F: kilox_host::DeviceFeedback + 'static>(&mut self, feedback: F) {
        self.session.set_device_feedback(feedback);
    }

    /// Attaches a boxed host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback_box(&mut self, feedback: Box<dyn kilox_host::DeviceFeedback>) {
        self.session.set_device_feedback_box(feedback);
    }

    /// Removes the attached device feedback callback.
    pub fn clear_device_feedback(&mut self) {
        self.session.clear_device_feedback();
    }

    /// Attaches an optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard<C: kilox_host::HostClipboard + 'static>(&mut self, clipboard: C) {
        self.session.set_clipboard(clipboard);
    }

    /// Attaches a boxed host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard_box(&mut self, clipboard: Box<dyn kilox_host::HostClipboard>) {
        self.session.set_clipboard_box(clipboard);
    }

    /// Removes the attached host clipboard callback.
    pub fn clear_clipboard(&mut self) {
        self.session.clear_clipboard();
    }

    /// Attaches an explicit virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub fn set_vfs<V: kilox_host::VirtualFileSystem + 'static>(&mut self, vfs: V) {
        self.session.set_vfs(vfs);
    }

    /// Attaches a boxed virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub fn set_vfs_box(&mut self, vfs: Box<dyn kilox_host::VirtualFileSystem>) {
        self.session.set_vfs_box(vfs);
    }

    /// Removes the attached virtual filesystem.
    pub fn clear_vfs(&mut self) {
        self.session.clear_vfs();
    }

    /// Returns a shared reference to the attached virtual filesystem, if any.
    pub fn vfs(&self) -> Option<&dyn kilox_host::VirtualFileSystem> {
        self.session.vfs()
    }

    /// Returns a mutable reference to the attached virtual filesystem, if any.
    pub fn vfs_mut(&mut self) -> Option<&mut dyn kilox_host::VirtualFileSystem> {
        self.session.vfs_mut()
    }

    pub fn pending_platform_request(&self) -> Option<&PlatformRequest> {
        self.session.pending_platform_request()
    }

    /// Records the host's explicit accept/decline decision for the latest
    /// after-exit request. Concurrent requests are handed to the attached host
    /// policy during the guest call and are resolved by that host adapter.
    /// Only an accepted after-exit request is returned for host-side handling;
    /// the VM never dispatches an external action.
    pub fn acknowledge_platform_request(
        &mut self,
        sequence: u64,
        accepted: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        self.session
            .acknowledge_platform_request(sequence, accepted, self.finished())
    }

    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.session.set_renderer_3d(renderer);
    }

    /// Attaches a durable host record storage backend to this MIDlet session.
    pub fn attach_record_storage(
        &mut self,
        storage: Box<dyn RecordStorage>,
    ) -> Result<bool, RecordSlotError> {
        self.session.attach_record_storage(storage)
    }

    /// Attaches a durable host record slot to this MIDlet session.
    #[cfg(feature = "fs")]
    pub fn attach_record_slot(&mut self, slot: RecordSlot) -> Result<bool, RecordSlotError> {
        self.session.attach_record_slot(slot)
    }

    /// SHA-256 digest identifying this suite package for host-side save storage.
    pub fn package_digest(&self) -> &[u8; 32] {
        self.session.package_digest()
    }

    /// Ordinary construction has no reported state. A constructor may notify
    /// destruction before returning.
    pub fn state(&self) -> Option<MidletState> {
        self.lifecycle.state
    }

    pub fn pending_operation(&self) -> Option<MidletOperation> {
        self.lifecycle.pending
    }

    /// A guest request for a future AMS activation; it does not start a hook.
    pub fn resume_requested(&self) -> bool {
        self.lifecycle.resume_requested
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
        self.lifecycle.notified_state = None;
        Ok(())
    }

    /// Pauses VM execution independently of the MIDlet's lifecycle state.
    pub fn pause(&mut self) {
        self.session.pause();
    }

    pub fn resume(&mut self) {
        self.session.resume();
    }

    /// Activates a command on the current foreground Canvas, Form, List or Alert.
    pub fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .activate_command(displayable, command)
            .map_err(MidletError::Activation)
    }

    /// Commits user text in a TextField on the foreground Form of an active MIDlet.
    pub fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .edit_text_field(field, text)
            .map_err(MidletError::Activation)
    }

    /// Commits user text in the foreground TextBox of an active MIDlet.
    pub fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .edit_text_box(text_box, text)
            .map_err(MidletError::Activation)
    }

    /// Updates an interactive definite Gauge on the foreground Form of an active MIDlet.
    pub fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .set_gauge_value(gauge, value)
            .map_err(MidletError::Activation)
    }

    /// Updates a DateField on the foreground Form of an active MIDlet.
    pub fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .edit_date_field(date_field, millis)
            .map_err(MidletError::Activation)
    }

    /// Commits a selection on the foreground Form of an active MIDlet.
    pub fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .select_choice(group, index, selected)
            .map_err(MidletError::Activation)
    }

    /// Performs the select action on an element in the active MIDlet's foreground List.
    pub fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), MidletError> {
        self.check_request()?;
        if self.state() != Some(MidletState::Active) {
            return Err(MidletError::InvalidState);
        }
        self.session
            .select_list_element(list, index)
            .map_err(MidletError::Activation)
    }

    /// Queues logical key input; emulator pause preserves it without delivery.
    pub fn enqueue_input(&mut self, input: super::TimedInput) -> Result<(), TimelineError> {
        self.session.enqueue_input(input)
    }

    /// Queues a host pointer event on the same virtual timeline as keys.
    pub fn enqueue_pointer(
        &mut self,
        at_nanos: u64,
        input: super::PointerInput,
    ) -> Result<(), TimelineError> {
        self.session.enqueue_pointer(at_nanos, input)
    }

    /// Queues a host multi-touch pointer event on the same virtual timeline as keys and pointers.
    pub fn enqueue_multi_pointer(
        &mut self,
        at_nanos: u64,
        input: super::MultiPointerInput,
    ) -> Result<(), TimelineError> {
        self.session.enqueue_multi_pointer(at_nanos, input)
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

    /// Sets the device identity before running or restoring guest code.
    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.session.set_device_profile(profile);
    }

    /// Reports whether the host delivers held-key repeat events.
    pub fn set_key_repeat_supported(&mut self, supported: bool) {
        self.session.set_key_repeat_supported(supported);
    }

    /// Sets the MIDP locale before running the constructor or lifecycle methods.
    pub fn set_locale(&mut self, value: Option<&str>) -> Result<(), SessionError> {
        self.session.set_locale(value)
    }

    /// Declares whether the host can render AAC voices. Set before guest execution.
    pub fn set_aac_playback_supported(&mut self, supported: bool) {
        self.session.set_aac_playback_supported(supported);
    }

    /// Supplies a Unix wall-clock sample independently of guest timer pacing.
    pub fn set_wall_clock_millis(&mut self, unix_millis: i64) {
        self.session.set_wall_clock_millis(unix_millis);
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
        let state = match outcome {
            SchedulerTerminalOutcome::ReturnedVoid => match operation {
                MidletOperation::Construct | MidletOperation::Pause => MidletState::Paused,
                MidletOperation::Start => {
                    self.lifecycle.notified_state.unwrap_or(MidletState::Active)
                }
                MidletOperation::Destroy { .. } => MidletState::Destroyed,
            },
            SchedulerTerminalOutcome::Uncaught(object) => match operation {
                MidletOperation::Construct => MidletState::Destroyed,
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
                    MidletState::Destroyed
                }
                MidletOperation::Start | MidletOperation::Pause
                    if scheduler.is_runtime_exception(object) =>
                {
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
                _ => return self.fail(MidletFault::UnsupportedException(object)),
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

    fn check_fault(&self) -> Result<(), MidletError> {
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
