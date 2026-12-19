// SPDX-License-Identifier: MPL-2.0
//! Session- and MIDlet-level binary snapshots over `kilox-vm`'s wire codec.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::records::{RecordError, SessionRecords};
use kilox_host::{PlatformRequest, PlatformRequestDisposition, Surface};
use kilox_vm::execution::{
    read_activation_error, read_object_id, read_scheduler_failure_unchecked,
    write_activation_error, write_object_id, write_scheduler_failure, ExecutionError,
    StagedSchedulerSnapshot,
};
use kilox_vm::snapshot::{Decoder, Encoder, SnapshotError, SNAPSHOT_SCHEMA_VERSION};

use super::midlet::Lifecycle;
use super::resource_streams::ResourceStreams;
use super::services::MAX_PLATFORM_REQUEST_UNITS;
use super::wall_clock::WallClock;
use super::{
    record_slot, BootPhase, HeadlessSession, MidletFault, MidletOperation, MidletRuntime,
    MidletState, SessionTimeline,
};
use crate::archive::ArchiveError;

/// Magic header for `kilox-midp` session, runtime, and engine snapshots.
const SESSION_SNAPSHOT_MAGIC: [u8; 8] = *b"KLOXST\0\0";

const KIND_SESSION: u8 = 1;
const KIND_MIDLET: u8 = 2;
const KIND_ENGINE: u8 = 3;

struct StagedSession {
    surface: Option<Surface>,
    scheduler: StagedSchedulerSnapshot,
    records: SessionRecords,
    timeline: SessionTimeline,
    wall_clock: Option<WallClock>,
    pacing_fractions: (u8, u8),
    streams: ResourceStreams,
    pending_platform_request: Option<PlatformRequest>,
    next_platform_request_sequence: u64,
    paused: bool,
}

impl HeadlessSession {
    /// Captures a complete binary snapshot of this session (VM heap, threads,
    /// UI surface, RMS records, virtual timeline, wall clock, and resource streams).
    pub fn save_snapshot(&mut self) -> Result<Vec<u8>, SnapshotError> {
        let mut out = Vec::new();
        self.save_snapshot_into(&mut out)?;
        Ok(out)
    }

    /// Captures a complete binary snapshot into a caller-reusable buffer.
    pub fn save_snapshot_into(&mut self, out: &mut Vec<u8>) -> Result<(), SnapshotError> {
        out.clear();
        let mut enc = Encoder::new(out);
        self.write_envelope_header(&mut enc, KIND_SESSION)?;
        self.write_session_payload(&mut enc)?;
        enc.finish_crc32()?;
        Ok(())
    }

    /// Restores a session snapshot atomically. Any validation, version, package,
    /// program, or durable RMS commit error leaves the live session untouched.
    pub fn restore_snapshot(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut dec = Decoder::new_checked_crc32(bytes)?;
        self.read_envelope_header(&mut dec, &[KIND_SESSION])?;
        let staged = self.stage_session_payload(&mut dec)?;
        dec.expect_eof()?;
        self.commit_staged_session(staged)
    }

    fn write_envelope_header(&self, enc: &mut Encoder<'_>, kind: u8) -> Result<(), SnapshotError> {
        let dims = self.surface_dimensions();
        enc.write_bytes(&SESSION_SNAPSHOT_MAGIC)?;
        enc.write_u32(SNAPSHOT_SCHEMA_VERSION)?;
        enc.write_u8(kind)?;
        enc.write_bytes(&self.package_digest)?;
        enc.write_bytes(&self.scheduler.program_layout_digest())?;
        enc.write_u32(dims.0)?;
        enc.write_u32(dims.1)?;
        Ok(())
    }

