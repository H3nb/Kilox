// SPDX-License-Identifier: GPL-3.0-only
//! Experimental session state for a closed package and deterministic host boundary.

mod midlet;
mod pacing;
mod record_slot;
mod records;
mod resource_streams;
mod timeline;
mod wall_clock;
pub use crate::execution::{CallbackArgument, CallbackEntry};
pub use midlet::{
    MidletError, MidletFault, MidletHeapProfile, MidletOperation, MidletPackageError,
    MidletRuntime, MidletState,
};
pub use pacing::SpeedError;
pub use record_slot::{RecordSlot, RecordSlotError};
pub use records::{RecordError, SessionRecords};
pub(crate) use records::{MAX_PAYLOAD_BYTES, MAX_RECORDS, MAX_RECORD_BYTES};
pub use resource_streams::ResourceStreamError;
pub(crate) use timeline::InputEvent;
pub use timeline::{KeyInput, PointerInput, SessionTimeline, TimedInput, TimelineError};

use std::borrow::Cow;
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::archive::{ArchiveError, ManifestError, ManifestMain, PackageArchive};
use crate::descriptor::{AppProperties, ApplicationDescriptor};
use crate::execution::{
    CheckpointError, ExecutionError, HostBindingError, HostEventError, HostIdentityProvider,
    HostObjectHandle, HostTerminalOutcome, HostToken, IntProgram, MidletNotification,
    PackageProgramError, PrepareError, RmsMutation, RmsServiceError, SchedulerActivationError,
    SchedulerMachine, SchedulerRunStop, SchedulerStep, SessionCallOutcome, SessionService,
    SessionServiceHandler, DEFAULT_HEAP_OBJECT_RECORDS, MAX_VIRTUAL_NANOS,
};
use crate::surface::{pixel_count, Point, Rect, Surface, SurfaceError, MAX_PIXELS};
use pacing::Pacing;
use resource_streams::ResourceStreams;
use wall_clock::WallClock;

const MAGIC: &[u8; 8] = b"J2MSES\0\0";
const LEGACY_VERSION: u16 = 1;
const RECORDS_VERSION: u16 = 2;
const TIMELINE_VERSION: u16 = 3;
const STREAMS_VERSION: u16 = 4;
const UI_VERSION: u16 = 5;
const POINTER_UI_VERSION: u16 = 6;
const WALL_CLOCK_VERSION: u16 = 7;
const HEADER_BYTES: usize = 54;
const WORD_BYTES: usize = 4;
const CHECKSUM_BYTES: usize = 4;
const MAX_IMAGE_BYTES: usize = HEADER_BYTES
    + crate::execution::MAX_UI_CHECKPOINT_BYTES
    + MAX_PIXELS * WORD_BYTES
    + records::MAX_WIRE_BYTES
    + timeline::MAX_WIRE_BYTES
    + resource_streams::MAX_WIRE_BYTES
    + wall_clock::WIRE_BYTES
    + CHECKSUM_BYTES
    + 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Archive(ArchiveError),
    Manifest(ManifestError),
    Program(PackageProgramError),
    Scheduler(PrepareError),
    CoreCheckpoint(CheckpointError),
    Surface(SurfaceError),
    Records(RecordError),
    Timeline(TimelineError),
    ResourceStream(ResourceStreamError),
    InvalidImage,
    UnsupportedVersion,
    ChecksumMismatch,
    PackageMismatch,
    RecordSlotUnavailable,
    DurableRecordsMismatch,
    AllocationFailed,
}

/// One bounded HTTP request issued by a guest `HttpConnection`.
///
/// The host adapter must enforce both `deadline` and `max_response_bytes` while
/// using its own transport, must release all native resources before returning,
/// and must not re-enter the VM. This value is transient and is never
/// checkpointed. A restored checkpoint taken before the response was committed
/// can repeat the GET if the process stopped after the server received it.
#[derive(Debug)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub max_response_bytes: usize,
    pub deadline: Instant,
}

/// Fully buffered, native-resource-free HTTP response returned to the VM.
/// Response header fields are not exposed by this experimental bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// `None` represents a response whose status line could not be parsed.
    pub status_code: Option<u16>,
    pub status_message: Option<String>,
    pub body: Vec<u8>,
}

/// Failure reported by an explicitly attached HTTP transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpTransportError {
    /// The host policy denied this request.
    Denied,
    /// The host transport reached its configured deadline.
    TimedOut,
    /// A transport or protocol error occurred.
    Failed,
}

