// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use kilox_host::audio::{PcmClip, MAX_ENCODED_AUDIO_BYTES};

use crate::profile::vm::{
    heap_object_mut, ClassId, ExecutionError, IntMachine, MachineOutcome, ObjectBody, ObjectId,
    SessionServiceHandler, Step, TraceCategory, Value,
};
use kilox_vm::execution::cldc::byte_io::integer;
use kilox_vm::execution::cldc::strings::StringFault;

use super::binding::Call;
use super::events::Kind;
use super::mime::{text_matches, ParsedLocator};
use super::tone;
use super::{
    get, MediaClip, Phase, INVALID, KILOX_METADATA_CONTROL, KILOX_MIDI_CONTROL,
    KILOX_PITCH_CONTROL, KILOX_RATE_CONTROL, KILOX_STOP_TIME_CONTROL, KILOX_TEMPO_CONTROL,
    KILOX_TIME_BASE, KILOX_TONE_CONTROL, WRONG_STATE,
};

pub(crate) trait MediaDispatchExt {
    fn media_player_call(
        &mut self,
        call: Call,
        receiver: ObjectId,
        argument: Value,
        now: u64,
    ) -> Result<Option<Value>, StringFault>;
    fn call_media(
        &mut self,
        call: Call,
        args: [Value; 4],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, StringFault>;
    fn step_media(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step;
}

impl MediaDispatchExt for IntMachine {
    fn media_player_call(
        &mut self,
        call: Call,
        receiver: ObjectId,
        argument: Value,
        now: u64,
    ) -> Result<Option<Value>, StringFault> {
        let state = get(&self.objects, self.profile.arena(), receiver)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return match call {
                Call::State => Ok(Some(Value::Int(Phase::Closed.guest_code()))),
                Call::Close => Ok(Some(Value::Null)),
                _ => Err(WRONG_STATE),
            };
        }
        if state.phase == Phase::Unrealized
            && matches!(
                call,
                Call::Seek | Call::ContentType | Call::GetControl | Call::GetControls
            )
        {
            return Err(WRONG_STATE);
        }
        match call {
            Call::ContentType => {
                let mime = state
                    .clip
                    .as_ref()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .content_type();
                return Ok(Some(Value::Object(self.media_string(mime)?)));
            }
            Call::GetControl => {
                if argument == Value::Null {
                    return Err(INVALID);
                }
                let is_tone = state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence);
                let supports_tempo = state.clip.as_ref().is_some_and(MediaClip::supports_tempo);
                let supports_midi = state
                    .clip
                    .as_ref()
                    .is_some_and(MediaClip::supports_midi_control);
                let has_metadata = !state.metadata.is_empty();
                let name = self.string_value(argument)?;
                let is_volume = text_matches(name, "VolumeControl")
                    || text_matches(name, "javax.microedition.media.control.VolumeControl");
                if is_volume {
                    return Ok(Some(Value::Object(receiver)));
                }
                let target_class: Option<&[u8]> = if is_tone
                    && (text_matches(name, "ToneControl")
                        || text_matches(name, "javax.microedition.media.control.ToneControl"))
                {
                    Some(KILOX_TONE_CONTROL)
                } else if supports_tempo
                    && (text_matches(name, "TempoControl")
                        || text_matches(name, "javax.microedition.media.control.TempoControl"))
                {
                    Some(KILOX_TEMPO_CONTROL)
                } else if text_matches(name, "RateControl")
                    || text_matches(name, "javax.microedition.media.control.RateControl")
                {
                    if supports_tempo
                        && self
                            .program
                            .class_environment
                            .id_for_name(KILOX_TEMPO_CONTROL)
                            .is_some()
                    {
                        Some(KILOX_TEMPO_CONTROL)
                    } else {
                        Some(KILOX_RATE_CONTROL)
                    }
                } else if text_matches(name, "PitchControl")
                    || text_matches(name, "javax.microedition.media.control.PitchControl")
                {
                    Some(KILOX_PITCH_CONTROL)
                } else if supports_midi
                    && (text_matches(name, "MIDIControl")
                        || text_matches(name, "javax.microedition.media.control.MIDIControl"))
                {
                    Some(KILOX_MIDI_CONTROL)
                } else if text_matches(name, "StopTimeControl")
                    || text_matches(name, "javax.microedition.media.control.StopTimeControl")
                {
                    Some(KILOX_STOP_TIME_CONTROL)
                } else if has_metadata
                    && (text_matches(name, "MetaDataControl")
                        || text_matches(name, "javax.microedition.media.control.MetaDataControl"))
                {
                    Some(KILOX_METADATA_CONTROL)
                } else {
                    None
                };
                if let Some(class_name) = target_class {
                    let ctrl = self
                        .allocate_companion_instance(class_name, vec![Value::Object(receiver)])?;
                    return Ok(Some(ctrl.map_or(Value::Null, Value::Object)));
                }
                return Ok(Some(Value::Null));
            }
            Call::GetControls => {
                let is_tone = state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence);
                let supports_tempo = state.clip.as_ref().is_some_and(MediaClip::supports_tempo);
                let supports_midi = state
                    .clip
                    .as_ref()
                    .is_some_and(MediaClip::supports_midi_control);
                let has_metadata = !state.metadata.is_empty();
                let mut extras: [Option<ObjectId>; 6] = [None; 6];
                let mut extra_count = 0usize;
                if is_tone {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_TONE_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                if supports_tempo {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_TEMPO_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    } else if let Some(id) = self.allocate_companion_instance(
                        KILOX_RATE_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                } else if let Some(id) = self.allocate_companion_instance(
                    KILOX_RATE_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if let Some(id) = self.allocate_companion_instance(
                    KILOX_PITCH_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if supports_midi {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_MIDI_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                if let Some(id) = self.allocate_companion_instance(
                    KILOX_STOP_TIME_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if has_metadata {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_METADATA_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                let class = self
                    .program
                    .class_environment
                    .reference_array_of(self.midp_id(MidpClass::MediaControl))
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let count = 1 + extra_count;
                let id = self.allocate_array(class, count)?;
                let ObjectBody::ReferenceArray(values) =
                    &mut heap_object_mut(&mut self.objects, id)
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .body
                else {
                    unreachable!("reference array");
                };
                values[0] = receiver;
                for (slot, ctrl) in values[1..].iter_mut().zip(extras[..extra_count].iter()) {
                    if let Some(ctrl_id) = ctrl {
                        *slot = *ctrl_id;
                    }
                }
                return Ok(Some(Value::Object(id)));
            }
            Call::GetTimeBase => {
                let tb = self.allocate_companion_instance(KILOX_TIME_BASE, Vec::new())?;
                return Ok(Some(tb.map_or(Value::Null, Value::Object)));
            }
            _ => {}
        }
        let Some(state) = self.profile_player_mut(receiver) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if call != Call::Close && state.deadline().is_some_and(|deadline| deadline <= now) {
            state.sync_due(now)?;
        } else {
            state.sync(now);
        }
        let value = match call {
            Call::Realize => {
                if state.phase == Phase::Unrealized {
                    state.phase = Phase::Realized;
                }
                None
            }
            Call::Prefetch => {
                if matches!(state.phase, Phase::Unrealized | Phase::Realized) {
                    state.phase = Phase::Prefetched;
                }
                None
            }
            Call::Start => {
                if state.phase != Phase::Started {
                    let start_position =
                        if !state.is_midi_device() && state.position == state.duration() {
                            0
                        } else {
                            state.position
                        };
                    let immediate_stop = state
                        .stop_time
                        .is_some_and(|target| start_position >= target);
                    let empty = !immediate_stop && !state.is_midi_device() && state.duration() == 0;
                    state
                        .events
                        .reserve(1 + u128::from(immediate_stop || empty))?;
                    state.start(now);
                    state.events.emit(Kind::Started, start_position);
                    if immediate_stop {
                        state.events.emit(Kind::StoppedAtTime, state.position);
                    } else if empty {
                        state.events.emit(Kind::End, 0);
                    }
                }
                None
            }
            Call::Stop | Call::Deallocate => {
                if state.phase == Phase::Started {
                    state.events.reserve(1)?;
                    state.stop(now);
                    state.events.emit(Kind::Stopped, state.position);
                }
                if call == Call::Deallocate && state.phase == Phase::Prefetched {
                    state.phase = Phase::Realized;
                }
                None
            }
            Call::Close => Some(
                state
                    .close_with_event(Kind::Closed)?
                    .map_or(Value::Null, Value::Object),
            ),
            Call::AddListener => {
                if let Value::Object(listener) = argument {
                    state.events.add(listener)?;
                }
                None
            }
            Call::RemoveListener => {
                if let Value::Object(listener) = argument {
                    state.events.listeners.retain(|id| *id != listener);
                }
                None
            }
            Call::State => Some(Value::Int(state.phase.guest_code())),
            Call::Seek => {
                let Value::Long(micros) = argument else {
                    unreachable!("verified media time");
                };
                Some(Value::Long(state.seek(micros)))
            }
            Call::Position => Some(Value::Long((state.position / 1_000) as i64)),
            Call::Duration => Some(Value::Long(if state.is_midi_device() {
                -1
            } else {
                (state.duration() / 1_000) as i64
            })),
            Call::SetLoops => {
                let loops = integer(argument);
                if state.phase == Phase::Started {
                    return Err(WRONG_STATE);
                }
                if loops == 0 || loops < -1 {
                    return Err(INVALID);
                }
                state.loops = loops;
                state.remaining = loops;
                None
            }
            Call::SetTimeBase => {
                if state.phase == Phase::Started || state.phase == Phase::Unrealized {
                    return Err(WRONG_STATE);
                }
                None
            }
            Call::SetLevel => {
                let volume = integer(argument).clamp(0, 100);
                if state.volume != volume {
                    state.events.reserve(1)?;
                    state.volume = volume;
                    state.events.emit(Kind::Volume, 0);
                }
                Some(Value::Int(state.volume))
            }
            Call::GetLevel => Some(Value::Int(state.volume)),
            Call::SetMute => {
                let muted = integer(argument) & 1 != 0;
                if state.muted != muted {
                    state.events.reserve(1)?;
                    state.muted = muted;
                    state.events.emit(Kind::Volume, 0);
                }
                None
            }
            Call::IsMuted => Some(Value::Int(i32::from(state.muted))),
            _ => unreachable!("instance media operation"),
        };
        Ok(value)
    }
    fn call_media(
        &mut self,
        call: Call,
        args: [Value; 4],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, StringFault> {
        let aac_supported = || services.and_then(SessionServiceHandler::aac_playback_supported);
        let result = match call {
            Call::CheckStream => {
                if args[0] == Value::Null {
                    return Err(INVALID);
                }
                self.parse_media_mime(args[1])?;
                None
            }
            Call::GrowStreamBuffer => Some(self.grow_media_stream_buffer(args[0])?),
            Call::Accumulate => {
                let count = integer(args[0]);
                let offset = integer(args[1]);
                let capacity = integer(args[2]);
                let next = offset
                    .checked_add(count)
                    .filter(|&n| count > 0 && offset >= 0 && n <= capacity)
                    .ok_or(StringFault::Guest(ClassId::IoException))?;
                Some(Value::Int(next))
            }
            Call::CheckEnd => {
                if args[0] != Value::Int(-1) {
                    return Err(self.unsupported_media());
                }
                None
            }
            Call::CreateStream => {
                let (Value::Object(source), mime_value, Value::Object(buffer), Value::Int(len)) =
                    (args[0], args[1], args[2], args[3])
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let expected = self.parse_media_mime(mime_value)?;
                let bytes = self
                    .byte_array(buffer)
                    .and_then(|bytes| bytes.get(..usize::try_from(len).ok()?))
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(bytes.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                owned.extend(bytes.iter().map(|&byte| byte as u8));
                Some(self.install_player(&owned, expected, Some(source), services)?)
            }
            Call::CreateLocator => match self.parse_locator(args[0])? {
                ParsedLocator::ToneDevice => {
                    let clip = MediaClip::ToneSequence(PcmClip {
                        rate: tone::TONE_SAMPLE_RATE,
                        channels: 1,
                        samples: Box::new([0]),
                    });
                    Some(self.install_clip(clip, None)?)
                }
                ParsedLocator::MidiDevice => Some(self.install_clip(MediaClip::MidiDevice, None)?),
                ParsedLocator::Resource(path) => {
                    let services = services.ok_or(ExecutionError::SessionServiceUnavailable)?;
                    let bytes = services
                        .read_resource(&path, MAX_ENCODED_AUDIO_BYTES)
                        .map_err(|error| match error {
                            ExecutionError::ArrayLimitExceeded => self.unsupported_media(),
                            ExecutionError::SessionServiceRejected => {
                                StringFault::Guest(ClassId::IoException)
                            }
                            _ => error.into(),
                        })?
                        .ok_or(StringFault::Guest(ClassId::IoException))?;
                    Some(self.install_player(&bytes, None, None, Some(services))?)
                }
            },
            Call::CreateDataSource => {
                return Err(if args[0] == Value::Null {
                    INVALID
                } else {
                    self.unsupported_media()
                });
            }
            Call::PlayTone => {
                let now = services
                    .ok_or(ExecutionError::SessionServiceUnavailable)?
                    .now_nanos();
                self.play_tone(integer(args[0]), integer(args[1]), integer(args[2]), now)?;
                None
            }
            Call::ContentTypes | Call::Protocols => {
                Some(self.query_media(call, args[0], aac_supported())?)
            }
            _ => {
                let Value::Object(receiver) = args[0] else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let now = services
                    .ok_or(ExecutionError::SessionServiceUnavailable)?
                    .now_nanos();
                self.media_player_call(call, receiver, args[1], now)?
            }
        };
        Ok(result)
    }
    fn step_media(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let stack = &self.frames[current].stack;
        let start = stack.len() - call.operands().len();
        let mut arguments = [Value::Null; 4];
        arguments[..call.operands().len()].copy_from_slice(&stack[start..]);
        let outcome = self.call_media(call, arguments, services);
        if self.trace_enabled(TraceCategory::Media)
            && matches!(
                call,
                Call::CreateLocator | Call::CreateStream | Call::CreateDataSource
            )
        {
            let desc = match call {
                Call::CreateLocator => {
                    let loc = self
                        .trace_value_string_preview(arguments[0])
                        .unwrap_or_else(|| "null".to_owned());
                    format!("Manager.createPlayer(\"{loc}\")")
                }
                Call::CreateStream => {
                    let mime = self
                        .trace_value_string_preview(arguments[1])
                        .unwrap_or_else(|| "null".to_owned());
                    let len = match arguments[3] {
                        Value::Int(n) => n,
                        _ => -1,
                    };
                    format!("Manager.createPlayer(stream, \"{mime}\", {len}B)")
                }
                Call::CreateDataSource => "Manager.createPlayer(DataSource)".to_owned(),
                _ => String::new(),
            };
            let result_str = match &outcome {
                Ok(Some(Value::Object(id))) => format!("ok(#{})", id.logical_id()),
                Ok(_) => "ok".to_owned(),
                Err(StringFault::Guest(class)) => self.trace_class_name(*class),
                Err(StringFault::Host(err)) => format!("host error: {err:?}"),
            };
            self.record_trace_at_frame(
                TraceCategory::Media,
                current,
                Some(pc),
                format!("{desc} -> {result_str}"),
            );
        }
        match outcome {
            Ok(result) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.extend(result);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(StringFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}