    fn read_envelope_header(
        &self,
        dec: &mut Decoder<'_>,
        expected: &[u8],
    ) -> Result<u8, SnapshotError> {
        let magic = dec.read_array::<8>()?;
        if magic != SESSION_SNAPSHOT_MAGIC {
            return Err(SnapshotError::InvalidMagic);
        }
        let version = dec.read_u32()?;
        if version != SNAPSHOT_SCHEMA_VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                found: version,
                expected: SNAPSHOT_SCHEMA_VERSION,
            });
        }
        let kind = dec.read_u8()?;
        if !expected.contains(&kind) {
            return Err(SnapshotError::InvalidState);
        }
        let pkg = dec.read_array::<32>()?;
        if pkg != self.package_digest {
            return Err(SnapshotError::PackageMismatch);
        }
        let prog = dec.read_array::<32>()?;
        if prog != self.scheduler.program_layout_digest() {
            return Err(SnapshotError::ProgramMismatch);
        }
        let width = dec.read_u32()?;
        let height = dec.read_u32()?;
        let expected = self.surface_dimensions();
        let dims_match = if self.surface.is_none() {
            (width, height) == expected || (width, height) == (expected.1, expected.0)
        } else {
            (width, height) == expected
        };
        if !dims_match {
            return Err(SnapshotError::ProgramMismatch);
        }
        Ok(kind)
    }

    fn surface_dimensions(&self) -> (u32, u32) {
        self.surface
            .as_ref()
            .or_else(|| self.scheduler.ui_surface())
            .map(Surface::dimensions)
            .unwrap_or((0, 0))
    }

    fn write_session_payload(&mut self, enc: &mut Encoder<'_>) -> Result<(), SnapshotError> {
        match &self.surface {
            None => enc.write_bool(false)?,
            Some(surface) => {
                enc.write_bool(true)?;
                enc.write_surface(surface)?;
            }
        }
        self.scheduler.save_snapshot_payload(enc)?;

        let wire_len = self.records.wire_len();
        if wire_len > self.records.limits().max_wire_bytes() {
            return Err(SnapshotError::LimitExceeded);
        }
        let mut records_bytes = Vec::new();
        records_bytes
            .try_reserve_exact(wire_len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        self.records.encode_into(&mut records_bytes);
        enc.write_len_bytes(&records_bytes)?;

        self.timeline.write_snapshot(enc)?;
        match self.wall_clock {
            None => enc.write_bool(false)?,
            Some(clock) => {
                enc.write_bool(true)?;
                let (millis, nanos) = clock.parts();
                enc.write_i64(millis)?;
                enc.write_u32(nanos)?;
            }
        }
        let (nanos_fraction, steps_fraction) = self.pacing.fractions();
        enc.write_u8(nanos_fraction)?;
        enc.write_u8(steps_fraction)?;
        self.streams.write_snapshot(enc)?;

        match &self.pending_platform_request {
            None => enc.write_bool(false)?,
            Some(request) => {
                enc.write_bool(true)?;
                enc.write_u64(request.sequence)?;
                enc.write_u8(match request.disposition {
                    PlatformRequestDisposition::Concurrent => 0,
                    PlatformRequestDisposition::AfterMidletExit => 1,
                    _ => 1,
                })?;
                enc.write_usize(request.url.len())?;
                for &unit in request.url.iter() {
                    enc.write_u16(unit)?;
                }
            }
        }
        enc.write_u64(self.next_platform_request_sequence)?;
        enc.write_bool(self.paused)?;
        Ok(())
    }

    fn stage_session_payload(&self, dec: &mut Decoder<'_>) -> Result<StagedSession, SnapshotError> {
        let has_private_surface = dec.read_bool()?;
        let surface = match (has_private_surface, &self.surface) {
            (false, None) => None,
            (true, Some(existing)) => {
                let s = dec.read_surface()?;
                if s.dimensions() != existing.dimensions() {
                    return Err(SnapshotError::ProgramMismatch);
                }
                Some(s)
            }
            _ => return Err(SnapshotError::ProgramMismatch),
        };

        let archive = self.archive.as_archive();
        let scheduler = self.scheduler.stage_snapshot_payload(dec, |path, limit| {
            archive.read_bounded(path, limit).map_err(|err| match err {
                ArchiveError::LimitExceeded => ExecutionError::ArrayLimitExceeded,
                _ => ExecutionError::SessionServiceRejected,
            })
        })?;

        let max_wire_bytes = self.records.limits().max_wire_bytes();
        let records_bytes = dec.read_len_bytes(max_wire_bytes)?;
        let records = SessionRecords::decode_with_limits(&records_bytes, self.records.limits())
            .map_err(|err| match err {
                RecordError::LimitExceeded => SnapshotError::LimitExceeded,
                RecordError::AllocationFailed => SnapshotError::AllocationFailed,
                _ => SnapshotError::InvalidState,
            })?;

        let timeline = SessionTimeline::read_snapshot(dec)?;
        let wall_clock = if dec.read_bool()? {
            let millis = dec.read_i64()?;
            let nanos = dec.read_u32()?;
            Some(WallClock::from_parts(millis, nanos).ok_or(SnapshotError::InvalidState)?)
        } else {
            None
        };
        let nanos_fraction = dec.read_u8()?;
        let steps_fraction = dec.read_u8()?;
        if nanos_fraction >= 100 || steps_fraction >= 100 {
            return Err(SnapshotError::InvalidState);
        }
        let streams = ResourceStreams::read_snapshot(dec)?;

        let pending_platform_request = if dec.read_bool()? {
            let sequence = dec.read_u64()?;
            let disposition = match dec.read_u8()? {
                0 => PlatformRequestDisposition::Concurrent,
                1 => PlatformRequestDisposition::AfterMidletExit,
                _ => return Err(SnapshotError::CorruptData),
            };
            let url_len = dec.read_usize(MAX_PLATFORM_REQUEST_UNITS)?;
            let mut url = Vec::new();
            url.try_reserve_exact(url_len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..url_len {
                url.push(dec.read_u16()?);
            }
            Some(PlatformRequest {
                sequence,
                url: url.into_boxed_slice(),
                disposition,
            })
        } else {
            None
        };
        let next_platform_request_sequence = dec.read_u64()?;
        let paused = dec.read_bool()?;

        Ok(StagedSession {
            surface,
            scheduler,
            records,
            timeline,
            wall_clock,
            pacing_fractions: (nanos_fraction, steps_fraction),
            streams,
            pending_platform_request,
            next_platform_request_sequence,
            paused,
        })
    }

    fn commit_staged_session(&mut self, staged: StagedSession) -> Result<(), SnapshotError> {
        // Persist restored RMS to durable storage BEFORE mutating live VM state so
        // an I/O failure rolls back cleanly without diverging memory from disk.
        if let Some(storage) = self.record_storage.as_deref_mut() {
            record_slot::save_to_storage(storage, &self.package_digest, &staged.records)
                .map_err(|_| SnapshotError::RecordStorageCommit)?;
        }
        self.surface = staged.surface;
        self.scheduler.commit_staged_snapshot(staged.scheduler);
        self.records = staged.records;
        self.timeline = staged.timeline;
        self.wall_clock = staged.wall_clock;
        let _ = self
            .pacing
            .set_fractions(staged.pacing_fractions.0, staged.pacing_fractions.1);
        self.streams = staged.streams;
        self.pending_platform_request = staged.pending_platform_request;
        self.next_platform_request_sequence = staged.next_platform_request_sequence;
        self.paused = staged.paused;
        Ok(())
    }
}

impl MidletRuntime {
    /// Captures a complete binary snapshot of this MIDlet runtime (session + AMS lifecycle).
    pub fn save_snapshot(&mut self) -> Result<Vec<u8>, SnapshotError> {
        let mut out = Vec::new();
        self.save_snapshot_into(&mut out)?;
        Ok(out)
    }

    /// Captures a complete binary snapshot into a caller-reusable buffer.
    pub fn save_snapshot_into(&mut self, out: &mut Vec<u8>) -> Result<(), SnapshotError> {
        out.clear();
        let mut enc = Encoder::new(out);
        self.session.write_envelope_header(&mut enc, KIND_MIDLET)?;
        self.session.write_session_payload(&mut enc)?;
        write_midlet_tail(&mut enc, self.lifecycle, self.fault)?;
        enc.finish_crc32()?;
        Ok(())
    }

    /// Restores a MIDlet runtime snapshot atomically.
    pub fn restore_snapshot(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut dec = Decoder::new_checked_crc32(bytes)?;
        self.session
            .read_envelope_header(&mut dec, &[KIND_MIDLET])?;
        let staged = self.session.stage_session_payload(&mut dec)?;
        let (lifecycle, fault) = read_midlet_tail(&mut dec)?;
        dec.expect_eof()?;
        self.session.commit_staged_session(staged)?;
        self.fresh = false;
        self.lifecycle = lifecycle;
        self.lifecycle_exception = None;
        self.fault = fault;
        Ok(())
    }

    /// Captures a snapshot carrying one host-defined engine state byte (used by `kilox-ffi`).
    #[doc(hidden)]
    pub fn save_engine_snapshot_into(
        &mut self,
        engine_tag: u8,
        out: &mut Vec<u8>,
    ) -> Result<(), SnapshotError> {
        out.clear();
        let mut enc = Encoder::new(out);
        self.session.write_envelope_header(&mut enc, KIND_ENGINE)?;
        self.session.write_session_payload(&mut enc)?;
        write_midlet_tail(&mut enc, self.lifecycle, self.fault)?;
        enc.write_u8(engine_tag)?;
        enc.finish_crc32()?;
        Ok(())
    }

    /// Restores an engine snapshot atomically, returning its stored engine state byte.
    #[doc(hidden)]
    pub fn restore_engine_snapshot(
        &mut self,
        bytes: &[u8],
        validate_tag: impl FnOnce(u8) -> bool,
    ) -> Result<u8, SnapshotError> {
        self.restore_tagged(bytes, &[KIND_ENGINE], |tag, _| {
            tag.filter(|&value| validate_tag(value))
                .ok_or(SnapshotError::CorruptData)
        })
    }

    /// Writes the shared v4 frontend format with its explicit startup continuation.
    pub fn save_frontend_snapshot_into(
        &mut self,
        phase: BootPhase,
        out: &mut Vec<u8>,
    ) -> Result<(), SnapshotError> {
        if !phase.accepts(self.lifecycle) {
            return Err(SnapshotError::IncompatibleBootPhase);
        }
        self.save_engine_snapshot_into(phase.to_byte(), out)
    }

    /// Checks the continuation before durable commit. Legacy Desktop saves
    /// without a tag are unambiguous only after activation has completed.
    pub fn restore_frontend_snapshot(
        &mut self,
        bytes: &[u8],
        accept: impl FnOnce(BootPhase) -> bool,
    ) -> Result<BootPhase, SnapshotError> {
        self.restore_tagged(bytes, &[KIND_ENGINE, KIND_MIDLET], |tag, lifecycle| {
            let phase = match tag {
                Some(value) => BootPhase::from_byte(value).ok_or(SnapshotError::CorruptData)?,
                None if lifecycle.state == Some(MidletState::Active)
                    && lifecycle.pending.is_none() =>
                {
                    BootPhase::Ready
                }
                None => return Err(SnapshotError::IncompatibleBootPhase),
            };
            if !phase.accepts(lifecycle) || !accept(phase) {
                return Err(SnapshotError::IncompatibleBootPhase);
            }
            Ok(phase)
        })
    }

    fn restore_tagged<T>(
        &mut self,
        bytes: &[u8],
        kinds: &[u8],
        decode: impl FnOnce(Option<u8>, Lifecycle) -> Result<T, SnapshotError>,
    ) -> Result<T, SnapshotError> {
        let mut dec = Decoder::new_checked_crc32(bytes)?;
        let kind = self.session.read_envelope_header(&mut dec, kinds)?;
        let staged = self.session.stage_session_payload(&mut dec)?;
        let (lifecycle, fault) = read_midlet_tail(&mut dec)?;
        let tag = if kind == KIND_ENGINE {
            Some(dec.read_u8()?)
        } else {
            None
        };
        let engine_tag = decode(tag, lifecycle)?;
        let matches = |name: &[u8], descriptor: &[u8]| {
            self.session.scheduler().staged_launch_matches(
                &staged.scheduler,
                name,
                descriptor,
                lifecycle.pending.is_none(),
            )
        };
        let valid_root = match lifecycle.pending {
            Some(MidletOperation::Construct) => matches(b"<init>", b"()V"),
            Some(MidletOperation::Start) => matches(b"startApp", b"()V"),
            Some(MidletOperation::Pause) => matches(b"pauseApp", b"()V"),
            Some(MidletOperation::Destroy { .. }) => matches(b"destroyApp", b"(Z)V"),
            None => {
                matches(b"startApp", b"()V")
                    || matches(b"destroyApp", b"(Z)V")
                    || (lifecycle.state != Some(MidletState::Active)
                        && matches(b"pauseApp", b"()V"))
                    || (lifecycle.state == Some(MidletState::Destroyed)
                        && matches(b"<init>", b"()V"))
            }
        };
        if !valid_root {
            return Err(SnapshotError::IncompatibleBootPhase);
        }

        dec.expect_eof()?;
        self.session.commit_staged_session(staged)?;
        self.fresh = false;
        self.lifecycle = lifecycle;
        self.lifecycle_exception = None;
        self.fault = fault;
        Ok(engine_tag)
    }
}

fn write_opt_midlet_state(
    enc: &mut Encoder<'_>,
    state: Option<MidletState>,
) -> Result<(), SnapshotError> {
    enc.write_u8(match state {
        None => 0,
        Some(MidletState::Paused) => 1,
        Some(MidletState::Active) => 2,
        Some(MidletState::Destroyed) => 3,
    })
}

fn read_opt_midlet_state(dec: &mut Decoder<'_>) -> Result<Option<MidletState>, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(None),
        1 => Ok(Some(MidletState::Paused)),
        2 => Ok(Some(MidletState::Active)),
        3 => Ok(Some(MidletState::Destroyed)),
        _ => Err(SnapshotError::CorruptData),
    }
}

