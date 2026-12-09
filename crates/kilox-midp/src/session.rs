// SPDX-License-Identifier: GPL-3.0-only
//! Experimental session state for a closed package and deterministic host boundary.

mod device;
mod inspect;
mod locale;
mod midlet;
pub use crate::execution::{MidletHeapLimits, MidletHeapProfile};
pub use device::DeviceProfile;
mod pacing;
mod record_slot;
mod resource_streams;
mod snapshot;
mod timeline;
mod trace;
mod wall_clock;
pub use crate::execution::{CallbackArgument, CallbackEntry};
pub use kilox_host::InputEvent;
pub use kilox_host::{
    DeviceFeedback, HostClipboard, HttpRequest, HttpResponse, HttpTransport, HttpTransportError,
    PlatformRequest, PlatformRequestDisposition, PlatformRequestError, PlatformRequestPolicy,
    RecordStorage, RecordStorageError,
};
pub use kilox_vm::records::{RecordError, SessionRecords};
pub use midlet::{
    MidletError, MidletFault, MidletLimits, MidletOperation, MidletPackageError, MidletRuntime,
    MidletState,
};
pub use pacing::SpeedError;
#[cfg(feature = "fs")]
pub use record_slot::RecordSlot;
pub use record_slot::RecordSlotError;
pub use resource_streams::ResourceStreamError;
pub use timeline::{
    KeyInput, MultiPointerInput, PointerInput, SessionTimeline, TimedInput, TimelineError,
};

use std::borrow::Cow;

use sha2::{Digest, Sha256};

use crate::archive::{
    ArchiveError, ManifestError, ManifestMain, OwnedPackageArchive, PackageArchive,
};
use crate::descriptor::{AppProperties, ApplicationDescriptor};
use crate::execution::{
    ExecutionError, HostBindingError, HostEventError, HostIdentityProvider, HostObjectHandle,
    HostTerminalOutcome, HostToken, IntProgram, MidletNotification, PackageProgramError,
    PrepareError, RmsMutation, RmsServiceError, SchedulerActivationError, SchedulerMachine,
    SchedulerRunStop, SchedulerStep, SessionCallOutcome, SessionService, SessionServiceHandler,
    MAX_VIRTUAL_NANOS,
};
use crate::surface::{Point, Rect, Surface};
use pacing::Pacing;
use resource_streams::ResourceStreams;
use wall_clock::WallClock;

const MAX_PLATFORM_REQUEST_UNITS: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionError {
    Archive(ArchiveError),
    Manifest(ManifestError),
    Program(PackageProgramError),
    Scheduler(PrepareError),
    InvalidLocale,
}

/// One bounded HTTP request issued by a guest `HttpConnection`.
///
/// An isolated scheduler, raster, records and input timeline backed by one JAR.
///
/// Package reads and raster operations are available to the embedding host.
/// The scheduler runs the explicitly selected roots in their supplied order.
pub struct HeadlessSession {
    archive: OwnedPackageArchive,
    package_digest: [u8; 32],
    app_properties: AppProperties,
    device_profile: DeviceProfile,
    key_repeat_supported: bool,
    locale: Option<String>,
    aac_playback_supported: Option<bool>,
    scheduler: SchedulerMachine,
    surface: Option<Surface>,
    records: SessionRecords,
    record_storage: Option<Box<dyn RecordStorage>>,
    timeline: SessionTimeline,
    wall_clock: Option<WallClock>,
    streams: ResourceStreams,
    http_transport: Option<Box<dyn HttpTransport + Send>>,
    platform_request_policy: Option<Box<dyn PlatformRequestPolicy + Send>>,
    device_feedback: Option<Box<dyn kilox_host::DeviceFeedback>>,
    host_clipboard: Option<Box<dyn kilox_host::HostClipboard>>,
    pending_platform_request: Option<PlatformRequest>,
    next_platform_request_sequence: u64,
    pacing: Pacing,
    paused: bool,
}

impl HeadlessSession {
    pub fn new(
        jar: &[u8],
        roots: &[(&[u8], &[u8], &[u8])],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::new_with_callbacks(jar, roots, &[], surface)
    }

    /// Prepare public or protected instance methods for later host activation.
    ///
    /// Each entry resolves on its concrete receiver class, including inherited
    /// methods. The order of entries has no effect. Only `roots` run at launch.
    pub fn new_with_callbacks(
        jar: &[u8],
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        let archive = OwnedPackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_session_bundle_from_archive_with_classlibs(
            &archive.as_archive(),
            roots,
            callbacks,
            &crate::midp_classlib_bundles(),
        )
        .map_err(SessionError::Program)?;
        Self::from_archive(archive, program, surface)
    }

    /// Start a session at the named class's public no-argument constructor.
    ///
    /// The constructor runs under the scheduler budget. The launch receiver
    /// is available after it returns successfully. Callbacks are prepared as in
    /// `new_with_callbacks`.
    pub fn new_for_class(
        jar: &[u8],
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        let archive = OwnedPackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_constructor_bundle_from_archive_with_classlibs(
            &archive.as_archive(),
            receiver_class,
            callbacks,
            &crate::midp_classlib_bundles(),
        )
        .map_err(SessionError::Program)?;
        Self::from_archive(archive, program, surface)
    }

