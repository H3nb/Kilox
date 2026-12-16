// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::borrow::Cow;
use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::records::{RecordLimits, SessionRecords};
use kilox_host::{
    HttpRequestHandle, HttpTransport, PlatformRequest, PlatformRequestPolicy, RecordStorage,
    SocketTransport,
};

use crate::archive::{
    ArchiveError, ManifestError, ManifestMain, OwnedPackageArchive, PackageArchive,
};
use crate::descriptor::{AppProperties, ApplicationDescriptor};
use crate::execution::{
    CallbackEntry, ExecutionError, HostObjectHandle, IntProgram, MidletHeapLimits,
    PackageProgramError, PrepareError, SchedulerMachine, SchedulerRunStop, SchedulerStep,
};
use crate::surface::Surface;

use super::device::DeviceProfile;
use super::midlet::MidletLimits;
use super::pacing::Pacing;
#[cfg(feature = "fs")]
use super::record_slot::RecordSlot;
use super::record_slot::RecordSlotError;
use super::resource_streams::{ResourceStreamError, ResourceStreams};
use super::timeline::{SessionTimeline, TimelineError};
use super::wall_clock::WallClock;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionError {
    Archive(ArchiveError),
    Manifest(ManifestError),
    Program(PackageProgramError),
    Scheduler(PrepareError),
    InvalidLocale,
}

/// An isolated scheduler, raster, records and input timeline backed by one JAR.
///
/// Package reads and raster operations are available to the embedding host.
/// The scheduler runs the explicitly selected roots in their supplied order.
pub struct HeadlessSession {
    pub(super) archive: OwnedPackageArchive,
    pub(super) package_digest: [u8; 32],
    pub(super) app_properties: AppProperties,
    pub(super) device_profile: DeviceProfile,
    pub(super) key_repeat_supported: bool,
    pub(super) locale: Option<String>,
    pub(super) aac_playback_supported: Option<bool>,
    pub(super) scheduler: SchedulerMachine,
    pub(super) surface: Option<Surface>,
    pub(super) records: SessionRecords,
    pub(super) record_storage: Option<Box<dyn RecordStorage>>,
    pub(super) timeline: SessionTimeline,
    pub(super) wall_clock: Option<WallClock>,
    pub(super) streams: ResourceStreams,
    pub(super) http_transport: Option<Box<dyn HttpTransport + Send>>,
    pub(super) pending_http: BTreeMap<crate::execution::ObjectId, HttpRequestHandle>,
    pub(super) socket_transport: Option<Box<dyn SocketTransport>>,
    pub(super) platform_request_policy: Option<Box<dyn PlatformRequestPolicy + Send>>,
    pub(super) device_feedback: Option<Box<dyn kilox_host::DeviceFeedback>>,
    pub(super) host_clipboard: Option<Box<dyn kilox_host::HostClipboard>>,
    pub(super) vfs: Option<super::vfs_slot::VfsSlot>,
    pub(super) pending_platform_request: Option<PlatformRequest>,
    pub(super) next_platform_request_sequence: u64,
    pub(super) pacing: Pacing,
    pub(super) paused: bool,
    pub(super) stop_on_clock_spin: bool,
}