fn write_midlet_tail(
    enc: &mut Encoder<'_>,
    lifecycle: Lifecycle,
    fault: Option<MidletFault>,
) -> Result<(), SnapshotError> {
    write_opt_midlet_state(enc, lifecycle.state)?;
    match lifecycle.pending {
        None => enc.write_u8(0)?,
        Some(MidletOperation::Construct) => enc.write_u8(1)?,
        Some(MidletOperation::Start) => enc.write_u8(2)?,
        Some(MidletOperation::Pause) => enc.write_u8(3)?,
        Some(MidletOperation::Destroy {
            unconditional: false,
        }) => enc.write_u8(4)?,
        Some(MidletOperation::Destroy {
            unconditional: true,
        }) => enc.write_u8(5)?,
    }
    write_opt_midlet_state(enc, lifecycle.notified_state)?;
    enc.write_bool(lifecycle.resume_requested)?;

    match fault {
        None => enc.write_u8(0)?,
        Some(MidletFault::Execution(failure)) => {
            enc.write_u8(1)?;
            write_scheduler_failure(enc, failure)?;
        }
        Some(MidletFault::UnsupportedException(id)) => {
            enc.write_u8(2)?;
            write_object_id(enc, id)?;
        }
        Some(MidletFault::Activation(err)) => {
            enc.write_u8(3)?;
            write_activation_error(enc, err)?;
        }
        Some(MidletFault::InvalidCompletion) => enc.write_u8(4)?,
    }
    Ok(())
}