/// Explicit host-provided HTTP transport. There is no ambient network fallback.
/// The VM records a completed response in guest state, so restoring a checkpoint
/// taken after that point does not repeat the request. Exactly-once server-side
/// effects are not guaranteed if an earlier checkpoint is restored.
pub trait HttpTransport {
    /// Perform the bounded request and return the complete response.
    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError>;
}

/// An isolated scheduler, raster, records and input timeline backed by one JAR.
///
/// Package reads and raster operations are available to the embedding host.
/// The scheduler runs the explicitly selected roots in their supplied order.
pub struct HeadlessSession<'a> {
    archive: PackageArchive<'a>,
    package_digest: [u8; 32],
    checkpoint_identity: [u8; 32],
    app_properties: AppProperties,
    scheduler: SchedulerMachine,
    surface: Option<Surface>,
    records: SessionRecords,
    record_slot: Option<RecordSlot>,
    timeline: SessionTimeline,
    wall_clock: Option<WallClock>,
    streams: ResourceStreams<'a>,
    http_transport: Option<Box<dyn HttpTransport>>,
    pacing: Pacing,
    paused: bool,
}

impl<'a> HeadlessSession<'a> {
    pub fn new(
        jar: &'a [u8],
        roots: &[(&[u8], &[u8], &[u8])],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::new_with_callbacks(jar, roots, &[], surface)
    }

    /// Prepare public or protected instance methods for later host activation.
    ///
    /// Each entry resolves on its concrete receiver class, including inherited
    /// methods. The order of entries has no effect. Only `roots` run at launch.
    /// Restore requires the same callback entries as the producer session.
    pub fn new_with_callbacks(
        jar: &'a [u8],
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        let archive = PackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_session_bundle_from_archive(&archive, roots, callbacks)
            .map_err(SessionError::Program)?;
        Self::from_archive(jar, archive, program, surface)
    }

    /// Start a session at the named class's public no-argument constructor.
    ///
    /// The constructor runs under the scheduler budget. The launch receiver
    /// is available after it returns successfully. Checkpointing requires
    /// completed construction. Callbacks are prepared as in `new_with_callbacks`.
    pub fn new_for_class(
        jar: &'a [u8],
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        let archive = PackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_constructor_bundle_from_archive(
            &archive,
            receiver_class,
            callbacks,
        )
        .map_err(SessionError::Program)?;
        Self::from_archive(jar, archive, program, surface)
    }

    /// Constructs one MIDlet subclass and prepares its three lifecycle hooks.
    /// Provides bootstrap construction and explicit hook activation. Use
    /// `MidletRuntime` to order lifecycle requests and supply notification
    /// state. A raw session cannot execute a non-null notification without
    /// that AMS context. Other MIDlet methods require further implementation.
    pub fn new_for_midlet(
        jar: &'a [u8],
        receiver_class: &[u8],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::new_for_midlet_with_heap_profile(
            jar,
            receiver_class,
            surface,
            MidletHeapProfile::Legacy,
        )
    }

    pub(crate) fn new_for_midlet_with_heap_profile(
        jar: &'a [u8],
        receiver_class: &[u8],
        surface: Surface,
        heap_profile: MidletHeapProfile,
    ) -> Result<Self, SessionError> {
        let archive = PackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_midlet_bundle_from_archive(&archive, receiver_class)
            .map_err(SessionError::Program)?;
        let app_properties = if program.uses_midlet_app_property() {
            archive
                .manifest_main()
                .map_err(SessionError::Manifest)?
                .as_ref()
                .map(|manifest| AppProperties::new(manifest, None))
                .unwrap_or_default()
        } else {
            AppProperties::default()
        };
        Self::from_midlet_program(jar, archive, program, surface, heap_profile, app_properties)
    }

    fn from_midlet_archive(
        jar: &'a [u8],
        archive: PackageArchive<'a>,
        receiver_class: &[u8],
        surface: Surface,
        heap_profile: MidletHeapProfile,
        manifest: &ManifestMain,
        descriptor: Option<&ApplicationDescriptor<'_>>,
    ) -> Result<Self, SessionError> {
        let program = IntProgram::prepare_midlet_bundle_from_archive(&archive, receiver_class)
            .map_err(SessionError::Program)?;
        let app_properties = if program.uses_midlet_app_property() {
            AppProperties::new(manifest, descriptor)
        } else {
            AppProperties::default()
        };
        Self::from_midlet_program(jar, archive, program, surface, heap_profile, app_properties)
    }