macro_rules! service_state {
    ($s:expr, $archive:expr, $midlet:expr) => {
        super::services::ServiceState {
            surface: $s.surface.as_mut(),
            records: &mut $s.records,
            record_storage: &mut $s.record_storage,
            package_digest: &$s.package_digest,
            app_properties: &$s.app_properties,
            device_profile: $s.device_profile,
            key_repeat_supported: $s.key_repeat_supported,
            locale: $s
                .locale
                .as_deref()
                .unwrap_or(super::locale::DEFAULT_LOCALE),
            aac_playback_supported: $s.aac_playback_supported,
            archive: $archive,
            prepared_resource: Default::default(),
            #[cfg(test)]
            validated_entries: Default::default(),
            streams: &mut $s.streams,
            timeline: &mut $s.timeline,
            wall_clock: $s.wall_clock,
            http_transport: $s.http_transport.as_deref_mut(),
            pending_http: &mut $s.pending_http,
            socket_transport: $s.socket_transport.as_deref_mut(),
            platform_request_policy: $s.platform_request_policy.as_deref(),
            device_feedback: $s.device_feedback.as_deref(),
            host_clipboard: $s.host_clipboard.as_deref(),
            vfs: $s.vfs.as_mut(),
            pending_platform_request: &mut $s.pending_platform_request,
            next_platform_request_sequence: &mut $s.next_platform_request_sequence,
            stop_on_clock_spin: $s.stop_on_clock_spin,
            midlet: $midlet,
        }
    };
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
        let app_properties = Self::manifest_properties(&borrowed, &program)?;
        Self::from_midlet_program(
            archive,
            program,
            surface,
            limits.heap,
            limits.records,
            app_properties,
        )
    }

    fn manifest_properties(
        archive: &PackageArchive<'_>,
        program: &IntProgram,
    ) -> Result<AppProperties, SessionError> {
        if !program.uses_midlet_app_property() {
            return Ok(AppProperties::default());
        }
        Ok(archive
            .manifest_main()
            .map_err(SessionError::Manifest)?
            .as_ref()
            .map(|manifest| AppProperties::new(manifest, None))
            .unwrap_or_default())
    }

    pub(super) fn from_midlet_archive(
        archive: PackageArchive<'_>,
        receiver_class: &[u8],
        surface: Surface,
        heap_limits: MidletHeapLimits,
        record_limits: RecordLimits,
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
        Self::from_midlet_program(
            owned,
            program,
            surface,
            heap_limits,
            record_limits,
            app_properties,
        )
    }

    fn from_midlet_program(
        archive: OwnedPackageArchive,
        program: IntProgram,
        surface: Surface,
        heap_limits: MidletHeapLimits,
        record_limits: RecordLimits,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let mut session = Self::from_archive_with_limits(
            archive,
            program,
            surface,
            heap_limits,
            record_limits,
            app_properties,
        )?;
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
        let app_properties = Self::manifest_properties(&archive.as_archive(), &program)?;
        Self::from_archive_with_limits(
            archive,
            program,
            surface,
            MidletHeapLimits::default(),
            RecordLimits::default(),
            app_properties,
        )
    }

    fn from_archive_with_limits(
        archive: OwnedPackageArchive,
        program: IntProgram,
        surface: Surface,
        heap_limits: MidletHeapLimits,
        record_limits: RecordLimits,
        app_properties: AppProperties,
    ) -> Result<Self, SessionError> {
        let mut scheduler = SchedulerMachine::new_with_heap_limits(program, heap_limits)
            .map_err(SessionError::Scheduler)?;
        let surface = scheduler.configure_ui(surface);
        let wall_clock = scheduler
            .uses_current_time_millis()
            .then(|| WallClock::at(0));
        let package_digest = Self::content_digest(archive.bytes());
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
            records: SessionRecords::new_with_limits(record_limits),
            record_storage: None,
            timeline: SessionTimeline::default(),
            wall_clock,
            streams: ResourceStreams::default(),
            http_transport: None,
            pending_http: BTreeMap::new(),
            socket_transport: None,
            platform_request_policy: None,
            device_feedback: None,
            host_clipboard: None,
            vfs: None,
            pending_platform_request: None,
            next_platform_request_sequence: 1,
            pacing: Pacing::default(),
            paused: false,
            stop_on_clock_spin: false,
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

    pub fn scheduler(&self) -> &SchedulerMachine {
        &self.scheduler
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

    /// Enables opt-in early stop when the sole runnable thread spins on
    /// `System.currentTimeMillis()` + `Thread.yield()`. Disabled by default.
    pub fn set_stop_on_clock_spin(&mut self, enabled: bool) {
        self.stop_on_clock_spin = enabled;
    }

    /// Returns true if the most recent `run`/`drive` stopped early on a
    /// detected clock-polling `Thread.yield()` spin loop.
    pub fn last_run_spin_yielded(&self) -> bool {
        self.scheduler.last_run_spin_yielded()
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

    /// Fingerprints companion inputs such as JAD and initial RMS using the package hash algorithm.
    pub fn content_digest(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    /// SHA-256 package digest used to bind durable host storage (`RecordSlot`).
    pub fn package_digest(&self) -> &[u8; 32] {
        &self.package_digest
    }

    pub(super) fn stop_audio(&mut self) {
        self.scheduler.stop_audio(self.timeline.now_nanos());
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

    pub(super) fn drive_inner(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
        midlet: Option<&mut super::midlet::Lifecycle>,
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
        let Some(records) = super::record_slot::load_from_storage(
            storage,
            &self.package_digest,
            self.records.limits(),
        )?
        else {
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
        let candidate = super::record_slot::load_from_storage(
            storage.as_ref(),
            &self.package_digest,
            self.records.limits(),
        )?;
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
        super::record_slot::save_to_storage(storage, &self.package_digest, &self.records)
    }

    /// Commits the current records independently of scheduler and pixel state.
    #[cfg(feature = "fs")]
    pub fn save_records_to(&self, slot: &mut RecordSlot) -> Result<(), RecordSlotError> {
        self.save_records_to_storage(slot)
    }

    pub fn step(&mut self) -> SchedulerStep {
        self.step_inner(None)
    }

    pub(super) fn step_inner(
        &mut self,
        midlet: Option<&mut super::midlet::Lifecycle>,
    ) -> SchedulerStep {
        if self.is_paused() {
            return SchedulerStep::Paused;
        }
        let archive = self.archive.as_archive();
        let mut services = service_state!(self, &archive, midlet);
        self.scheduler.step_with_session(Some(&mut services))
    }

    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_inner(budget, None)
    }

    pub(super) fn run_inner(
        &mut self,
        budget: usize,
        midlet: Option<&mut super::midlet::Lifecycle>,
    ) -> SchedulerRunStop {
        if self.is_paused() {
            return SchedulerRunStop::Paused;
        }
        let archive = self.archive.as_archive();
        let mut services = service_state!(self, &archive, midlet);
        self.scheduler.run_with_session(budget, &mut services)
    }

    /// Sets the device identity used by guest system property queries.
    /// Call before running or restoring guest code.
    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.device_profile = profile;
    }

    /// Returns the active device identity profile.
    pub fn device_profile(&self) -> DeviceProfile {
        self.device_profile
    }

    /// Reports whether the host delivers held-key repeat events.
    pub fn set_key_repeat_supported(&mut self, supported: bool) {
        self.key_repeat_supported = supported;
    }

    /// Sets the MIDP locale before guest execution. Missing or blank values use `en-US`.
    /// Locale codes use ASCII letters and optional variant segments use ASCII alphanumerics.
    pub fn set_locale(&mut self, value: Option<&str>) -> Result<(), SessionError> {
        self.locale = super::locale::normalize(value)?;
        Ok(())
    }

    /// Declares whether the host can render AAC voices. Set before guest execution.
    pub fn set_aac_playback_supported(&mut self, supported: bool) {
        self.aac_playback_supported = Some(supported);
    }
}

#[cfg(test)]
#[test]
fn named_image_reads_each_valid_entry_once_even_after_preflight_gc() {
    let class = b"imageprobe/NamedImageProof";
    let mut session = HeadlessSession::new_for_class(
        include_bytes!("../../../../tests/fixtures/named-image.jar"),
        class,
        &[CallbackEntry {
            receiver_class: class,
            name: b"probe",
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(session.run(200), SchedulerRunStop::Complete);
    let receiver = session.scheduler().launch_receiver().unwrap();
    session
        .activate_callback(0, receiver, b"probe", None)
        .unwrap();
    let archive = session.archive.as_archive();
    let mut services = service_state!(session, &archive, None);
    assert_eq!(
        session.scheduler.run_with_session(500, &mut services),
        SchedulerRunStop::Complete
    );
    assert_eq!(session.scheduler.gc_collections(), 1);
    // Two independent loads of pixels.png and one malformed PNG pass ZIP validation.
    assert_eq!(services.validated_entries.get(), 3);

    use crate::execution::SessionServiceHandler;
    let path = "imageprobe/pixels.png";
    let len = services.resource_size(path).unwrap();
    services.preflight_resource(path.to_owned(), len, &mut |data| {
        assert_eq!(data.len(), len)
    });
    assert_eq!(
        services.read_resource(path, len - 1),
        Err(ExecutionError::ArrayLimitExceeded)
    );
    services.preflight_resource(path.to_owned(), len, &mut |_| {});
    assert_eq!(services.read_resource("absent.png", len), Ok(None));
}
