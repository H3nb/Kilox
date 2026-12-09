// SPDX-License-Identifier: GPL-3.0-only
//! Binary serialization and validation for VM `media::Player` and `ui::UiState`.

use std::collections::VecDeque;

use kilox_host::audio::{
    AacClip, LiveMidiEvent, MidiClip, Mp3Clip, PcmClip, MAX_DECODED_AUDIO_BYTES,
    MAX_ENCODED_AUDIO_BYTES, MAX_LIVE_MIDI_BACKLOG, MAX_METADATA_ENTRIES, MAX_METADATA_KEY_BYTES,
    MAX_METADATA_VALUE_BYTES,
};

use super::objects::{
    read_object_id_vec, read_opt_object_id, write_object_id_vec, write_opt_object_id,
    MAX_UI_COLLECTION,
};
use crate::execution::midp_media as media;
use crate::execution::midp_ui::{game_canvas, screen_raster, ui};
use crate::execution::vm::MAX_THREADS;
use crate::execution::ObjectId;
use crate::snapshot::{Decoder, Encoder, SnapshotError};

const MAX_PLAYER_LISTENERS: usize = 8;
const MAX_PLAYER_EVENTS: usize = 128;

fn write_pcm_clip(enc: &mut Encoder<'_>, clip: &PcmClip) -> Result<(), SnapshotError> {
    enc.write_u32(clip.rate)?;
    enc.write_u16(clip.channels)?;
    enc.write_usize(clip.samples.len())?;
    enc.reserve(
        clip.samples
            .len()
            .checked_mul(2)
            .ok_or(SnapshotError::LimitExceeded)?,
    )?;
    for &sample in clip.samples.iter() {
        enc.write_i16(sample)?;
    }
    Ok(())
}

fn read_pcm_clip(dec: &mut Decoder<'_>) -> Result<PcmClip, SnapshotError> {
    let rate = dec.read_u32()?;
    let channels = dec.read_u16()?;
    if rate == 0 || !matches!(channels, 1 | 2) {
        return Err(SnapshotError::InvalidState);
    }
    let max_samples = MAX_DECODED_AUDIO_BYTES / 2;
    let len = dec.read_usize(max_samples)?;
    let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(len)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for &b in slice.as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(b));
    }
    Ok(PcmClip {
        rate,
        channels,
        samples: samples.into_boxed_slice(),
    })
}