    /// Constructs one MIDlet subclass and prepares its three lifecycle hooks.
    /// Provides bootstrap construction and explicit hook activation. Use
    /// `MidletRuntime` to order lifecycle requests and supply notification
    /// state. A raw session cannot execute a non-null notification without
    /// that AMS context. Other MIDlet methods require further implementation.
    pub fn new_for_midlet(
        jar: &[u8],
        receiver_class: &[u8],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::new_for_midlet_with_limits(jar, receiver_class, surface, MidletLimits::default())
    }

    pub(crate) fn new_for_midlet_with_limits(
        jar: &[u8],
        receiver_class: &[u8],
        surface: Surface,
        limits: MidletLimits,
    ) -> Result<Self, SessionError> {
        let archive = OwnedPackageArchive::open_with_limits(jar, limits.archive)
            .map_err(SessionError::Archive)?;
        let borrowed = archive.as_archive();
        let program = IntProgram::prepare_midlet_bundle_from_archive_with_classlibs(
            &borrowed,
            receiver_class,
            &crate::midp_classlib_bundles(),
        )
        .map_err(SessionError::Program)?;
        let app_properties = if program.uses_midlet_app_property() {
            borrowed
                .manifest_main()
                .map_err(SessionError::Manifest)?
                .as_ref()
                .map(|manifest| AppProperties::new(manifest, None))
                .unwrap_or_default()
        } else {
            AppProperties::default()
        };
        Self::from_midlet_program(archive, program, surface, limits.heap, app_properties)
    }

    fn from_midlet_archive(
        archive: PackageArchive<'_>,
        receiver_class: &[u8],
        surface: Surface,
        heap_limits: MidletHeapLimits,
        manifest: &ManifestMain,
        descriptor: Option<&ApplicationDescriptor<'_>>,
    ) -> Result<Self, SessionError> {
        let program = IntProgram::prepare_midlet_bundle_from_archive_with_classlibs(
            &archive,
            receiver_class,
            &crate::midp_classlib_bundles(),
        )
        .map_err(SessionError::Program)?;
        let app_properties = if program.uses_midlet_app_property() {
            AppProperties::new(manifest, descriptor)
        } else {
            AppProperties::default()
        };
        let owned = OwnedPackageArchive::from_borrowed(archive);
        Self::from_midlet_program(owned, program, surface, heap_limits, app_properties)
    }

    fn from_midlet_program(
        archive: OwnedPackageArchive,
        program: IntProgram,
        surface: Surface,
        heap_limits: MidletHeapLimits,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let mut session =
            Self::from_archive_with_limits(archive, program, surface, heap_limits, app_properties)?;
        session
            .scheduler
            .set_quantum(crate::execution::MIDLET_SCHEDULER_QUANTUM);
        Ok(session)
    }

    fn from_archive(
        archive: OwnedPackageArchive,
        program: IntProgram,
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::from_archive_with_limits(
            archive,
            program,
            surface,
            MidletHeapLimits::default(),
            AppProperties::default(),
        )
    }

    fn from_archive_with_limits(
        archive: OwnedPackageArchive,
        program: IntProgram,
        surface: Surface,
        heap_limits: MidletHeapLimits,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let mut scheduler = SchedulerMachine::new_with_heap_limits(program, heap_limits)
            .map_err(SessionError::Scheduler)?;
        let surface = scheduler.configure_ui(surface);
        let wall_clock = scheduler
            .uses_current_time_millis()
            .then(|| WallClock::at(0));
        let package_digest: [u8; 32] = Sha256::digest(archive.bytes()).into();
        Ok(Self {
            archive,
            package_digest,
            app_properties,
            device_profile: DeviceProfile::default(),
            key_repeat_supported: true,
            locale: None,
            aac_playback_supported: None,
            scheduler,
            surface,
            records: SessionRecords::default(),
            record_storage: None,
            timeline: SessionTimeline::default(),
            wall_clock,
            streams: ResourceStreams::default(),
            http_transport: None,
            platform_request_policy: None,
            device_feedback: None,
            host_clipboard: None,
            pending_platform_request: None,
            next_platform_request_sequence: 1,
            pacing: Pacing::default(),
            paused: false,
        })
    }

