// SPDX-License-Identifier: GPL-3.0-only
//! Desktop audio sink powered by `kilox-audio` (SF2 MIDI + WAV resampler) and `cpal`.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use crate::config::RunConfig;
use crate::save::data_root_dir;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use kilox_ffi::{AudioPuller, KiloxEngine, SoundBank};

const MAX_SOUNDFONT_BYTES: u64 = 256 * 1024 * 1024;

pub struct DesktopAudio {
    _stream: Stream,
}

impl DesktopAudio {
    pub fn start(config: &RunConfig, engine: &mut KiloxEngine) -> Result<Option<Self>, String> {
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

        let renderer = engine
            .open_audio_device(sample_rate, bank)
            .map_err(|e| e.to_string())?;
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

        Ok(Some(Self { _stream: stream }))
    }
}

fn build_stream(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    mut renderer: AudioPuller,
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

fn load_soundfont_file(path: &Path) -> Result<SoundBank, String> {
    let file = File::open(path).map_err(|err| err.to_string())?;
    let len = file.metadata().map_err(|err| err.to_string())?.len();
    if len > MAX_SOUNDFONT_BYTES {
        return Err(format!(
            "SoundFont exceeds {} MiB limit",
            MAX_SOUNDFONT_BYTES / (1024 * 1024)
        ));
    }
    SoundBank::from_seekable_reader(&mut BufReader::new(file)).map_err(|err| err.to_string())
}

fn resolve_soundfont(config: &RunConfig) -> Result<Option<ResolvedSoundFont>, String> {
    if let Some(path) = &config.soundfont {
        let bank = load_soundfont_file(path)
            .map_err(|err| format!("failed to load SoundFont '{}': {err}", path.display()))?;
        return Ok(Some(ResolvedSoundFont::File(path.clone(), bank)));
    }

    if let Some(env_path) = std::env::var_os("KILOX_SOUNDFONT").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(env_path);
        match load_soundfont_file(&path) {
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
            match load_soundfont_file(&path) {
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
    use kilox::{session::MidletRuntime, surface::Surface};

    #[test]
    fn desktop_mixer_handoff_drains_a_burst_and_restarts_silently() {
        let jar = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
        let bank = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");
        let runtime =
            MidletRuntime::new_from_package(jar, None, 1, Surface::new(8, 8, 0).unwrap()).unwrap();
        let mut engine = KiloxEngine::from_workbench_runtime(runtime, false);
        engine.advance(0).unwrap();
        let mut renderer = engine
            .open_audio_device(44000, Some(SoundBank::from_bytes(bank).unwrap()))
            .unwrap();
        let handle = engine
            .inspection()
            .session()
            .playing_live_midi()
            .next()
            .unwrap()
            .player
            .logical_id();

        let mut pcm = [0i16; 8192];
        for expected in [256, 512, 608] {
            renderer.render_interleaved_i16(&mut pcm, 2);
            assert_eq!(engine.delivered_midi_sequence(handle), expected);
            if expected == 256 {
                assert!(pcm.iter().any(|sample| sample.unsigned_abs() > 100));
            }
        }
        engine.advance(0).unwrap();
        assert!(engine
            .inspection()
            .session()
            .playing_live_midi()
            .next()
            .unwrap()
            .events
            .is_empty());
        for key in *b"123" {
            engine.send_key(i32::from(key), true).unwrap();
            engine.advance(16_666_667).unwrap();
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
