// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::records::SessionRecords;
use kilox_host::{
    HttpPollResult, HttpRequest, HttpRequestHandle, HttpResponse, HttpTransport,
    HttpTransportError, InputEvent, PlatformRequest, PlatformRequestDisposition,
    PlatformRequestPolicy, RecordStorage, SocketPermission, SocketTransport,
};

use crate::archive::{ArchiveError, PackageArchive};
use crate::descriptor::AppProperties;
use crate::execution::{
    ExecutionError, MidletNotification, ObjectId, SessionCallOutcome, SessionService,
    SessionServiceHandler, MAX_VIRTUAL_NANOS,
};
use crate::surface::{Point, Rect, Surface};

use super::device::DeviceProfile;
use super::midlet::Lifecycle;
use super::resource_streams::ResourceStreams;
use super::timeline::SessionTimeline;
use super::vfs_slot::VfsSlot;
use super::wall_clock::WallClock;

pub(super) const MAX_PLATFORM_REQUEST_UNITS: usize = 4_096;

pub(super) struct PreparedResource<'jar> {
    path: String,
    bytes: Cow<'jar, [u8]>,
}

pub(super) struct ServiceState<'a, 'jar, 'transport> {
    pub(super) surface: Option<&'a mut Surface>,
    pub(super) records: &'a mut SessionRecords,
    pub(super) record_storage: &'a mut Option<Box<dyn RecordStorage>>,
    pub(super) package_digest: &'a [u8; 32],
    pub(super) app_properties: &'a AppProperties,
    pub(super) device_profile: DeviceProfile,
    pub(super) key_repeat_supported: bool,
    pub(super) locale: &'a str,
    pub(super) aac_playback_supported: Option<bool>,
    #[cfg(test)]
    pub(super) validated_entries: std::cell::Cell<usize>,
    // Local to this scheduler run. A preflight retry after GC may reuse
    // the same entry, but dispatch consumes it, even on decode failure.
    pub(super) prepared_resource: std::cell::Cell<Option<PreparedResource<'jar>>>,
    pub(super) archive: &'a PackageArchive<'jar>,
    pub(super) streams: &'a mut ResourceStreams,
    pub(super) timeline: &'a mut SessionTimeline,
    pub(super) wall_clock: Option<WallClock>,
    pub(super) http_transport: Option<&'transport mut (dyn HttpTransport + Send + 'static)>,
    pub(super) pending_http: &'a mut BTreeMap<ObjectId, HttpRequestHandle>,
    pub(super) socket_transport: Option<&'transport mut (dyn SocketTransport + 'static)>,
    pub(super) platform_request_policy: Option<&'a (dyn PlatformRequestPolicy + Send + 'static)>,
    pub(super) device_feedback: Option<&'a (dyn kilox_host::DeviceFeedback + 'static)>,
    pub(super) host_clipboard: Option<&'a (dyn kilox_host::HostClipboard + 'static)>,
    pub(super) vfs: Option<&'a mut VfsSlot>,
    pub(super) pending_platform_request: &'a mut Option<PlatformRequest>,
    pub(super) next_platform_request_sequence: &'a mut u64,
    pub(super) stop_on_clock_spin: bool,
    pub(super) midlet: Option<&'a mut Lifecycle>,
}

impl<'jar> ServiceState<'_, 'jar, '_> {
    fn take_or_read_resource(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<Option<Cow<'jar, [u8]>>, ExecutionError> {
        if let Some(prepared) = self.prepared_resource.take() {
            if prepared.path == path && prepared.bytes.len() <= limit {
                return Ok(Some(prepared.bytes));
            }
        }
        let result = self.archive.read_bounded(path, limit);
        #[cfg(test)]
        if matches!(result, Ok(Some(_))) {
            self.validated_entries.set(self.validated_entries.get() + 1);
        }
        result.map_err(|error| match error {
            ArchiveError::LimitExceeded => ExecutionError::ArrayLimitExceeded,
            _ => ExecutionError::SessionServiceRejected,
        })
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
        if let Some(status) = self
            .vfs
            .as_deref()
            .and_then(|v| v.check_permission(permission))
        {
            return status;
        }
        if permission
            .iter()
            .copied()
            .eq("javax.microedition.io.Connector.http".encode_utf16())
        {
            return match self
                .http_transport
                .as_deref()
                .map(HttpTransport::permission)
            {
                Some(HttpPermission::Allowed) => 1,
                Some(HttpPermission::Denied) | None => 0,
                Some(_) => -1,
            };
        }
        if permission
            .iter()
            .copied()
            .eq("javax.microedition.io.Connector.https".encode_utf16())
        {
            return match self.http_transport.as_deref() {
                Some(t) if t.supports_https() => match t.permission() {
                    HttpPermission::Allowed => 1,
                    HttpPermission::Denied => 0,
                    _ => -1,
                },
                _ => 0,
            };
        }
        if permission
            .iter()
            .copied()
            .eq("javax.microedition.io.Connector.socket".encode_utf16())
        {
            return match self
                .socket_transport
                .as_deref()
                .map(SocketTransport::permission)
            {
                Some(SocketPermission::Allowed) => 1,
                Some(SocketPermission::Denied) | None => 0,
                Some(_) => -1,
            };
        }
        if permission
            .iter()
            .copied()
            .eq("javax.microedition.io.Connector.ssl".encode_utf16())
        {
            return match self.socket_transport.as_deref() {
                Some(t) if t.supports_tls() => match t.permission() {
                    SocketPermission::Allowed => 1,
                    SocketPermission::Denied => 0,
                    _ => -1,
                },
                _ => 0,
            };
        }
        0
    }

