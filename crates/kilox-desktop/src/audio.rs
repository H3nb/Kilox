// SPDX-License-Identifier: GPL-3.0-only
//! Desktop audio sink powered by `kilox-audio` (SF2 MIDI + WAV resampler) and `cpal`.

use std::fs;
use std::path::{Path, PathBuf};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use kilox::execution::HostObjectHandle;
use kilox::session::MidletRuntime;
use kilox_audio::{
    AacVoiceInput, AudioMixer, AudioRenderer, LiveMidiVoiceInput, MidiVoiceInput, Mp3VoiceInput,
    PcmVoiceInput, PlaybackFailure, SoundBank,
};

use crate::config::RunConfig;
use crate::save::data_root_dir;

pub struct DesktopAudio {
    _stream: Stream,
    mixer: AudioMixer,
    players: InlineVoices<HostObjectHandle>,
}

impl DesktopAudio {
    pub fn start(config: &RunConfig) -> Result<Option<Self>, String> {
        if config.no_audio {
            return Ok(None);
        }

        let soundfont = resolve_soundfont(config)?;
        let bank = soundfont.as_ref().map(ResolvedSoundFont::bank);

        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            eprintln!("warning: no default audio output device found; continuing muted");
            return Ok(None);
        };
        let supported = match device.default_output_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("warning: audio device has no supported output config: {err}; muted");
                return Ok(None);
            }
        };

        let sample_rate = supported.sample_rate();
        let channels = usize::from(supported.channels());
        let format = supported.sample_format();
        let stream_config: StreamConfig = supported.into();

        let mixer = AudioMixer::new_buffered(sample_rate, bank);
        let renderer = mixer.renderer();
        let Some(stream) = build_stream(&device, stream_config, format, renderer, channels) else {
            return Ok(None);
        };
        if let Err(err) = stream.play() {
            eprintln!("warning: failed to start audio stream: {err}; continuing muted");
            return Ok(None);
        }

        match &soundfont {
            Some(ResolvedSoundFont::File(path, loaded)) => eprintln!(
                "Audio: {sample_rate} Hz, {channels} ch | SoundFont: {} ({})",
                path.display(),
                loaded.bank_name()
            ),
            Some(ResolvedSoundFont::Builtin(loaded)) => eprintln!(
                "Audio: {sample_rate} Hz, {channels} ch | SoundFont: built-in ({})",
                loaded.bank_name()
            ),
            None => eprintln!(
                "Audio: {sample_rate} Hz, {channels} ch | No SoundFont (.sf2); WAV/tone active, MIDI muted (pass --soundfont <path>)"
            ),
        }

        Ok(Some(Self {
            _stream: stream,
            mixer,
            players: InlineVoices::Empty,
        }))
    }

    pub fn poll_delivery(&self, runtime: &mut MidletRuntime) -> Result<(), String> {
        runtime.acknowledge_midi_delivery(|player| {
            self.mixer.delivered_midi_sequence(player.logical_id())
        });
        self.report_failures(runtime, &[], self.mixer.take_playback_failures())
    }

    pub fn sync(&mut self, runtime: &mut MidletRuntime, paused: bool) -> Result<(), String> {
        if paused || runtime.session().is_paused() {
            let failures = self.mixer.suspend_voices();
            self.report_failures(runtime, &[], failures)?;
            self.players = InlineVoices::Empty;
            return Ok(());
        }
        let (players, failures) = Self::sync_mixer(&self.mixer, runtime);
        self.report_failures(runtime, players.as_slice(), failures)?;
        self.players = players;
        Ok(())
    }

    pub fn reset_voices(&mut self) {
        self.mixer.reset_voices();
        self.players = InlineVoices::Empty;
    }

    fn sync_mixer(
        mixer: &AudioMixer,
        runtime: &MidletRuntime,
    ) -> (InlineVoices<HostObjectHandle>, Vec<PlaybackFailure>) {
        let players = InlineVoices::collect(
            runtime
                .session()
                .playing_mp3()
                .map(|voice| voice.player)
                .chain(runtime.session().playing_aac().map(|voice| voice.player)),
        );
        let pcm_iter = runtime
            .session()
            .playing_audio()
            .map(|voice| PcmVoiceInput {
                handle: voice.player.logical_id(),
                sample_rate_hz: voice.sample_rate_hz,
                channels: voice.channels,
                samples: voice.samples,
                frame: voice.frame,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
            });
        let midi_iter = runtime
            .session()
            .playing_midi()
            .map(|voice| MidiVoiceInput {
                handle: voice.player.logical_id(),
                smf_bytes: voice.smf_bytes,
                content_hash: voice.content_hash,
                position_nanos: voice.position_nanos,
                duration_nanos: voice.duration_nanos,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
                live_events: voice.live_events,
            });
        let mp3_iter = runtime.session().playing_mp3().map(|voice| Mp3VoiceInput {
            handle: voice.player.logical_id(),
            mp3_bytes: voice.mp3_bytes,
            content_hash: voice.content_hash,
            sample_rate_hz: voice.sample_rate_hz,
            channels: voice.channels,
            position_nanos: voice.position_nanos,
            duration_nanos: voice.duration_nanos,
            remaining_passes: voice.remaining_passes,
            volume: voice.volume,
            speed_milli: voice.speed_milli,
            pitch_milli: voice.pitch_milli,
        });
        let aac_iter = runtime.session().playing_aac().map(|voice| AacVoiceInput {
            handle: voice.player.logical_id(),
            aac_bytes: voice.aac_bytes,
            content_hash: voice.content_hash,
            sample_rate_hz: voice.sample_rate_hz,
            channels: voice.channels,
            is_isobmff: voice.is_isobmff,
            position_nanos: voice.position_nanos,
            duration_nanos: voice.duration_nanos,
            remaining_passes: voice.remaining_passes,
            volume: voice.volume,
            speed_milli: voice.speed_milli,
            pitch_milli: voice.pitch_milli,
        });
        let live_iter = runtime
            .session()
            .playing_live_midi()
            .map(|voice| LiveMidiVoiceInput {
                handle: voice.player.logical_id(),
                events: voice.events,
                volume: voice.volume,
                pitch_milli: voice.pitch_milli,
            });
        let pcm = InlineVoices::collect(pcm_iter);
        let midi = InlineVoices::collect(midi_iter);
        let mp3 = InlineVoices::collect(mp3_iter);
        let aac = InlineVoices::collect(aac_iter);
        let live = InlineVoices::collect(live_iter);
        let failures = mixer.sync_voices_report_failures(
            pcm.as_slice(),
            midi.as_slice(),
            mp3.as_slice(),
            aac.as_slice(),
            live.as_slice(),
        );
        (players, failures)
    }

    fn report_failures(
        &self,
        runtime: &mut MidletRuntime,
        current: &[HostObjectHandle],
        failures: Vec<PlaybackFailure>,
    ) -> Result<(), String> {
        for failure in failures {
            eprintln!(
                "audio playback failed (player {}): {}",
                failure.handle, failure.kind
            );
            if let Some(&player) = current
                .iter()
                .chain(self.players.as_slice())
                .find(|player| player.logical_id() == failure.handle)
            {
                runtime
                    .report_audio_playback_failure(player)
                    .map_err(|error| {
                        format!("could not deliver audio playback failure: {error:?}")
                    })?;
            }
        }
        Ok(())
    }
}