fn read_midlet_tail(
    dec: &mut Decoder<'_>,
) -> Result<(Lifecycle, Option<MidletFault>), SnapshotError> {
    let state = read_opt_midlet_state(dec)?;
    let pending = match dec.read_u8()? {
        0 => None,
        1 => Some(MidletOperation::Construct),
        2 => Some(MidletOperation::Start),
        3 => Some(MidletOperation::Pause),
        4 => Some(MidletOperation::Destroy {
            unconditional: false,
        }),
        5 => Some(MidletOperation::Destroy {
            unconditional: true,
        }),
        _ => return Err(SnapshotError::CorruptData),
    };
    let notified_state = read_opt_midlet_state(dec)?;
    let resume_requested = dec.read_bool()?;

    let fault = match dec.read_u8()? {
        0 => None,
        1 => Some(MidletFault::Execution(read_scheduler_failure_unchecked(
            dec,
        )?)),
        2 => Some(MidletFault::UnsupportedException(read_object_id(dec)?)),
        3 => Some(MidletFault::Activation(read_activation_error(dec)?)),
        4 => Some(MidletFault::InvalidCompletion),
        _ => return Err(SnapshotError::CorruptData),
    };

    Ok((
        Lifecycle {
            state,
            pending,
            notified_state,
            resume_requested,
        },
        fault,
    ))
}