pub(super) fn write_player(
    enc: &mut Encoder<'_>,
    player: &media::Player,
) -> Result<(), SnapshotError> {
    enc.write_u8(player.phase as u8)?;
    write_opt_object_id(enc, player.source)?;
    match &player.clip {
        None => enc.write_u8(0)?,
        Some(media::MediaClip::Wave(clip)) => {
            enc.write_u8(1)?;
            write_pcm_clip(enc, clip)?;
        }
        Some(media::MediaClip::Amr(clip)) => {
            enc.write_u8(2)?;
            write_pcm_clip(enc, clip)?;
        }
        Some(media::MediaClip::ToneSequence(clip)) => {
            enc.write_u8(3)?;
            write_pcm_clip(enc, clip)?;
        }
        Some(media::MediaClip::Midi(clip)) => {
            enc.write_u8(4)?;
            enc.write_len_bytes(&clip.bytes)?;
            enc.write_u64(clip.fnv64)?;
            enc.write_u64(clip.duration_nanos)?;
        }
        Some(media::MediaClip::Mp3(clip)) => {
            enc.write_u8(5)?;
            enc.write_len_bytes(&clip.bytes)?;
            enc.write_u64(clip.fnv64)?;
            enc.write_u32(clip.sample_rate_hz)?;
            enc.write_u16(clip.channels)?;
            enc.write_u64(clip.duration_nanos)?;
        }
        Some(media::MediaClip::Aac(clip)) => {
            enc.write_u8(6)?;
            enc.write_len_bytes(&clip.bytes)?;
            enc.write_u64(clip.fnv64)?;
            enc.write_u32(clip.sample_rate_hz)?;
            enc.write_u16(clip.channels)?;
            enc.write_u64(clip.duration_nanos)?;
            enc.write_bool(clip.is_isobmff)?;
        }
        Some(media::MediaClip::MidiDevice) => enc.write_u8(7)?,
    }
    enc.write_u64(player.position)?;
    enc.write_u64(player.anchor)?;
    enc.write_i32(player.loops)?;
    enc.write_i32(player.remaining)?;
    enc.write_i32(player.volume)?;
    enc.write_bool(player.muted)?;
    enc.write_i32(player.rate_milli)?;
    enc.write_i32(player.tempo_milli)?;
    enc.write_i32(player.pitch_milli)?;
    enc.write_bool(player.stop_time.is_some())?;
    if let Some(stop_time) = player.stop_time {
        enc.write_u64(stop_time)?;
    }
    enc.write_usize(player.metadata.len())?;
    for (key, value) in player.metadata.iter() {
        enc.write_len_bytes(key.as_bytes())?;
        enc.write_len_bytes(value.as_bytes())?;
    }

    match &player.midi_state {
        None => enc.write_bool(false)?,
        Some(midi) => {
            enc.write_bool(true)?;
            let (vol, bank, prog, next_seq, events) = midi.snapshot_parts();
            enc.write_bytes(vol)?;
            for &b in bank {
                enc.write_u16(b)?;
            }
            enc.write_bytes(prog)?;
            enc.write_u64(next_seq)?;
            enc.write_usize(events.len())?;
            for ev in events {
                enc.write_u64(ev.seq)?;
                enc.write_u8(ev.channel)?;
                enc.write_u8(ev.command)?;
                enc.write_u8(ev.data1)?;
                enc.write_u8(ev.data2)?;
            }
        }
    }

    write_object_id_vec(enc, &player.events.listeners)?;
    enc.write_usize(player.events.pending.len())?;
    for delivery in &player.events.pending {
        enc.write_u8(delivery.kind as u8)?;
        enc.write_u64(delivery.position)?;
        enc.write_var_u64(delivery.listener.0)?;
    }
    enc.write_bool(player.events.active.is_some())?;
    if let Some(active) = player.events.active {
        enc.write_u64(active)?;
    }
    match player.events.source_cleanup {
        None => enc.write_bool(false)?,
        Some(cleanup) => {
            enc.write_bool(true)?;
            enc.write_var_u64(cleanup.source.0)?;
            enc.write_bool(cleanup.context.is_some())?;
            if let Some(ctx) = cleanup.context {
                enc.write_u64(ctx)?;
            }
        }
    }
    Ok(())
}