fn log_playback_failures(failures: Vec<PlaybackFailure>) {
    for failure in failures {
        eprintln!(
            "audio playback failed (player {}): {}",
            failure.handle, failure.kind
        );
    }
}

const INLINE_VOICE_CAP: usize = 8;

/// Stack-backed voice collector that avoids per-frame heap allocations for typical J2ME voice counts.
enum InlineVoices<T: Copy> {
    Empty,
    Inline {
        buf: [T; INLINE_VOICE_CAP],
        len: usize,
    },
    Heap(Vec<T>),
}

impl<T: Copy> InlineVoices<T> {
    fn collect(mut iter: impl Iterator<Item = T>) -> Self {
        let Some(first) = iter.next() else {
            return Self::Empty;
        };
        let mut buf = [first; INLINE_VOICE_CAP];
        let mut len = 1;
        while let Some(item) = iter.next() {
            if len < INLINE_VOICE_CAP {
                buf[len] = item;
                len += 1;
            } else {
                let mut vec = Vec::with_capacity(INLINE_VOICE_CAP * 2);
                vec.extend_from_slice(&buf);
                vec.push(item);
                vec.extend(iter);
                return Self::Heap(vec);
            }
        }
        Self::Inline { buf, len }
    }

    fn as_slice(&self) -> &[T] {
        match self {
            Self::Empty => &[],
            Self::Inline { buf, len } => &buf[..*len],
            Self::Heap(vec) => vec.as_slice(),
        }
    }
}

impl Drop for DesktopAudio {
    fn drop(&mut self) {
        log_playback_failures(
            self.mixer
                .sync_voices_report_failures(&[], &[], &[], &[], &[]),
        );
    }
}