    /// Reads a package entry with the archive's bounds and integrity checks.
    pub fn resource(&self, name: &str) -> Result<Option<Cow<'_, [u8]>>, ArchiveError> {
        self.archive.read(name)
    }

    /// Opens a verified JAR entry for guest reads in this session. The returned
    /// positive integer identifies a cursor in the current session timeline.
    pub fn open_resource_stream(&mut self, name: &str) -> Result<i32, ResourceStreamError> {
        let archive = self.archive.as_archive();
        self.streams.open(&archive, name)
    }

    /// Releases an open stream and its share of the expanded byte budget.
    pub fn close_resource_stream(&mut self, handle: i32) -> Result<(), ResourceStreamError> {
        self.streams.close(handle)
    }

    /// Attaches an explicit, synchronous HTTP adapter. No transport is used
    /// unless the embedding calls this method.
    pub fn set_http_transport<T: HttpTransport + 'static>(&mut self, transport: T) {
        self.http_transport = Some(Box::new(transport));
    }

    /// Removes the explicit HTTP adapter. Buffered guest responses remain
    /// usable; an unopened HTTP connection will be denied when it first sends.
    pub fn clear_http_transport(&mut self) {
        self.http_transport = None;
    }

    /// Sets the nonblocking classifier and concurrent-request ingress adapter.
    pub fn set_platform_request_policy<P: PlatformRequestPolicy + 'static>(&mut self, policy: P) {
        if let Some(current) = self.platform_request_policy.as_deref() {
            current.cancel_pending_requests();
        }
        self.platform_request_policy = Some(Box::new(policy));
    }

    /// Removes the platform adapter and cancels unaccepted concurrent prompts.
    /// A deferred after-exit request remains visible and can be declined.
    pub fn clear_platform_request_policy(&mut self) {
        if let Some(policy) = self.platform_request_policy.as_deref() {
            policy.cancel_pending_requests();
        }
        self.platform_request_policy = None;
    }

    /// Attaches an optional host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback<F: kilox_host::DeviceFeedback + 'static>(&mut self, feedback: F) {
        self.device_feedback = Some(Box::new(feedback));
    }

    /// Attaches a boxed host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback_box(&mut self, feedback: Box<dyn kilox_host::DeviceFeedback>) {
        self.device_feedback = Some(feedback);
    }

    /// Removes the attached device feedback callback.
    pub fn clear_device_feedback(&mut self) {
        self.device_feedback = None;
    }

    /// Attaches an optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard<C: kilox_host::HostClipboard + 'static>(&mut self, clipboard: C) {
        self.host_clipboard = Some(Box::new(clipboard));
    }

    /// Attaches a boxed host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard_box(&mut self, clipboard: Box<dyn kilox_host::HostClipboard>) {
        self.host_clipboard = Some(clipboard);
    }

    /// Removes the attached host clipboard callback.
    pub fn clear_clipboard(&mut self) {
        self.host_clipboard = None;
    }

    /// Returns the latest request waiting for MIDlet-suite exit.
    pub fn pending_platform_request(&self) -> Option<&PlatformRequest> {
        self.pending_platform_request.as_ref()
    }

    /// Acknowledges or declines the current request. An accepted request that
    /// must wait for suite exit is retained until the MIDlet has finished.
    pub(crate) fn acknowledge_platform_request(
        &mut self,
        sequence: u64,
        accepted: bool,
        midlet_exited: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        let Some(pending) = self.pending_platform_request.take() else {
            return Err(PlatformRequestError::NoPendingRequest);
        };
        if pending.sequence != sequence {
            self.pending_platform_request = Some(pending);
            return Err(PlatformRequestError::StaleRequest);
        }
        if accepted
            && pending.disposition == PlatformRequestDisposition::AfterMidletExit
            && !midlet_exited
        {
            self.pending_platform_request = Some(pending);
            return Err(PlatformRequestError::MidletNotExited);
        }
        Ok(accepted.then_some(pending))
    }

    /// Activates a visible Canvas, Form, List or Alert command (default Alert returns to previous screen).
    /// Both handles belong to this session; a busy UI reports `ContextStillActive`.
    pub fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.activate_command(displayable, command)
    }

    /// Commits user text in a TextField on the foreground Form.
    ///
    /// Returns true for a change and false if the edit leaves the value intact.
    /// A registered ItemStateListener runs through the same UI lane as other
    /// callbacks. ContextStillActive allows retry at the next UI boundary.
    pub fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_text_field(field, text)
    }

    /// Commits user text into the foreground TextBox.
    pub fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_text_box(text_box, text)
    }

    /// Updates an interactive definite Gauge on the foreground Form.
    pub fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.set_gauge_value(gauge, value)
    }

    /// Updates a DateField on the foreground Form (`None` clears the date).
    pub fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_date_field(date_field, millis)
    }

    /// Commits the user's selected state for an option in a foreground ChoiceGroup.
    ///
    /// Returns true when the option state changes. Exclusive and popup groups
    /// keep one selected element while nonempty. A busy UI allows retry.
    pub fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.select_choice(group, index, selected)
    }

    /// Performs the select action on an element in the foreground List.
    pub fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.select_list_element(list, index)
    }

    /// Sets the host foreground grant at the next UI callback boundary.
    /// A denial remains binding across guest requests. Pausing defers delivery.
    pub fn set_foreground(&mut self, foreground: bool) -> Result<(), SchedulerActivationError> {
        self.scheduler.set_ui_foreground(foreground)
    }

    pub fn scheduler(&self) -> &SchedulerMachine {
        &self.scheduler
    }

    /// Binds callback authority to identities supplied by the embedding.
    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<(), HostBindingError> {
        self.scheduler.bind_host(provider)
    }

    /// Permanently revokes callback delivery to this session.
    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        self.scheduler.retire_host()
    }

    /// Delivers a result to the one context awaiting this request token.
    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        if self.is_paused() {
            return Err(HostEventError::Paused);
        }
        self.scheduler.complete_host_request(token, result)
    }

    /// Terminates the context that owns this pending request.
    pub fn cancel_host_request(&mut self, token: HostToken) -> Result<(), HostEventError> {
        self.terminate_host_request(token, HostTerminalOutcome::Cancelled)
    }

    /// Records a host failure and terminates the context waiting for the request.
    pub fn fail_host_request(&mut self, token: HostToken, code: u16) -> Result<(), HostEventError> {
        self.terminate_host_request(token, HostTerminalOutcome::Failed(code))
    }

    fn terminate_host_request(
        &mut self,
        token: HostToken,
        outcome: HostTerminalOutcome,
    ) -> Result<(), HostEventError> {
        if self.is_paused() {
            return Err(HostEventError::Paused);
        }
        self.scheduler.terminate_host_request(token, outcome)
    }

    /// CPU raster. With a resident backend, use `read_surface` for current pixels.
    #[allow(clippy::expect_used)] // INVARIANT: session owns `surface` or VM `ui_surface`.
    pub fn surface(&self) -> &Surface {
        self.surface
            .as_ref()
            .unwrap_or_else(|| self.scheduler.ui_surface().expect("UI surface"))
    }

    /// The latest completed display raster, even while a subsequent paint runs.
    /// A GPU-owned or uncached frame is available through `read_presented_surface`.
    pub fn presented_surface(&self) -> Option<&Surface> {
        self.surface
            .as_ref()
            .or_else(|| self.scheduler.presented_ui_surface())
    }

    /// Reads the latest completed logical frame, resolving a resident backend
    /// only when a host explicitly requests CPU pixels.
    pub fn read_presented_surface(&mut self) -> Result<Option<&Surface>, ExecutionError> {
        if let Some(surface) = &self.surface {
            return Ok(Some(surface));
        }
        self.scheduler.read_presented_ui_surface()
    }

    /// Obtains the latest working logical raster, including any current paint.
    pub fn read_surface(&mut self) -> Result<&Surface, ExecutionError> {
        self.scheduler.sync_ui_surface()?;
        Ok(self.surface())
    }

    /// Returns true while a `Canvas.paint(Graphics)` callback is actively executing.
    pub fn is_painting(&self) -> bool {
        self.scheduler.is_painting()
    }

    /// Returns the emulated display brightness requested by the suite, in 0–100.
    pub fn backlight_level(&self) -> Option<u8> {
        self.scheduler.backlight_level()
    }

    /// Borrows the private probe raster. Canvas screens are read-only to hosts;
    /// logical pixels can be changed only through their VM-owned target bindings.
    pub fn surface_mut(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut()
    }

    pub fn records(&self) -> &SessionRecords {
        &self.records
    }

    pub fn records_mut(&mut self) -> &mut SessionRecords {
        &mut self.records
    }

    /// PCM voices at the current virtual clock instant. Copy sample data into
    /// host buffers as needed and reacquire the voices after restoring a session.
    pub fn playing_audio(&self) -> impl Iterator<Item = crate::execution::PlayingAudio<'_>> {
        self.scheduler
            .playing_audio(self.timeline.now_nanos())
            .filter(|_| !self.is_paused())
    }

    /// Active Standard MIDI File streams at the current virtual clock instant.
    pub fn playing_midi(&self) -> impl Iterator<Item = crate::execution::PlayingMidi<'_>> {
        self.scheduler
            .playing_midi(self.timeline.now_nanos())
            .filter(|_| !self.is_paused())
    }

    /// Active compressed MPEG audio (MP3/MP2/MP1) streams at the current virtual clock instant.
    pub fn playing_mp3(&self) -> impl Iterator<Item = crate::execution::PlayingMp3<'_>> {
        self.scheduler
            .playing_mp3(self.timeline.now_nanos())
            .filter(|_| !self.is_paused())
    }

    /// Active compressed AAC (MP4/M4A/3GPP/ADTS) streams at the current virtual clock instant.
    pub fn playing_aac(&self) -> impl Iterator<Item = crate::execution::PlayingAac<'_>> {
        self.scheduler
            .playing_aac(self.timeline.now_nanos())
            .filter(|_| !self.is_paused())
    }

    /// Reports a terminal decoder failure for a previously submitted compressed voice.
    pub fn report_audio_playback_failure(
        &mut self,
        player: HostObjectHandle,
    ) -> Result<bool, ExecutionError> {
        self.scheduler.report_audio_playback_failure(player)
    }

    /// Active real-time MIDIControl / `device://midi` synthesizer event streams.
    pub fn playing_live_midi(&self) -> impl Iterator<Item = crate::execution::PlayingLiveMidi<'_>> {
        self.scheduler
            .playing_live_midi(self.timeline.now_nanos())
            .filter(|_| !self.is_paused())
    }

    /// Releases live MIDI backlog through each synthesizer's delivered sequence.
    pub fn acknowledge_midi_delivery(&mut self, delivered: impl FnMut(HostObjectHandle) -> u64) {
        self.scheduler.acknowledge_midi_delivery(delivered);
    }

    /// SHA-256 package digest used to bind durable host storage (`RecordSlot`).
    pub fn package_digest(&self) -> &[u8; 32] {
        &self.package_digest
    }

    fn stop_audio(&mut self) {
        self.scheduler.stop_audio(self.timeline.now_nanos());
    }

    pub fn timeline(&self) -> &SessionTimeline {
        &self.timeline
    }

    /// Returns the guest Unix wall time when present.
    pub fn wall_clock_millis(&self) -> Option<i64> {
        self.wall_clock.map(WallClock::millis)
    }

    /// Sets the guest Unix wall time without moving the timer or input clock.
    /// The new sample replaces any fractional millisecond carried by the prior one.
    pub fn set_wall_clock_millis(&mut self, unix_millis: i64) {
        self.wall_clock = Some(WallClock::at(unix_millis));
    }

    /// Advances both clocks by an explicit, unscaled delta.
    pub fn advance_time(&mut self, delta_nanos: u64) -> Result<(), TimelineError> {
        if self.paused {
            return Err(TimelineError::Paused);
        }
        self.advance_clocks(delta_nanos, delta_nanos)
    }

    fn advance_clocks(
        &mut self,
        timeline_delta: u64,
        wall_delta: u64,
    ) -> Result<(), TimelineError> {
        let wall_clock = self
            .wall_clock
            .map(|clock| clock.advanced(wall_delta))
            .transpose()?;
        self.timeline.advance(timeline_delta)?;
        self.wall_clock = wall_clock;
        Ok(())
    }

    pub fn enqueue_input(&mut self, input: TimedInput) -> Result<(), TimelineError> {
        self.timeline.enqueue(input)
    }

    /// Queues a pointer event for the visible Canvas at its due time. The host
    /// supplies Canvas-relative logical coordinates and the gesture phase.
    pub fn enqueue_pointer(
        &mut self,
        at_nanos: u64,
        input: PointerInput,
    ) -> Result<(), TimelineError> {
        if self.surface.is_some() {
            return Err(TimelineError::PointerUnavailable);
        }
        self.timeline.enqueue_pointer(at_nanos, input)
    }

    /// Queues a multi-touch pointer event on the same virtual timeline as keys and pointers.
    pub fn enqueue_multi_pointer(
        &mut self,
        at_nanos: u64,
        input: MultiPointerInput,
    ) -> Result<(), TimelineError> {
        if self.surface.is_some() {
            return Err(TimelineError::PointerUnavailable);
        }
        self.timeline.enqueue_multi_pointer(at_nanos, input)
    }

    /// Takes one due input, leaving it queued while paused.
    pub fn pop_ready_input(&mut self) -> Option<TimedInput> {
        if self.paused {
            return None;
        }
        self.timeline.pop_ready()
    }

    /// Stops guest steps, timer and input clock advancement, and event delivery.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn speed_percent(&self) -> u16 {
        self.pacing.percent()
    }

    /// Sets the rate for `drive` from 1% to 1600%. Manual steps and budgets
    /// remain explicit. Changing the rate retains earned fractional credit.
    pub fn set_speed_percent(&mut self, percent: u16) -> Result<(), SpeedError> {
        self.pacing.set_percent(percent)
    }

    /// Advances by a caller-supplied elapsed time and runs a scaled budget.
    /// The timer and input clock scales with the instruction budget. Wall time
    /// advances by the elapsed time at the original rate, including while paused.
    pub fn drive(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
    ) -> Result<SchedulerRunStop, TimelineError> {
        self.drive_inner(elapsed_nanos, budget, None)
    }

    fn drive_inner(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
        midlet: Option<&mut midlet::Lifecycle>,
    ) -> Result<SchedulerRunStop, TimelineError> {
        if self.is_paused() {
            self.advance_clocks(0, elapsed_nanos)?;
            return Ok(SchedulerRunStop::Paused);
        }
        let mut pacing = self.pacing;
        let (delta, budget) = pacing.scale(elapsed_nanos, budget)?;
        self.advance_clocks(delta, elapsed_nanos)?;
        self.pacing = pacing;
        Ok(self.run_inner(budget, midlet))
    }

    /// Dispatches the earliest due input to a host-selected prepared root.
    /// An activation error leaves the input queued. The host can inspect the
    /// key with `ready_input` before selecting a root.
    pub fn dispatch_ready_input(
        &mut self,
        launch_index: usize,
    ) -> Result<Option<(TimedInput, u64)>, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        let Some(input) = self.timeline.ready_input() else {
            return Ok(None);
        };
        let id = self.scheduler.reactivate_root(launch_index)?;
        self.timeline.pop_ready();
        Ok(Some((input, id)))
    }

    /// Starts a prepared instance callback on a completed scheduler slot.
    pub fn activate_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.activate_typed_callback(
            launch_index,
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Selects an exact callback overload from the admitted argument shapes.
    pub fn activate_typed_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler
            .activate_typed_callback(launch_index, receiver, name, argument)
    }

    /// Starts a prepared callback in its own scheduler context on the shared heap.
    /// A finished independent context retains its outcome until retired.
    pub fn spawn_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.spawn_typed_callback(
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Starts an exact callback overload in an independent scheduler context.
    pub fn spawn_typed_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.spawn_callback(receiver, name, argument)
    }

    /// Removes a finished independent context. Its activation ID remains spent.
    pub fn retire_callback(&mut self, thread_id: u64) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.retire_callback(thread_id)
    }

    /// Passes the due key code to the host-selected press or release method.
    /// An activation error preserves the queued input.
    pub fn dispatch_ready_input_to_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        pressed: &[u8],
        released: &[u8],
    ) -> Result<Option<(TimedInput, u64)>, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        let Some(input) = self.timeline.ready_input() else {
            return Ok(None);
        };
        let (name, code) = match input.key {
            KeyInput::Pressed(code) => (pressed, code),
            KeyInput::Released(code) => (released, code),
            _ => {
                self.timeline.pop_ready();
                return Ok(None);
            }
        };
        let id = self.activate_callback(launch_index, receiver, name, Some(code))?;
        self.timeline.pop_ready();
        Ok(Some((input, id)))
    }

    /// Loads committed records from an explicit host storage backend. An empty
    /// backend leaves the collection as-is and returns false. Loading is refused
    /// while guest store handles are open so their state cannot be detached.
    pub fn load_records_from_storage(
        &mut self,
        storage: &dyn RecordStorage,
    ) -> Result<bool, RecordSlotError> {
        if self.record_storage.is_some() {
            return Err(RecordSlotError::AlreadyAttached);
        }
        if self.scheduler.has_open_record_stores() {
            return Err(RecordSlotError::RecordsInUse);
        }
        let Some(records) = record_slot::load_from_storage(storage, &self.package_digest)? else {
            return Ok(false);
        };
        self.records = records;
        Ok(true)
    }

    /// Loads committed records into this session. An empty slot leaves the
    /// collection as-is and returns false. Loading is refused while guest store
    /// handles are open so their state cannot be detached from the records.
    #[cfg(feature = "fs")]
    pub fn load_records_from(&mut self, slot: &RecordSlot) -> Result<bool, RecordSlotError> {
        self.load_records_from_storage(slot)
    }

    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.scheduler.set_renderer_3d(renderer);
    }

    /// Attaches a durable host storage backend, loading its committed state when
    /// present. The backend remains owned by this session until replaced or dropped.
    pub fn attach_record_storage(
        &mut self,
        storage: Box<dyn RecordStorage>,
    ) -> Result<bool, RecordSlotError> {
        if self.scheduler.has_open_record_stores() {
            return Err(RecordSlotError::RecordsInUse);
        }
        let candidate = record_slot::load_from_storage(storage.as_ref(), &self.package_digest)?;
        let loaded = candidate.is_some();
        if let Some(records) = candidate {
            self.records = records;
        }
        self.record_storage = Some(storage);
        Ok(loaded)
    }

    /// Attaches a durable host slot, loading its committed state when present.
    /// The slot remains leased by this session until it is replaced or dropped.
    #[cfg(feature = "fs")]
    pub fn attach_record_slot(&mut self, slot: RecordSlot) -> Result<bool, RecordSlotError> {
        self.attach_record_storage(Box::new(slot))
    }

    /// Commits the current records to an explicit host storage backend.
    pub fn save_records_to_storage(
        &self,
        storage: &mut dyn RecordStorage,
    ) -> Result<(), RecordSlotError> {
        record_slot::save_to_storage(storage, &self.package_digest, &self.records)
    }

    /// Commits the current records independently of scheduler and pixel state.
    #[cfg(feature = "fs")]
    pub fn save_records_to(&self, slot: &mut RecordSlot) -> Result<(), RecordSlotError> {
        self.save_records_to_storage(slot)
    }

    pub fn step(&mut self) -> SchedulerStep {
        self.step_inner(None)
    }

    fn step_inner(&mut self, midlet: Option<&mut midlet::Lifecycle>) -> SchedulerStep {
        if self.is_paused() {
            return SchedulerStep::Paused;
        }
        let archive = self.archive.as_archive();
        let mut services = ServiceState {
            surface: self.surface.as_mut(),
            records: &mut self.records,
            record_storage: &mut self.record_storage,
            package_digest: &self.package_digest,
            app_properties: &self.app_properties,
            device_profile: self.device_profile,
            key_repeat_supported: self.key_repeat_supported,
            locale: self.locale.as_deref().unwrap_or(locale::DEFAULT_LOCALE),
            aac_playback_supported: self.aac_playback_supported,
            archive: &archive,
            streams: &mut self.streams,
            timeline: &mut self.timeline,
            wall_clock: self.wall_clock,
            http_transport: self.http_transport.as_deref_mut(),
            platform_request_policy: self.platform_request_policy.as_deref(),
            device_feedback: self.device_feedback.as_deref(),
            host_clipboard: self.host_clipboard.as_deref(),
            pending_platform_request: &mut self.pending_platform_request,
            next_platform_request_sequence: &mut self.next_platform_request_sequence,
            midlet,
        };
        self.scheduler.step_with_session(Some(&mut services))
    }

    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_inner(budget, None)
    }

    fn run_inner(
        &mut self,
        budget: usize,
        midlet: Option<&mut midlet::Lifecycle>,
    ) -> SchedulerRunStop {
        if self.is_paused() {
            return SchedulerRunStop::Paused;
        }
        let archive = self.archive.as_archive();
        let mut services = ServiceState {
            surface: self.surface.as_mut(),
            records: &mut self.records,
            record_storage: &mut self.record_storage,
            package_digest: &self.package_digest,
            app_properties: &self.app_properties,
            device_profile: self.device_profile,
            key_repeat_supported: self.key_repeat_supported,
            locale: self.locale.as_deref().unwrap_or(locale::DEFAULT_LOCALE),
            aac_playback_supported: self.aac_playback_supported,
            archive: &archive,
            streams: &mut self.streams,
            timeline: &mut self.timeline,
            wall_clock: self.wall_clock,
            http_transport: self.http_transport.as_deref_mut(),
            platform_request_policy: self.platform_request_policy.as_deref(),
            device_feedback: self.device_feedback.as_deref(),
            host_clipboard: self.host_clipboard.as_deref(),
            pending_platform_request: &mut self.pending_platform_request,
            next_platform_request_sequence: &mut self.next_platform_request_sequence,
            midlet,
        };
        self.scheduler.run_with_session(budget, &mut services)
    }

    /// Sets the device identity used by guest system property queries.
    /// Call before running or restoring guest code.
    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.device_profile = profile;
    }

    /// Reports whether the host delivers held-key repeat events.
    pub fn set_key_repeat_supported(&mut self, supported: bool) {
        self.key_repeat_supported = supported;
    }

    /// Sets the MIDP locale before guest execution. Missing or blank values use `en-US`.
    /// Locale codes use ASCII letters and optional variant segments use ASCII alphanumerics.
    pub fn set_locale(&mut self, value: Option<&str>) -> Result<(), SessionError> {
        self.locale = locale::normalize(value)?;
        Ok(())
    }

    /// Declares whether the host can render AAC voices. Set before guest execution.
    pub fn set_aac_playback_supported(&mut self, supported: bool) {
        self.aac_playback_supported = Some(supported);
    }
}

