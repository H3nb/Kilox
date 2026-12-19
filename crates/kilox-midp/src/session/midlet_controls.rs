// SPDX-License-Identifier: MPL-2.0
//! Host, UI/input, and inspection controls for `MidletRuntime`.

use super::midlet::{MidletRuntime, MidletState};
use super::midlet_types::{MidletError, MidletFault, MidletOperation};
#[cfg(feature = "fs")]
use super::RecordSlot;
use super::{
    DeviceProfile, HeadlessSession, HttpTransport, PlatformRequest, PlatformRequestError,
    PlatformRequestPolicy, RecordError, RecordLimits, RecordSlotError, RecordStorage, SessionError,
    SocketTransport, SpeedError, TimelineError,
};
use crate::execution::{ExecutionError, HostObjectHandle};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::surface::Surface;

impl MidletRuntime {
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

    /// Updates the session's RMS quota ceilings if all currently stored records fit.
    pub fn set_record_limits(&mut self, limits: RecordLimits) -> Result<(), RecordError> {
        self.session.set_record_limits(limits)
    }

    /// Attaches an explicit HTTP adapter for guest GCF requests.
    pub fn set_http_transport<T: HttpTransport + 'static>(&mut self, transport: T) {
        self.session.set_http_transport(transport);
    }

    /// Attaches a boxed explicit HTTP adapter for guest GCF requests.
    pub fn set_http_transport_box(&mut self, transport: Box<dyn HttpTransport + Send>) {
        self.session.set_http_transport_box(transport);
    }

    /// Removes the adapter. Buffered guest responses remain usable.
    pub fn clear_http_transport(&mut self) {
        self.session.clear_http_transport();
    }

    /// Attaches an explicit host-provided socket transport for `socket://host:port`.
    pub fn set_socket_transport<T: SocketTransport + 'static>(&mut self, transport: T) {
        self.session.set_socket_transport(transport);
    }

    /// Attaches a boxed host-provided socket transport for `socket://host:port`.
    pub fn set_socket_transport_box(&mut self, transport: Box<dyn SocketTransport>) {
        self.session.set_socket_transport_box(transport);
    }

    /// Removes the explicit socket transport.
    pub fn clear_socket_transport(&mut self) {
        self.session.clear_socket_transport();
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

    /// Encodes committed RMS records with their package digest and checksum.
    pub fn export_rms_bytes(&self) -> Result<Vec<u8>, RecordSlotError> {
        super::record_slot::encode(self.package_digest(), self.session.records())
    }

    /// Atomically seeds a fresh runtime before execution, without taking a storage lease.
    pub fn import_rms_bytes(&mut self, bytes: &[u8]) -> Result<(), RecordSlotError> {
        if self.session.record_storage.is_some() {
            return Err(RecordSlotError::AlreadyAttached);
        }
        if self.session.scheduler.has_open_record_stores() {
            return Err(RecordSlotError::RecordsInUse);
        }
        if !self.fresh {
            return Err(RecordSlotError::NotFresh);
        }
        self.session.records = super::record_slot::decode(
            bytes,
            self.package_digest(),
            self.session.records().limits(),
        )?;
        Ok(())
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

    /// Sets the device identity before running or restoring guest code.
    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.session.set_device_profile(profile);
    }

    /// Returns the active device identity profile.
    pub fn device_profile(&self) -> DeviceProfile {
        self.session.device_profile()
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

    /// Enables opt-in early stop when the sole runnable thread spins on
    /// `System.currentTimeMillis()` + `Thread.yield()`. Disabled by default.
    pub fn set_stop_on_clock_spin(&mut self, enabled: bool) {
        self.session.set_stop_on_clock_spin(enabled);
    }

    /// Returns true if the most recent `run`/`drive` stopped early on a
    /// detected clock-polling `Thread.yield()` spin loop.
    pub fn last_run_spin_yielded(&self) -> bool {
        self.session.last_run_spin_yielded()
    }

    /// Transient deterministic VM execution counters for hot/slow path diagnostics.
    pub fn execution_stats(&self) -> crate::execution::ExecutionStats {
        self.session.scheduler().execution_stats()
    }

    /// Transient deterministic MIDP 2D/3D native call counters for diagnostics.
    pub fn midp_perf_stats(&self) -> crate::profile::midp_profile::MidpPerfStats {
        self.session
            .scheduler()
            .engine
            .profile
            .as_any()
            .downcast_ref::<crate::profile::midp_profile::MidpProfileState>()
            .map(|midp| midp.perf_stats)
            .unwrap_or_default()
    }
}