fn build_stream(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    renderer: AudioRenderer,
    channels: usize,
) -> Option<Stream> {
    let err_fn = |err| eprintln!("audio stream error: {err}");
    let built = match format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| renderer.render_interleaved_f32(data, channels),
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| renderer.render_interleaved_i16(data, channels),
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| renderer.render_interleaved_u16(data, channels),
            err_fn,
            None,
        ),
        other => {
            eprintln!("warning: unsupported audio sample format {other:?}; continuing muted");
            return None;
        }
    };
    match built {
        Ok(stream) => Some(stream),
        Err(err) => {
            eprintln!("warning: could not open audio output stream: {err}; continuing muted");
            None
        }
    }
}

enum ResolvedSoundFont {
    File(PathBuf, SoundBank),
    Builtin(SoundBank),
}

impl ResolvedSoundFont {
    fn bank(&self) -> SoundBank {
        match self {
            Self::File(_, bank) | Self::Builtin(bank) => bank.clone(),
        }
    }
}

fn resolve_soundfont(config: &RunConfig) -> Result<Option<ResolvedSoundFont>, String> {
    if let Some(path) = &config.soundfont {
        let bank = SoundBank::from_file(path)
            .map_err(|err| format!("failed to load SoundFont '{}': {err}", path.display()))?;
        return Ok(Some(ResolvedSoundFont::File(path.clone(), bank)));
    }

    if let Some(env_path) = std::env::var_os("KILOX_SOUNDFONT").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(env_path);
        match SoundBank::from_file(&path) {
            Ok(bank) => return Ok(Some(ResolvedSoundFont::File(path, bank))),
            Err(err) => eprintln!(
                "warning: failed to load KILOX_SOUNDFONT '{}': {err}",
                path.display()
            ),
        }
    }

    let mut search_dirs: Vec<PathBuf> = vec![
        PathBuf::from("assets/soundfonts"),
        PathBuf::from("soundfonts"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            search_dirs.push(parent.join("soundfonts"));
            search_dirs.push(parent.to_path_buf());
        }
    }
    if let Some(root) = data_root_dir() {
        search_dirs.push(root.join("soundfonts"));
        search_dirs.push(root);
    }

    for dir in search_dirs {
        if let Some(path) = first_sf2_in(&dir) {
            match SoundBank::from_file(&path) {
                Ok(bank) => return Ok(Some(ResolvedSoundFont::File(path, bank))),
                Err(err) => eprintln!(
                    "warning: skipped unreadable SoundFont '{}': {err}",
                    path.display()
                ),
            }
        }
    }

    match SoundBank::builtin() {
        Ok(bank) => Ok(Some(ResolvedSoundFont::Builtin(bank))),
        Err(err) => {
            eprintln!("warning: failed to load built-in SoundFont: {err}");
            Ok(None)
        }
    }
}

fn first_sf2_in(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sf2"))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox::{session::KeyInput, surface::Surface};

    #[test]
    fn desktop_mixer_handoff_drains_a_burst_and_restarts_silently() {
        let jar = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
        let bank = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");
        let mut runtime =
            MidletRuntime::new_from_package(jar, None, 1, Surface::new(8, 8, 0).unwrap()).unwrap();
        runtime.run(50_000).unwrap();
        runtime.request_start().unwrap();
        runtime.run(50_000).unwrap();
        let mixer = AudioMixer::new(44_000, Some(SoundBank::from_bytes(bank).unwrap()));
        let renderer = mixer.renderer();
        let handle = runtime
            .session()
            .playing_live_midi()
            .next()
            .unwrap()
            .player
            .logical_id();
        assert!(DesktopAudio::sync_mixer(&mixer, &runtime).1.is_empty());

        let mut pcm = [0i16; 8192];
        for expected in [256, 512, 608] {
            renderer.render_interleaved_i16(&mut pcm, 2);
            assert_eq!(mixer.delivered_midi_sequence(handle), expected);
            if expected == 256 {
                assert!(pcm.iter().any(|sample| sample.unsigned_abs() > 100));
            }
        }
        runtime
            .acknowledge_midi_delivery(|player| mixer.delivered_midi_sequence(player.logical_id()));
        assert!(runtime
            .session()
            .playing_live_midi()
            .next()
            .unwrap()
            .events
            .is_empty());
        for key in *b"123" {
            runtime
                .enqueue_input(kilox::session::TimedInput {
                    at_nanos: runtime.session().timeline().now_nanos(),
                    key: KeyInput::Pressed(i32::from(key)),
                })
                .unwrap();
            runtime.drive(16_666_667, 50_000).unwrap();
            assert!(DesktopAudio::sync_mixer(&mixer, &runtime).1.is_empty());
            if key != b'1' {
                renderer.render_interleaved_i16(&mut pcm, 2);
                assert_eq!(
                    pcm.iter().any(|sample| sample.unsigned_abs() > 100),
                    key == b'3'
                );
            }
        }
    }
}