struct ServiceState<'a, 'jar, 'transport> {
    surface: Option<&'a mut Surface>,
    records: &'a mut SessionRecords,
    record_storage: &'a mut Option<Box<dyn RecordStorage>>,
    package_digest: &'a [u8; 32],
    app_properties: &'a AppProperties,
    device_profile: DeviceProfile,
    key_repeat_supported: bool,
    locale: &'a str,
    aac_playback_supported: Option<bool>,
    archive: &'a PackageArchive<'jar>,
    streams: &'a mut ResourceStreams,
    timeline: &'a mut SessionTimeline,
    wall_clock: Option<WallClock>,
    http_transport: Option<&'transport mut (dyn HttpTransport + Send + 'static)>,
    platform_request_policy: Option<&'a (dyn PlatformRequestPolicy + Send + 'static)>,
    device_feedback: Option<&'a (dyn kilox_host::DeviceFeedback + 'static)>,
    host_clipboard: Option<&'a (dyn kilox_host::HostClipboard + 'static)>,
    pending_platform_request: &'a mut Option<PlatformRequest>,
    next_platform_request_sequence: &'a mut u64,
    midlet: Option<&'a mut midlet::Lifecycle>,
}

fn apply_rms_mutation(
    records: &mut SessionRecords,
    mutation: RmsMutation<'_>,
) -> Result<Option<u32>, RecordError> {
    match mutation {
        RmsMutation::Create(store) => records.create_store(store).map(|_| None),
        RmsMutation::DeleteStore(store) => records.delete_store(store).map(|_| None),
        RmsMutation::Add(store, payload) => records.add_record(store, payload).map(Some),
        RmsMutation::Set(store, id, payload) => {
            records.set_record(store, id, payload).map(|()| None)
        }
        RmsMutation::DeleteRecord(store, id) => records.delete_record(store, id).map(|()| None),
    }
}