    fn new_for_midlet_with_properties(
        jar: &'a [u8],
        receiver_class: &[u8],
        surface: Surface,
        heap_profile: MidletHeapProfile,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let archive = PackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_midlet_bundle_from_archive(&archive, receiver_class)
            .map_err(SessionError::Program)?;
        Self::from_midlet_program(jar, archive, program, surface, heap_profile, app_properties)
    }

    fn from_midlet_program(
        jar: &[u8],
        archive: PackageArchive<'a>,
        program: IntProgram,
        surface: Surface,
        heap_profile: MidletHeapProfile,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        Self::from_archive_with_object_record_limit(
            jar,
            archive,
            program,
            surface,
            heap_profile.max_object_records(),
            app_properties,
        )
    }

    fn from_archive(
        jar: &[u8],
        archive: PackageArchive<'a>,
        program: IntProgram,
        surface: Surface,
    ) -> Result<Self, SessionError> {
        Self::from_archive_with_object_record_limit(
            jar,
            archive,
            program,
            surface,
            DEFAULT_HEAP_OBJECT_RECORDS,
            AppProperties::default(),
        )
    }

    fn from_archive_with_object_record_limit(
        jar: &[u8],
        archive: PackageArchive<'a>,
        program: IntProgram,
        surface: Surface,
        object_record_limit: usize,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let mut scheduler =
            SchedulerMachine::new_with_object_record_limit(program, object_record_limit)
                .map_err(SessionError::Scheduler)?;
        let surface = scheduler.configure_ui(surface);
        let wall_clock = scheduler
            .uses_current_time_millis()
            .then(WallClock::sample)
            .transpose()
            .map_err(SessionError::Timeline)?;
        let package_digest: [u8; 32] = Sha256::digest(jar).into();
        let checkpoint_identity =
            if scheduler.uses_midlet_app_property() && app_properties.has_descriptor_properties() {
                let mut identity = Sha256::new();
                identity.update(b"kilox-midlet-checkpoint-identity-v1\0");
                identity.update(package_digest);
                app_properties.update_descriptor_fingerprint(&mut identity);
                identity.finalize().into()
            } else {
                package_digest
            };
        Ok(Self {
            archive,
            package_digest,
            checkpoint_identity,
            app_properties,
            scheduler,
            surface,
            records: SessionRecords::default(),
            record_slot: None,
            timeline: SessionTimeline::default(),
            wall_clock,
            streams: ResourceStreams::default(),
            http_transport: None,
            pacing: Pacing::default(),
            paused: false,
        })
    }