pub(super) fn read_player(dec: &mut Decoder<'_>) -> Result<media::Player, SnapshotError> {
    let phase = match dec.read_u8()? {
        0 => media::PlayerPhase::Closed,
        1 => media::PlayerPhase::Unrealized,
        2 => media::PlayerPhase::Realized,
        3 => media::PlayerPhase::Prefetched,
        4 => media::PlayerPhase::Started,
        _ => return Err(SnapshotError::CorruptData),
    };
    let source = read_opt_object_id(dec)?;
    let clip = match dec.read_u8()? {
        0 => None,
        1 => Some(media::MediaClip::Wave(read_pcm_clip(dec)?)),
        2 => Some(media::MediaClip::Amr(read_pcm_clip(dec)?)),
        3 => Some(media::MediaClip::ToneSequence(read_pcm_clip(dec)?)),
        4 => {
            let bytes = dec.read_len_bytes(MAX_ENCODED_AUDIO_BYTES)?;
            let fnv64 = dec.read_u64()?;
            let duration_nanos = dec.read_u64()?;
            Some(media::MediaClip::Midi(MidiClip {
                bytes: bytes.into_boxed_slice(),
                fnv64,
                duration_nanos,
            }))
        }
        5 => {
            let bytes = dec.read_len_bytes(MAX_ENCODED_AUDIO_BYTES)?;
            let fnv64 = dec.read_u64()?;
            let sample_rate_hz = dec.read_u32()?;
            let channels = dec.read_u16()?;
            let duration_nanos = dec.read_u64()?;
            Some(media::MediaClip::Mp3(Mp3Clip {
                bytes: bytes.into_boxed_slice(),
                fnv64,
                sample_rate_hz,
                channels,
                duration_nanos,
            }))
        }
        6 => {
            let bytes = dec.read_len_bytes(MAX_ENCODED_AUDIO_BYTES)?;
            let fnv64 = dec.read_u64()?;
            let sample_rate_hz = dec.read_u32()?;
            let channels = dec.read_u16()?;
            let duration_nanos = dec.read_u64()?;
            let is_isobmff = dec.read_bool()?;
            Some(media::MediaClip::Aac(AacClip {
                bytes: bytes.into_boxed_slice(),
                fnv64,
                sample_rate_hz,
                channels,
                duration_nanos,
                is_isobmff,
            }))
        }
        7 => Some(media::MediaClip::MidiDevice),
        _ => return Err(SnapshotError::CorruptData),
    };
    let position = dec.read_u64()?;
    let anchor = dec.read_u64()?;
    let loops = dec.read_i32()?;
    let remaining = dec.read_i32()?;
    let volume = dec.read_i32()?;
    let muted = dec.read_bool()?;
    let rate_milli = dec.read_i32()?;
    let tempo_milli = dec.read_i32()?;
    let pitch_milli = dec.read_i32()?;
    let stop_time = if dec.read_bool()? {
        Some(dec.read_u64()?)
    } else {
        None
    };
    let metadata_len = dec.read_usize(MAX_METADATA_ENTRIES)?;
    let mut metadata = Vec::new();
    metadata
        .try_reserve_exact(metadata_len)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..metadata_len {
        let key_bytes = dec.read_len_bytes(MAX_METADATA_KEY_BYTES)?;
        let val_bytes = dec.read_len_bytes(MAX_METADATA_VALUE_BYTES)?;
        let key = String::from_utf8(key_bytes).map_err(|_| SnapshotError::CorruptData)?;
        let val = String::from_utf8(val_bytes).map_err(|_| SnapshotError::CorruptData)?;
        metadata.push((key.into_boxed_str(), val.into_boxed_str()));
    }

    let midi_state = if dec.read_bool()? {
        let vol = dec.read_array::<16>()?;
        let mut bank = [0u16; 16];
        for slot in &mut bank {
            *slot = dec.read_u16()?;
        }
        let prog = dec.read_array::<16>()?;
        let next_seq = dec.read_u64()?;
        let event_count = dec.read_usize(MAX_LIVE_MIDI_BACKLOG + 1)?;
        let mut events = Vec::new();
        events
            .try_reserve_exact(event_count)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..event_count {
            events.push(LiveMidiEvent {
                seq: dec.read_u64()?,
                channel: dec.read_u8()?,
                command: dec.read_u8()?,
                data1: dec.read_u8()?,
                data2: dec.read_u8()?,
            });
        }
        let state = media::MidiDeviceState::from_snapshot_parts(vol, bank, prog, next_seq, events)
            .ok_or(SnapshotError::InvalidState)?;
        Some(Box::new(state))
    } else {
        None
    };

    let listeners = read_object_id_vec(dec, MAX_PLAYER_LISTENERS)?;
    let pending_len = dec.read_usize(MAX_PLAYER_EVENTS)?;
    let mut pending = VecDeque::new();
    pending
        .try_reserve_exact(pending_len)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..pending_len {
        let kind = match dec.read_u8()? {
            0 => media::EventKind::Started,
            1 => media::EventKind::Stopped,
            2 => media::EventKind::End,
            3 => media::EventKind::Closed,
            4 => media::EventKind::Volume,
            5 => media::EventKind::Error,
            6 => media::EventKind::StoppedAtTime,
            _ => return Err(SnapshotError::CorruptData),
        };
        let pos = dec.read_u64()?;
        let listener = dec.read_var_u64()?;
        if listener == 0 {
            return Err(SnapshotError::InvalidState);
        }
        pending.push_back(media::EventDelivery {
            kind,
            position: pos,
            listener: ObjectId(listener),
        });
    }
    let active = if dec.read_bool()? {
        Some(dec.read_u64()?)
    } else {
        None
    };
    let source_cleanup = if dec.read_bool()? {
        let cleanup_source = dec.read_var_u64()?;
        if cleanup_source == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let context = if dec.read_bool()? {
            Some(dec.read_u64()?)
        } else {
            None
        };
        Some(media::SourceCleanup {
            source: ObjectId(cleanup_source),
            context,
        })
    } else {
        None
    };

    Ok(media::Player {
        phase,
        source,
        clip,
        position,
        anchor,
        loops,
        remaining,
        volume,
        muted,
        rate_milli,
        tempo_milli,
        pitch_milli,
        stop_time,
        metadata: metadata.into_boxed_slice(),
        midi_state,
        events: media::PlayerEvents {
            listeners,
            pending,
            active,
            source_cleanup,
        },
    })
}

