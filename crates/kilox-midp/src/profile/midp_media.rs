// SPDX-License-Identifier: GPL-3.0-only
//! MIDP audio Player bindings and guest-owned playback state.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod binding;
pub(crate) mod controls;
pub(crate) mod create;
pub(crate) mod dispatch;
pub(crate) mod events;
pub(crate) mod midi_device;
pub(crate) mod mime;
pub(crate) mod playback_failure;
pub(crate) mod player;
pub(crate) mod playing;
pub(crate) mod stream;
pub(crate) mod tone;

use crate::profile::vm::{IntMachine, MidpClass};
use kilox_host::audio::MAX_DECODED_AUDIO_BYTES;

use crate::profile::vm::ClassId;
use kilox_vm::execution::cldc::strings::StringFault;

const INPUT: ClassId = ClassId::InputStream;
pub(super) const UPDATE: (&[u8], &[u8]) = (
    b"playerUpdate",
    b"(Ljavax/microedition/media/Player;Ljava/lang/String;Ljava/lang/Object;)V",
);
const LISTENER_PARAMETER: &[u8] = b"(Ljavax/microedition/media/PlayerListener;)V";
const WAV: &str = "audio/x-wav";
const MIDI: &str = "audio/midi";
const AMR: &str = "audio/amr";
const MP3: &str = "audio/mpeg";
const AAC: &str = "audio/aac";
const TONE_SEQ: &str = "audio/x-tone-seq";
const IMELODY: &str = "audio/imelody";
const SMAF: &str = "application/vnd.smaf";
const MP4_AUDIO: &str = "audio/mp4";
const THREE_GPP_AUDIO: &str = "audio/3gpp";
// The device-only tone sequence is first and the host-gated AAC type is last,
// so discovery can share the list without allocating a second collection.
const CONTENT_TYPES: &[&str] = &[
    TONE_SEQ,
    WAV,
    MIDI,
    AMR,
    MP3,
    IMELODY,
    SMAF,
    MP4_AUDIO,
    THREE_GPP_AUDIO,
    AAC,
];
pub(super) const AUDIO_HEAP_BUDGET: usize = MAX_DECODED_AUDIO_BYTES;
const LOCATOR: &str = "resource";
const DEVICE_LOCATOR: &str = "device";
const TONE_DEVICE_LOCATOR: &str = "device://tone";
const MIDI_DEVICE_LOCATOR: &str = "device://midi";
const KILOX_TONE_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxToneControl";
const KILOX_RATE_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxRateControl";
const KILOX_TEMPO_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxTempoControl";
const KILOX_PITCH_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxPitchControl";
const KILOX_MIDI_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxMidiControl";
const KILOX_STOP_TIME_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxStopTimeControl";
const KILOX_METADATA_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxMetaDataControl";
const KILOX_TIME_BASE: &[u8] = b"javax/microedition/media/KiloxTimeBase";
const KILOX_DATA_SOURCE_HELPER: &[u8] = b"javax/microedition/media/protocol/KiloxDataSourceHelper";

const INVALID: StringFault = StringFault::Guest(ClassId::IllegalArgumentException);
const WRONG_STATE: StringFault = StringFault::Guest(ClassId::IllegalStateException);

pub(super) use binding::{
    enqueue, is_listener_callback, listeners_referenced, referenced, register, uses,
    uses_listeners, Call,
};
pub(super) use controls::{invoke_control_native, metadata_keys_allocation};
pub(super) use create::allocation_need;
pub(super) use events::{Delivery as EventDelivery, Events as PlayerEvents, Kind as EventKind};
pub use midi_device::LiveMidiEvent;
pub(super) use midi_device::MidiDeviceState;
pub(super) use playback_failure::{prepare_stream_cleanup, SourceCleanup};
use player::Phase;
pub(super) use player::{MediaClip, Phase as PlayerPhase, Player};
pub(super) use playing::{
    active_player, audio_bytes, audio_bytes_for_players, audio_under_pressure_for_players,
    finish_due, get, has_playing, owns_context, player_deadlines, player_mut, player_references,
};
pub use playing::{PlayingAac, PlayingAudio, PlayingLiveMidi, PlayingMidi, PlayingMp3};

pub(crate) trait MediaErrorsExt {
    fn unsupported_media(&self) -> StringFault;
}

impl MediaErrorsExt for IntMachine {
    fn unsupported_media(&self) -> StringFault {
        StringFault::Guest(self.midp_id(MidpClass::MediaException))
    }
}