    /// Reads a package entry with the archive's bounds and integrity checks.
    pub fn resource(&self, name: &str) -> Result<Option<Cow<'a, [u8]>>, ArchiveError> {
        self.archive.read(name)
    }

    /// Opens a verified JAR entry for guest reads in this session. The returned
    /// positive integer identifies a cursor in the current session timeline.
    pub fn open_resource_stream(&mut self, name: &str) -> Result<i32, ResourceStreamError> {
        self.streams.open(&self.archive, name)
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

    /// Activates a visible Canvas, Form, List or Alert command for the run or step driver.
    ///
    /// The default Alert listener requests a return to the previous screen.
    ///
    /// Both handles belong to this session. A busy UI reports ContextStillActive.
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
    /// A denial remains binding across guest requests and restore; pause defers delivery.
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

    pub fn surface(&self) -> &Surface {
        self.surface
            .as_ref()
            .unwrap_or_else(|| self.scheduler.ui_surface().expect("UI surface"))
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
        };
        let id = self.activate_callback(launch_index, receiver, name, Some(code))?;
        self.timeline.pop_ready();
        Ok(Some((input, id)))
    }

    /// Loads committed records into this session. An empty slot leaves the
    /// collection as-is and returns false. Loading is refused while guest store
    /// handles are open so their state cannot be detached from the records.
    pub fn load_records_from(&mut self, slot: &RecordSlot) -> Result<bool, RecordSlotError> {
        if self.record_slot.is_some() {
            return Err(RecordSlotError::AlreadyAttached);
        }
        if self.scheduler.has_open_record_stores() {
            return Err(RecordSlotError::RecordsInUse);
        }
        let Some(records) = slot.load(&self.package_digest)? else {
            return Ok(false);
        };
        self.records = records;
        Ok(true)
    }

    /// Attaches a durable host slot, loading its committed state when present.
    /// The slot remains leased by this session until it is replaced or dropped.
    pub fn attach_record_slot(&mut self, slot: RecordSlot) -> Result<bool, RecordSlotError> {
        if self.scheduler.has_open_record_stores() {
            return Err(RecordSlotError::RecordsInUse);
        }
        let candidate = slot.load(&self.package_digest)?;
        let loaded = candidate.is_some();
        if let Some(records) = candidate {
            self.records = records;
        }
        self.record_slot = Some(slot);
        Ok(loaded)
    }

    pub(super) fn ensure_candidate_records_durable(
        &self,
        candidate: &SessionRecords,
    ) -> Result<(), SessionError> {
        let Some(slot) = self.record_slot.as_ref() else {
            return Ok(());
        };
        let committed = slot
            .load(&self.package_digest)
            .map_err(|_| SessionError::RecordSlotUnavailable)?;
        let matches = match committed {
            Some(records) => &records == candidate,
            None => candidate == &SessionRecords::default(),
        };
        if matches {
            Ok(())
        } else {
            Err(SessionError::DurableRecordsMismatch)
        }
    }

    /// Commits the current records independently of scheduler and pixel state.
    pub fn save_records_to(&self, slot: &mut RecordSlot) -> Result<(), RecordSlotError> {
        slot.save(&self.package_digest, &self.records)
    }

    pub fn step(&mut self) -> SchedulerStep {
        self.step_inner(None)
    }

    fn step_inner(&mut self, midlet: Option<&mut midlet::Lifecycle>) -> SchedulerStep {
        if self.is_paused() {
            return SchedulerStep::Paused;
        }
        let mut services = ServiceState {
            surface: self.surface.as_mut(),
            records: &mut self.records,
            record_slot: &mut self.record_slot,
            package_digest: &self.package_digest,
            app_properties: &self.app_properties,
            archive: &self.archive,
            streams: &mut self.streams,
            timeline: &mut self.timeline,
            wall_clock: self.wall_clock,
            http_transport: self.http_transport.as_deref_mut(),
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
        let mut services = ServiceState {
            surface: self.surface.as_mut(),
            records: &mut self.records,
            record_slot: &mut self.record_slot,
            package_digest: &self.package_digest,
            app_properties: &self.app_properties,
            archive: &self.archive,
            streams: &mut self.streams,
            timeline: &mut self.timeline,
            wall_clock: self.wall_clock,
            http_transport: self.http_transport.as_deref_mut(),
            midlet,
        };
        self.scheduler.run_with_session(budget, &mut services)
    }

    /// Captures the session state bound to the exact package bytes.
    pub fn checkpoint(&self) -> Result<Vec<u8>, SessionError> {
        self.scheduler
            .validate_record_stores(&self.records)
            .map_err(SessionError::CoreCheckpoint)?;
        let scheduler = self
            .scheduler
            .checkpoint()
            .map_err(SessionError::CoreCheckpoint)?;
        let ((width, height), pixels) = self
            .surface
            .as_ref()
            .map_or(((0, 0), &[][..]), |s| (s.dimensions(), s.pixels()));
        let version = if self.wall_clock.is_some() {
            WALL_CLOCK_VERSION
        } else if self.surface.is_none() {
            if self.timeline.has_pointer() || self.scheduler.has_active_pointer() {
                POINTER_UI_VERSION
            } else {
                UI_VERSION
            }
        } else if self.streams.was_used() {
            STREAMS_VERSION
        } else {
            TIMELINE_VERSION
        };
        let streams_len = usize::from(version >= UI_VERSION)
            + if self.streams.was_used() {
                self.streams.wire_len()
            } else {
                0
            };
        let scheduler_len =
            u32::try_from(scheduler.len()).map_err(|_| SessionError::InvalidImage)?;
        let pixel_bytes = pixels
            .len()
            .checked_mul(WORD_BYTES)
            .ok_or(SessionError::InvalidImage)?;
        let size = [
            scheduler.len(),
            pixel_bytes,
            self.records.wire_len(),
            self.timeline.wire_len(),
            self.wall_clock.map_or(0, |_| wall_clock::WIRE_BYTES),
            streams_len,
            CHECKSUM_BYTES,
        ]
        .into_iter()
        .try_fold(HEADER_BYTES, usize::checked_add)
        .filter(|size| *size <= MAX_IMAGE_BYTES)
        .ok_or(SessionError::InvalidImage)?;
        let mut image = Vec::new();
        image
            .try_reserve_exact(size)
            .map_err(|_| SessionError::AllocationFailed)?;
        image.extend_from_slice(MAGIC);
        image.extend_from_slice(&version.to_be_bytes());
        image.extend_from_slice(&self.checkpoint_identity);
        image.extend_from_slice(&scheduler_len.to_be_bytes());
        image.extend_from_slice(&width.to_be_bytes());
        image.extend_from_slice(&height.to_be_bytes());
        image.extend_from_slice(&scheduler);
        for pixel in pixels {
            image.extend_from_slice(&pixel.to_be_bytes());
        }
        self.timeline.encode_into(&mut image);
        if let Some(clock) = self.wall_clock {
            clock.encode_into(&mut image);
        }
        if version >= UI_VERSION {
            image.push(u8::from(self.streams.was_used()));
        }
        if version == STREAMS_VERSION || version >= UI_VERSION && self.streams.was_used() {
            self.streams.encode_into(&mut image);
        }
        self.records.encode_into(&mut image);
        image.extend_from_slice(&rawzip::crc32(&image).to_be_bytes());
        Ok(image)
    }

    /// Stages all session-owned state before restoring the scheduler.
    /// A failure preserves the current session.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), SessionError> {
        self.restore_checkpoint_inner(image, None)
    }

    /// Restores a session and reserves fresh callback authority as needed.
    /// The embedding can then inspect the reissued requests on the scheduler.
    pub fn restore_checkpoint_with_provider<P: HostIdentityProvider>(
        &mut self,
        image: &[u8],
        provider: &mut P,
    ) -> Result<(), SessionError> {
        self.restore_checkpoint_inner(image, Some(provider))
    }

    fn restore_checkpoint_inner(
        &mut self,
        image: &[u8],
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<(), SessionError> {
        let candidate = decode_image(image, &self.checkpoint_identity, &self.archive)?;
        if candidate.surface.is_some() != self.surface.is_some()
            || candidate.wall_clock.is_none() && self.scheduler.uses_current_time_millis()
        {
            return Err(SessionError::InvalidImage);
        }
        self.ensure_candidate_records_durable(&candidate.records)?;
        self.scheduler
            .restore_checkpoint_with_context(
                candidate.scheduler,
                Some(candidate.timeline.now_nanos()),
                Some(&candidate.records),
                Some(&self.archive),
                provider,
            )
            .map_err(SessionError::CoreCheckpoint)?;
        self.surface = candidate.surface;
        self.records = candidate.records;
        self.timeline = candidate.timeline;
        self.wall_clock = candidate.wall_clock;
        self.streams = candidate.streams;
        // The adapter is transient host authority, not checkpoint state.
        // Restore keeps the target's currently attached transport.
        self.pacing.reset_fraction();
        Ok(())
    }
}