fn write_ui_activation(
    enc: &mut Encoder<'_>,
    activation: &ui::UiActivation,
) -> Result<(), SnapshotError> {
    enc.write_u64(activation.context)?;
    enc.write_var_u64(activation.displayable.0)?;
    enc.write_u8(activation.kind)?;
    write_opt_object_id(enc, activation.graphics)?;
    match activation.delivery {
        None => enc.write_bool(false)?,
        Some(delivery) => {
            enc.write_bool(true)?;
            enc.write_var_u64(delivery.receiver.0)?;
            enc.write_var_u64(delivery.argument.0)?;
        }
    }
    Ok(())
}

fn read_ui_activation(dec: &mut Decoder<'_>) -> Result<ui::UiActivation, SnapshotError> {
    let context = dec.read_u64()?;
    let displayable = dec.read_var_u64()?;
    if displayable == 0 {
        return Err(SnapshotError::InvalidState);
    }
    let kind = dec.read_u8()?;
    let graphics = read_opt_object_id(dec)?;
    let delivery = if dec.read_bool()? {
        let receiver = dec.read_var_u64()?;
        let argument = dec.read_var_u64()?;
        if receiver == 0 || argument == 0 {
            return Err(SnapshotError::InvalidState);
        }
        Some(ui::UiDelivery {
            receiver: ObjectId(receiver),
            argument: ObjectId(argument),
        })
    } else {
        None
    };
    Ok(ui::UiActivation {
        context,
        displayable: ObjectId(displayable),
        kind,
        graphics,
        delivery,
    })
}