    fn vfs(&self) -> Option<&dyn kilox_host::VirtualFileSystem> {
        self.vfs.as_deref().map(VfsSlot::vfs)
    }

    fn vfs_mut(&mut self) -> Option<&mut dyn kilox_host::VirtualFileSystem> {
        self.vfs.as_deref_mut().map(VfsSlot::vfs_mut)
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
        } else if let Some(val) = self.vfs.as_deref().and_then(|v| v.system_property(key)) {
            Some(val)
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

    fn http_supports_async(&self) -> bool {
        self.http_transport
            .as_deref()
            .is_some_and(HttpTransport::supports_async)
    }

    fn http_start(
        &mut self,
        connection: ObjectId,
        request: &HttpRequest,
    ) -> Result<(), HttpTransportError> {
        let transport = self
            .http_transport
            .as_deref_mut()
            .ok_or(HttpTransportError::Denied)?;
        let handle = transport.start(request)?;
        if let Some(previous) = self.pending_http.insert(connection, handle) {
            transport.cancel(previous);
        }
        Ok(())
    }

    fn http_poll(&mut self, connection: ObjectId) -> HttpPollResult {
        let Some(&handle) = self.pending_http.get(&connection) else {
            return HttpPollResult::Ready(Err(HttpTransportError::Failed));
        };
        let Some(transport) = self.http_transport.as_deref_mut() else {
            self.pending_http.remove(&connection);
            return HttpPollResult::Ready(Err(HttpTransportError::Denied));
        };
        match transport.poll(handle) {
            HttpPollResult::Pending => HttpPollResult::Pending,
            ready => {
                self.pending_http.remove(&connection);
                ready
            }
        }
    }

    fn http_cancel(&mut self, connection: ObjectId) {
        if let Some(handle) = self.pending_http.remove(&connection) {
            if let Some(transport) = self.http_transport.as_deref_mut() {
                transport.cancel(handle);
            }
        }
    }

    fn http_transport_mut(&mut self) -> Option<&mut dyn HttpTransport> {
        self.http_transport
            .as_deref_mut()
            .map(|t| t as &mut dyn HttpTransport)
    }

    fn http_supports_https(&self) -> Option<bool> {
        self.http_transport
            .as_deref()
            .map(HttpTransport::supports_https)
    }

    fn socket_transport(&self) -> Option<&dyn SocketTransport> {
        self.socket_transport
            .as_deref()
            .map(|t| t as &dyn SocketTransport)
    }

    fn socket_transport_mut(&mut self) -> Option<&mut dyn SocketTransport> {
        self.socket_transport
            .as_deref_mut()
            .map(|t| t as &mut dyn SocketTransport)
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

    fn preflight_resource(&self, path: String, limit: usize, inspect: &mut dyn FnMut(&[u8])) {
        if let Ok(Some(bytes)) = self.take_or_read_resource(&path, limit) {
            inspect(&bytes);
            self.prepared_resource
                .set(Some(PreparedResource { path, bytes }));
        }
    }

    fn read_resource(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<Option<Cow<'_, [u8]>>, ExecutionError> {
        self.take_or_read_resource(path, limit)
    }

    fn profile_state(&self) -> Option<&dyn std::any::Any> {
        Some(self.records)
    }

    fn profile_state_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        if self.record_storage.is_some() {
            None
        } else {
            Some(self.records)
        }
    }

    fn commit_profile_state(
        &mut self,
        candidate: &mut dyn std::any::Any,
    ) -> Result<(), ExecutionError> {
        let records = candidate
            .downcast_mut::<SessionRecords>()
            .ok_or(ExecutionError::SessionServiceRejected)?;
        let storage = self
            .record_storage
            .as_deref_mut()
            .ok_or(ExecutionError::SessionServiceUnavailable)?;
        super::record_slot::save_to_storage(storage, self.package_digest, records)
            .map_err(|_| ExecutionError::SessionServiceRejected)?;
        *self.records = std::mem::take(records);
        Ok(())
    }

    fn notify_application(
        &mut self,
        notification: MidletNotification,
    ) -> Result<(), ExecutionError> {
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
    fn stop_on_clock_spin(&self) -> bool {
        self.stop_on_clock_spin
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