struct ServiceState<'a, 'jar, 'transport> {
    surface: Option<&'a mut Surface>,
    records: &'a mut SessionRecords,
    record_slot: &'a mut Option<RecordSlot>,
    package_digest: &'a [u8; 32],
    app_properties: &'a AppProperties,
    archive: &'a PackageArchive<'jar>,
    streams: &'a mut ResourceStreams<'jar>,
    timeline: &'a mut SessionTimeline,
    wall_clock: Option<WallClock>,
    http_transport: Option<&'transport mut (dyn HttpTransport + 'static)>,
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
    fn http_request(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        self.http_transport
            .as_deref_mut()
            .ok_or(HttpTransportError::Denied)?
            .perform(request)
    }

    fn app_property(&self, key: &[u16]) -> Option<&str> {
        self.app_properties.get_units(key)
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
        if self.record_slot.is_none() {
            return apply_rms_mutation(self.records, mutation).map_err(RmsServiceError::Record);
        }

        let mut candidate = self
            .records
            .staged_clone()
            .map_err(RmsServiceError::Record)?;
        let result =
            apply_rms_mutation(&mut candidate, mutation).map_err(RmsServiceError::Record)?;
        self.record_slot
            .as_mut()
            .expect("checked attached record slot")
            .save(self.package_digest, &candidate)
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

struct Candidate<'image, 'jar> {
    scheduler: &'image [u8],
    surface: Option<Surface>,
    records: SessionRecords,
    timeline: SessionTimeline,
    wall_clock: Option<WallClock>,
    streams: ResourceStreams<'jar>,
}

fn decode_image<'image, 'jar>(
    image: &'image [u8],
    package_identity: &[u8; 32],
    archive: &PackageArchive<'jar>,
) -> Result<Candidate<'image, 'jar>, SessionError> {
    if image.len() > MAX_IMAGE_BYTES {
        return Err(SessionError::InvalidImage);
    }
    let (body, checksum) = image
        .split_last_chunk::<CHECKSUM_BYTES>()
        .ok_or(SessionError::InvalidImage)?;
    let (header, payload) = body
        .split_first_chunk::<HEADER_BYTES>()
        .ok_or(SessionError::InvalidImage)?;
    if &header[..8] != MAGIC {
        return Err(SessionError::InvalidImage);
    }
    let version = u16::from_be_bytes([header[8], header[9]]);
    if !matches!(
        version,
        LEGACY_VERSION
            | RECORDS_VERSION
            | TIMELINE_VERSION
            | STREAMS_VERSION
            | UI_VERSION
            | POINTER_UI_VERSION
            | WALL_CLOCK_VERSION
    ) {
        return Err(SessionError::UnsupportedVersion);
    }
    if rawzip::crc32(body) != u32::from_be_bytes(*checksum) {
        return Err(SessionError::ChecksumMismatch);
    }
    if &header[10..42] != package_identity {
        return Err(SessionError::PackageMismatch);
    }
    let scheduler_len =
        usize::try_from(read_word(&header[42..46])).map_err(|_| SessionError::InvalidImage)?;
    if scheduler_len > crate::execution::MAX_UI_CHECKPOINT_BYTES {
        return Err(SessionError::InvalidImage);
    }
    let width = read_word(&header[46..50]);
    let height = read_word(&header[50..54]);
    let ui = matches!(version, UI_VERSION | POINTER_UI_VERSION)
        || version == WALL_CLOCK_VERSION && width == 0 && height == 0;
    let count = if ui {
        if width != 0 || height != 0 {
            return Err(SessionError::InvalidImage);
        }
        0
    } else {
        pixel_count(width, height).map_err(SessionError::Surface)?
    };
    let (scheduler, session_payload) = payload
        .split_at_checked(scheduler_len)
        .ok_or(SessionError::InvalidImage)?;
    let (pixels, runtime_state) = session_payload
        .split_at_checked(count * WORD_BYTES)
        .ok_or(SessionError::InvalidImage)?;
    let (timeline, rest) = if version >= TIMELINE_VERSION {
        SessionTimeline::decode(runtime_state, ui && version >= POINTER_UI_VERSION)
            .map_err(SessionError::Timeline)?
    } else {
        (SessionTimeline::default(), runtime_state)
    };
    let (wall_clock, rest) = if version == WALL_CLOCK_VERSION {
        let (clock, remainder) = WallClock::decode(rest).ok_or(SessionError::InvalidImage)?;
        (Some(clock), remainder)
    } else {
        (None, rest)
    };
    let (has_streams, rest) = if version >= UI_VERSION {
        match rest.split_first() {
            Some((0, rest)) => (false, rest),
            Some((1, rest)) => (true, rest),
            _ => return Err(SessionError::InvalidImage),
        }
    } else {
        (version == STREAMS_VERSION, rest)
    };
    let (streams, records) = if has_streams {
        ResourceStreams::decode(rest, archive).map_err(SessionError::ResourceStream)?
    } else {
        (ResourceStreams::default(), rest)
    };
    let records = if version == LEGACY_VERSION {
        if !records.is_empty() {
            return Err(SessionError::InvalidImage);
        }
        SessionRecords::default()
    } else {
        SessionRecords::decode(records).map_err(SessionError::Records)?
    };
    let mut words = Vec::new();
    words
        .try_reserve_exact(count)
        .map_err(|_| SessionError::AllocationFailed)?;
    words.extend(
        pixels
            .as_chunks::<WORD_BYTES>()
            .0
            .iter()
            .copied()
            .map(u32::from_be_bytes),
    );
    let surface = if ui {
        None
    } else {
        Some(
            Surface::from_pixels(width, height, words.into_boxed_slice())
                .map_err(SessionError::Surface)?,
        )
    };
    Ok(Candidate {
        scheduler,
        surface,
        records,
        timeline,
        wall_clock,
        streams,
    })
}

fn read_word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("fixed header word"))
}