pub(super) fn write_ui_state(enc: &mut Encoder<'_>, ui: &ui::UiState) -> Result<(), SnapshotError> {
    enc.write_surface(&ui.screen)?;
    match &ui.last_completed_screen {
        None => enc.write_bool(false)?,
        Some(surface) => {
            enc.write_bool(true)?;
            enc.write_surface(surface)?;
        }
    }
    write_opt_object_id(enc, ui.display)?;
    write_opt_object_id(enc, ui.current)?;
    match ui.pending {
        None => enc.write_u8(0)?,
        Some(None) => enc.write_u8(1)?,
        Some(Some(id)) => {
            enc.write_u8(2)?;
            enc.write_var_u64(id.0)?;
        }
    }
    enc.write_bool(ui.foreground)?;
    enc.write_bool(ui.desired_foreground)?;
    enc.write_u8(u8::from(ui.started) | (u8::from(ui.startup_polled_shown) << 1))?;

    enc.write_usize(ui.canvases.len())?;
    for canvas in &ui.canvases {
        enc.write_var_u64(canvas.id.0)?;
        enc.write_bool(canvas.reported_height.is_some())?;
        if let Some(h) = canvas.reported_height {
            enc.write_u32(h)?;
        }
        enc.write_bool(canvas.full_screen)?;
        enc.write_bool(canvas.shown)?;
        enc.write_bool(canvas.dirty.is_some())?;
        if let Some(rect) = canvas.dirty {
            enc.write_rect(rect)?;
        }
        write_object_id_vec(enc, &canvas.commands)?;
        write_opt_object_id(enc, canvas.listener)?;
        match &canvas.game {
            None => enc.write_bool(false)?,
            Some(game) => {
                enc.write_bool(true)?;
                enc.write_var_u64(game.buffer.0)?;
                enc.write_bool(game.suppress)?;
                enc.write_u16(game.held)?;
                enc.write_u16(game.latched)?;
            }
        }
    }

    enc.write_usize(ui.screens.len())?;
    for screen in &ui.screens {
        enc.write_var_u64(screen.id.0)?;
        write_object_id_vec(enc, &screen.commands)?;
        write_opt_object_id(enc, screen.listener)?;
        enc.write_u32(screen.scroll)?;
        enc.write_bool(screen.dirty)?;
        match screen.painted_key {
            None => enc.write_bool(false)?,
            Some((title, text, constraints, scroll)) => {
                enc.write_bool(true)?;
                write_opt_object_id(enc, title)?;
                write_opt_object_id(enc, text)?;
                enc.write_i32(constraints)?;
                enc.write_u32(scroll)?;
            }
        }
    }

    match &ui.active {
        None => enc.write_bool(false)?,
        Some(active) => {
            enc.write_bool(true)?;
            write_ui_activation(enc, active)?;
        }
    }

    enc.write_usize(ui.service_waiters.len())?;
    for waiter in &ui.service_waiters {
        enc.write_u64(waiter.context)?;
        enc.write_var_u64(waiter.canvas.0)?;
    }

    enc.write_usize(ui.service_batches.len())?;
    for batch in &ui.service_batches {
        enc.write_u64(batch.paint_context)?;
        match &batch.parent {
            None => enc.write_bool(false)?,
            Some(parent) => {
                enc.write_bool(true)?;
                write_ui_activation(enc, parent)?;
            }
        }
        enc.write_usize(batch.waiters.len())?;
        for waiter in &batch.waiters {
            enc.write_u64(waiter.context)?;
            enc.write_var_u64(waiter.canvas.0)?;
        }
    }

    write_opt_object_id(enc, ui.pending_alert_return)?;
    match ui.alert {
        None => enc.write_bool(false)?,
        Some(alert) => {
            enc.write_bool(true)?;
            write_opt_object_id(enc, alert.return_to)?;
            match alert.timer {
                ui::AlertTimer::Idle => enc.write_u8(0)?,
                ui::AlertTimer::Armed(deadline) => {
                    enc.write_u8(1)?;
                    enc.write_u64(deadline)?;
                }
                ui::AlertTimer::Modal => enc.write_u8(2)?,
                ui::AlertTimer::Fired => enc.write_u8(3)?,
            }
        }
    }

    enc.write_usize(ui.serial_runnables.len())?;
    for &id in &ui.serial_runnables {
        enc.write_var_u64(id.0)?;
    }
    Ok(())
}