impl SessionServiceHandler for ServiceState<'_, '_, '_> {
    fn pointer_supported(&self) -> bool {
        self.device_profile.pointer_supported()
    }

    fn multitouch_supported(&self) -> bool {
        self.device_profile.multitouch_supported()
    }

    fn device_feedback(&self) -> Option<&dyn kilox_host::DeviceFeedback> {
        self.device_feedback
    }

    fn host_clipboard(&self) -> Option<&dyn kilox_host::HostClipboard> {
        self.host_clipboard
    }

    fn key_repeat_supported(&self) -> bool {
        self.key_repeat_supported
    }

    fn check_permission(&self, permission: &[u16]) -> i32 {
        use kilox_host::HttpPermission;
        // HTTP is the implemented permission-bearing MIDP connection protocol.
        if !permission
            .iter()
            .copied()
            .eq("javax.microedition.io.Connector.http".encode_utf16())
        {
            return 0;
        }
        match self
            .http_transport
            .as_deref()
            .map(HttpTransport::permission)
        {
            Some(HttpPermission::Allowed) => 1,
            Some(HttpPermission::Denied) | None => 0,
            Some(_) => -1,
        }
    }

    fn aac_playback_supported(&self) -> Option<bool> {
        self.aac_playback_supported
    }

    fn audio_decoder(&self) -> Option<&dyn kilox_host::audio::AudioDecoder> {
        Some(&kilox_audio::MediaDecoder)
    }

    fn system_property(&self, key: &[u16]) -> Option<&[u8]> {
        let matches = |name: &str| key.iter().copied().eq(name.encode_utf16());
        if matches("microedition.locale") {
            Some(self.locale.as_bytes())
        } else if matches("microedition.m3g.version") || matches("microedition.media.version") {
            Some(b"1.1")
        } else if matches("supports.mixing") {
            Some(b"true")
        } else if matches("supports.audio.capture") {
            Some(if self.audio_capture_supported() {
                b"true"
            } else {
                b"false"
            })
        } else if matches("supports.video.capture") {
            Some(if self.video_capture_supported() {
                b"true"
            } else {
                b"false"
            })
        } else if matches("supports.recording") {
            Some(if self.media_recording_supported() {
                b"true"
            } else {
                b"false"
            })
        } else {
            self.device_profile.system_property(key)
        }
    }

    fn http_request(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        self.http_transport
            .as_deref_mut()
            .ok_or(HttpTransportError::Denied)?
            .perform(request)
    }

    fn app_property(&self, key: &[u16]) -> Option<&str> {
        self.app_properties.get_units(key)
    }

    fn platform_request(
        &mut self,
        url: &[u16],
    ) -> Result<Option<PlatformRequestDisposition>, ExecutionError> {
        if url.is_empty() {
            *self.pending_platform_request = None;
            if let Some(policy) = self.platform_request_policy {
                policy.cancel_pending_requests();
            }
            return Ok(Some(PlatformRequestDisposition::Concurrent));
        }
        if url.len() > MAX_PLATFORM_REQUEST_UNITS {
            return Ok(None);
        }
        let Some(policy) = self.platform_request_policy else {
            return Ok(None);
        };
        let Some(disposition) = policy.classify(url) else {
            return Ok(None);
        };
        let sequence = *self.next_platform_request_sequence;
        let next_sequence = sequence
            .checked_add(1)
            .ok_or(ExecutionError::SessionServiceRejected)?;
        let mut owned_url = Vec::new();
        owned_url
            .try_reserve_exact(url.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        owned_url.extend_from_slice(url);
        let request = PlatformRequest {
            sequence,
            url: owned_url.into_boxed_slice(),
            disposition,
        };
        match disposition {
            PlatformRequestDisposition::Concurrent => {
                if !policy.submit_concurrent_request(&request) {
                    return Ok(None);
                }
            }
            PlatformRequestDisposition::AfterMidletExit => {
                *self.pending_platform_request = Some(request);
            }
            _ => return Ok(None),
        }
        *self.next_platform_request_sequence = next_sequence;
        Ok(Some(disposition))
    }

    fn resource_size(&self, path: &str) -> Option<usize> {
        self.archive.entry_size(path)
    }

    fn read_resource(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<Option<Cow<'_, [u8]>>, ExecutionError> {
        self.archive
            .read_bounded(path, limit)
            .map_err(|error| match error {
                ArchiveError::LimitExceeded => ExecutionError::ArrayLimitExceeded,
                _ => ExecutionError::SessionServiceRejected,
            })
    }

    fn rms_records(&self) -> Option<&SessionRecords> {
        Some(self.records)
    }

    fn rms_mutate(&mut self, mutation: RmsMutation<'_>) -> Result<Option<u32>, RmsServiceError> {
        let Some(storage) = self.record_storage.as_deref_mut() else {
            return apply_rms_mutation(self.records, mutation).map_err(RmsServiceError::Record);
        };

        let mut candidate = self
            .records
            .staged_clone()
            .map_err(RmsServiceError::Record)?;
        let result =
            apply_rms_mutation(&mut candidate, mutation).map_err(RmsServiceError::Record)?;
        record_slot::save_to_storage(storage, self.package_digest, &candidate)
            .map_err(|_| RmsServiceError::Commit)?;
        *self.records = candidate;
        Ok(result)
    }

    fn notify_midlet(&mut self, notification: MidletNotification) -> Result<(), ExecutionError> {
        let lifecycle = self
            .midlet
            .as_deref_mut()
            .ok_or(ExecutionError::SessionServiceUnavailable)?;
        lifecycle.notify(notification);
        Ok(())
    }
    fn now_nanos(&self) -> u64 {
        self.timeline.now_nanos()
    }
    fn current_time_millis(&self) -> Option<i64> {
        self.wall_clock.map(WallClock::millis)
    }
    fn ui_input(&self) -> Option<InputEvent> {
        self.timeline.ready_event()
    }
    fn consume_ui_input(&mut self) {
        self.timeline.consume_event();
    }

    fn call(
        &mut self,
        service: SessionService,
        args: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError> {
        const STORE: &str = "guest-int";
        let rejected = ExecutionError::SessionServiceRejected;
        match service {
            SessionService::SetPixel => {
                let [x, y, color] = args;
                let surface = self
                    .surface
                    .as_deref_mut()
                    .ok_or(ExecutionError::SessionServiceUnavailable)?;
                let (width, height) = surface.dimensions();
                if !(0..width as i32).contains(&x) || !(0..height as i32).contains(&y) {
                    return Err(rejected);
                }
                surface.fill(
                    Rect {
                        origin: Point { x, y },
                        width: 1,
                        height: 1,
                    },
                    color as u32,
                );
                Ok(0)
            }
            SessionService::PutRecordInt => {
                let id = u32::try_from(args[0]).map_err(|_| rejected)?;
                self.records
                    .put(STORE, id, &args[1].to_be_bytes())
                    .map_err(|_| rejected)?;
                Ok(0)
            }
            SessionService::GetRecordInt => {
                let id = u32::try_from(args[0]).map_err(|_| rejected)?;
                let value = self.records.get(STORE, id).ok_or(rejected)?;
                let bytes = value.try_into().map_err(|_| rejected)?;
                Ok(i32::from_be_bytes(bytes))
            }
            SessionService::ReadResourceByte => {
                self.streams.read_byte(args[0]).map_err(|_| rejected)
            }
            SessionService::CloseResource => self
                .streams
                .close(args[0])
                .map(|()| 0)
                .map_err(|_| rejected),
            SessionService::DelayNanos => {
                let delta = u64::try_from(args[0]).map_err(|_| rejected)?;
                if delta == 0 {
                    return Ok(SessionCallOutcome::Returned(0));
                }
                let deadline = self
                    .timeline
                    .now_nanos()
                    .checked_add(delta)
                    .filter(|time| *time <= MAX_VIRTUAL_NANOS)
                    .ok_or(rejected)?;
                return Ok(SessionCallOutcome::DelayUntil(deadline));
            }
            SessionService::HostEcho => unreachable!("echo dispatches through scheduler authority"),
        }
        .map(SessionCallOutcome::Returned)
    }
}