pub(super) fn read_ui_state(
    dec: &mut Decoder<'_>,
    expected_dims: (u32, u32),
) -> Result<ui::UiState, SnapshotError> {
    let screen = dec.read_surface()?;
    if screen.dimensions() != expected_dims {
        return Err(SnapshotError::ProgramMismatch);
    }
    let last_completed_screen = if dec.read_bool()? {
        let surface = dec.read_surface()?;
        if surface.dimensions() != expected_dims {
            return Err(SnapshotError::ProgramMismatch);
        }
        Some(surface)
    } else {
        None
    };
    let display = read_opt_object_id(dec)?;
    let current = read_opt_object_id(dec)?;
    let pending = match dec.read_u8()? {
        0 => None,
        1 => Some(None),
        2 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Some(Some(ObjectId(id)))
        }
        _ => return Err(SnapshotError::CorruptData),
    };
    let foreground = dec.read_bool()?;
    let desired_foreground = dec.read_bool()?;
    let started_flags = dec.read_u8()?;
    if started_flags > 3 {
        return Err(SnapshotError::CorruptData);
    }
    let (started, startup_polled_shown) = (started_flags & 1 != 0, started_flags & 2 != 0);

    let canvas_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut canvases = Vec::new();
    canvases
        .try_reserve_exact(canvas_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..canvas_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let reported_height = dec.read_bool()?.then(|| dec.read_u32()).transpose()?;
        let full_screen = dec.read_bool()?;
        let shown = dec.read_bool()?;
        let dirty = dec.read_bool()?.then(|| dec.read_rect()).transpose()?;
        let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
        let listener = read_opt_object_id(dec)?;
        let game = if dec.read_bool()? {
            let buffer = dec.read_var_u64()?;
            if buffer == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Some(game_canvas::GameCanvasState {
                buffer: ObjectId(buffer),
                suppress: dec.read_bool()?,
                held: dec.read_u16()?,
                latched: dec.read_u16()?,
            })
        } else {
            None
        };
        canvases.push(ui::CanvasState {
            id: ObjectId(id),
            reported_height,
            full_screen,
            shown,
            dirty,
            commands,
            listener,
            game,
        });
    }

    let screen_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut screens = Vec::new();
    screens
        .try_reserve_exact(screen_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..screen_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
        let listener = read_opt_object_id(dec)?;
        let scroll = dec.read_u32()?;
        let dirty = dec.read_bool()?;
        let painted_key = if dec.read_bool()? {
            Some((
                read_opt_object_id(dec)?,
                read_opt_object_id(dec)?,
                dec.read_i32()?,
                dec.read_u32()?,
            ))
        } else {
            None
        };
        screens.push(ui::ScreenState {
            id: ObjectId(id),
            commands,
            listener,
            scroll,
            dirty,
            painted_key,
        });
    }

    let active = if dec.read_bool()? {
        Some(read_ui_activation(dec)?)
    } else {
        None
    };

    let waiter_count = dec.read_usize(MAX_THREADS)?;
    let mut service_waiters = Vec::new();
    service_waiters
        .try_reserve_exact(waiter_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..waiter_count {
        let context = dec.read_u64()?;
        let canvas = dec.read_var_u64()?;
        if canvas == 0 {
            return Err(SnapshotError::InvalidState);
        }
        service_waiters.push(ui::UiServiceWaiter {
            context,
            canvas: ObjectId(canvas),
        });
    }

    let batch_count = dec.read_usize(MAX_THREADS)?;
    let mut service_batches = Vec::new();
    service_batches
        .try_reserve_exact(batch_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..batch_count {
        let paint_context = dec.read_u64()?;
        let parent = if dec.read_bool()? {
            Some(read_ui_activation(dec)?)
        } else {
            None
        };
        let bw_count = dec.read_usize(MAX_THREADS)?;
        let mut waiters = Vec::new();
        waiters
            .try_reserve_exact(bw_count)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..bw_count {
            let context = dec.read_u64()?;
            let canvas = dec.read_var_u64()?;
            if canvas == 0 {
                return Err(SnapshotError::InvalidState);
            }
            waiters.push(ui::UiServiceWaiter {
                context,
                canvas: ObjectId(canvas),
            });
        }
        service_batches.push(ui::UiServiceBatch {
            paint_context,
            parent,
            waiters,
        });
    }

    let pending_alert_return = read_opt_object_id(dec)?;
    let alert = if dec.read_bool()? {
        let return_to = read_opt_object_id(dec)?;
        let timer = match dec.read_u8()? {
            0 => ui::AlertTimer::Idle,
            1 => ui::AlertTimer::Armed(dec.read_u64()?),
            2 => ui::AlertTimer::Modal,
            3 => ui::AlertTimer::Fired,
            _ => return Err(SnapshotError::CorruptData),
        };
        Some(ui::AlertPresentation { return_to, timer })
    } else {
        None
    };

    let serial_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut serial_runnables = VecDeque::new();
    serial_runnables
        .try_reserve_exact(serial_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..serial_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        serial_runnables.push_back(ObjectId(id));
    }
    Ok(ui::UiState {
        screen,
        raster: screen_raster::ScreenRaster::default(),
        last_completed_screen,
        display,
        current,
        pending,
        foreground,
        desired_foreground,
        started,
        startup_polled_shown,
        canvases,
        screens,
        form_objects: Vec::new(),
        active,
        service_waiters,
        service_batches,
        pending_alert_return,
        alert,
        serial_runnables,
    })
}
