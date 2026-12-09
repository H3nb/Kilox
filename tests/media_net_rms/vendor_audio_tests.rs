// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end clean-room regression tests for P4.5a:
//! - Vodafone VSCL 1.0/1.1 Sound, SoundPlayer, SoundTrack, SoundTrackListener, SoundEventType
//!   (SMAF ATR/MTR + WAV loading, defensive byte[] copy, track pool allocation, volume/mute/panpot,
//!   master/slave sync, pause/resume/EV_PAUSE, END_OF_MEDIA/EV_END, play(0) loop + kill)
//! - Siemens MIDP 1.0 MelodyComposer & Melody (exact spec constants, validation, maxLength,
//!   NativeMem inheritance, ToneControl PCM playback, Melody.stop(), TONE_REPEV endless loop)
//! - Siemens Light & Vibrator forwarding to host DeviceFeedback (plus safe no-op when declined/absent)

use std::sync::{Arc, Mutex};

use kilox::{
    execution::{SchedulerRunStop, Value, MAX_RUN_STEPS},
    host::DeviceFeedback,
    session::{MidletRuntime, MidletState},
    snapshot::crc32_ieee,
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/VendorAudioFeedbackProbe.class");
const CLASS: &[u8] = b"audio/VendorAudioFeedbackProbe";

#[derive(Default)]
struct FeedbackLog {
    lights: Vec<(u8, u8)>,
    vibras: Vec<(u8, u64)>,
    stops: usize,
    reject_vibra: bool,
}

struct RecordingFeedback(Arc<Mutex<FeedbackLog>>);

impl DeviceFeedback for RecordingFeedback {
    fn set_lights(&self, light: u8, level: u8) {
        self.0.lock().expect("log lock").lights.push((light, level));
    }

    fn flash_lights(&self, _duration_ms: u64) {}

    fn start_vibra(&self, freq: u8, duration_ms: u64) -> bool {
        let mut log = self.0.lock().expect("log lock");
        log.vibras.push((freq, duration_ms));
        !log.reject_vibra
    }

    fn stop_vibra(&self) {
        self.0.lock().expect("log lock").stops += 1;
    }
}

fn smaf_chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(tag);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn build_short_pcm_wav() -> Vec<u8> {
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&0u32.to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    // 8 kHz mono 16-bit PCM, 1,600 samples = exactly 200 ms.
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8_000u32.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());

    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&3_200u32.to_le_bytes());
    for i in 0..1_600usize {
        let sample: i16 = if (i / 8) % 2 == 0 { 12_000 } else { -12_000 };
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    let riff_size = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
    wav
}

fn build_smaf_atr_wave() -> Vec<u8> {
    let awa = smaf_chunk(b"Awa\x01", &[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
    let mut atr_body = vec![0x00, 0x00, 0x11, 0x00, 0x02, 0x02];
    atr_body.extend_from_slice(&awa);
    let atr = smaf_chunk(b"ATR\x00", &atr_body);
    let cnti = smaf_chunk(b"CNTI", &[0x00, 0x01, 0x00, 0x00, 0x00]);
    let mut inner = Vec::new();
    inner.extend_from_slice(&cnti);
    inner.extend_from_slice(&atr);
    smaf_chunk(b"MMMD", &inner)
}

fn build_smaf_mtr_midi() -> Vec<u8> {
    let mtsq = smaf_chunk(b"Mtsq", &[0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64, 0x50]);
    let mut mtr_body = vec![0x02, 0x00, 0x02, 0x02];
    mtr_body.extend_from_slice(&[0u8; 16]);
    mtr_body.extend_from_slice(&mtsq);
    let mtr = smaf_chunk(b"MTR\x05", &mtr_body);
    smaf_chunk(b"MMMD", &mtr)
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_probe_jar() -> Vec<u8> {
    let wav = build_short_pcm_wav();
    let smaf_atr = build_smaf_atr_wave();
    let smaf_mtr = build_smaf_mtr_midi();
    build_stored_zip(&[
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\r\nMIDlet-1: VendorProbe, , audio.VendorAudioFeedbackProbe\r\n\r\n",
        ),
        ("audio/VendorAudioFeedbackProbe.class", PROBE_CLASS),
        ("audio/short_pcm.wav", &wav),
        ("audio/smaf_atr.mmf", &smaf_atr),
        ("audio/smaf_mtr.mmf", &smaf_mtr),
    ])
}

fn int_field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_until_quiescent(runtime: &mut MidletRuntime) {
    for _ in 0..32 {
        match runtime.run(MAX_RUN_STEPS).expect("run steps") {
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => return,
            SchedulerRunStop::BudgetExhausted => {}
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    panic!("probe did not quiesce");
}

fn advance_phase(runtime: &mut MidletRuntime) {
    runtime.request_pause().expect("request pause");
    run_until_quiescent(runtime);
    assert_eq!(runtime.state(), Some(MidletState::Paused));
    runtime.request_start().expect("request resume start");
    run_until_quiescent(runtime);
    assert_eq!(runtime.state(), Some(MidletState::Active));
}

#[test]
fn vodafone_sound_and_siemens_melody_and_feedback_end_to_end() {
    let jar = build_probe_jar();
    let log = Arc::new(Mutex::new(FeedbackLog::default()));
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(16, 16, 0).unwrap()).unwrap();
    vm.set_device_feedback(RecordingFeedback(Arc::clone(&log)));

    run_until_quiescent(&mut vm);
    vm.request_start().unwrap();
    run_until_quiescent(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));

    // Phase 0 assertions: validation, pool, controls, sync, pause/resume, feedback
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 1);
    assert_eq!(int_field(&vm, b"vodafoneValidationOk"), 1);
    assert_eq!(int_field(&vm, b"vodafonePoolOk"), 1);
    assert_eq!(int_field(&vm, b"vodafoneControlsOk"), 1);
    assert_eq!(int_field(&vm, b"vodafoneSyncOk"), 1);
    assert_eq!(int_field(&vm, b"vodafonePauseEvents"), 1);
    assert_eq!(int_field(&vm, b"vodafoneActiveState"), 2); // PLAYING
    assert_eq!(int_field(&vm, b"siemensConstantsOk"), 1);
    assert_eq!(int_field(&vm, b"siemensComposerOk"), 1);
    assert_eq!(int_field(&vm, b"siemensFeedbackOk"), 1);

    // Check host DeviceFeedback recorded Siemens Light + Vibrator calls
    {
        let recorded = log.lock().expect("log lock");
        assert_eq!(recorded.lights, vec![(0, 100), (0, 0)]);
        assert_eq!(recorded.vibras, vec![(100, 250), (100, i32::MAX as u64)]);
        assert_eq!(recorded.stops, 1);
    }
    assert_eq!(vm.session().backlight_level(), Some(0));

    // Check Vodafone active WAV playback is audible with scaled volume (64/127 -> 50)
    {
        let mut voices = vm.session().playing_audio();
        let voice = voices.next().expect("active Vodafone WAV voice");
        assert!(voices.next().is_none());
        assert_eq!(voice.sample_rate_hz, 8_000);
        assert_eq!(voice.volume, 50);
        assert_eq!(voice.remaining_passes, 1);
        assert!(voice.samples.iter().any(|&s| s != 0));
    }

    // Advance virtual clock past 200 ms clip duration -> EV_END fires & state returns to READY
    vm.drive(250_000_000, MAX_RUN_STEPS).unwrap();
    run_until_quiescent(&mut vm);
    assert!(vm.session().playing_audio().next().is_none());
    assert_eq!(int_field(&vm, b"vodafoneEndEvents"), 1);
    assert_eq!(int_field(&vm, b"vodafoneEndedState"), 1); // READY

    // Phase 1 -> 2: Vodafone play(0) endless loop stays active past clip duration
    advance_phase(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 2);
    {
        let voice = vm
            .session()
            .playing_audio()
            .next()
            .expect("looping Vodafone voice");
        assert_eq!(voice.remaining_passes, -1);
        assert_eq!(voice.volume, 100);
    }
    vm.drive(300_000_000, MAX_RUN_STEPS).unwrap();
    assert!(vm.session().playing_audio().next().is_some());

    // Phase 2 -> 3: SoundPlayer.kill() clears loop track, Siemens MelodyComposer plays ToneControl PCM
    advance_phase(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 3);
    assert_eq!(int_field(&vm, b"vodafoneLoopKilledOk"), 1);
    {
        let mut voices = vm.session().playing_audio();
        let melody = voices.next().expect("active Siemens Melody ToneControl");
        assert!(voices.next().is_none());
        assert_eq!((melody.sample_rate_hz, melody.channels), (16_000, 1));
        assert_eq!(melody.remaining_passes, 1);
        // 120 BPM: (1/4 + 1/8) * 2 passes (TONE_REPON_MARK 1) = 1.5s = 24,000 samples at 16 kHz.
        assert_eq!(melody.samples.len(), 24_000);
        assert!(melody.samples.iter().any(|&s| s != 0));
    }

    // Phase 3 -> 4: Melody.stop() halts playback immediately
    advance_phase(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 4);
    assert!(vm.session().playing_audio().next().is_none());

    // Phase 4 -> 5: TONE_REPEV starts endless-loop Siemens Melody
    advance_phase(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 5);
    {
        let melody = vm
            .session()
            .playing_audio()
            .next()
            .expect("endless-loop Siemens Melody");
        assert_eq!(melody.remaining_passes, -1);
        assert!(melody.samples.iter().any(|&s| s != 0));
    }

    // Phase 5 -> 6: Melody.stop() clears endless-loop Siemens Melody
    advance_phase(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"phase"), 6);
    assert!(vm.session().playing_audio().next().is_none());
}

#[test]
fn siemens_vibrator_silently_tolerates_rejected_or_absent_feedback() {
    let jar = build_probe_jar();
    let log = Arc::new(Mutex::new(FeedbackLog {
        reject_vibra: true,
        ..FeedbackLog::default()
    }));
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(16, 16, 0).unwrap()).unwrap();
    vm.set_device_feedback(RecordingFeedback(Arc::clone(&log)));

    run_until_quiescent(&mut vm);
    vm.request_start().unwrap();
    run_until_quiescent(&mut vm);
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"siemensFeedbackOk"), 1);

    // Also verify zero-adapter (no DeviceFeedback attached) succeeds cleanly
    let mut vm_no_adapter =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(16, 16, 0).unwrap()).unwrap();
    run_until_quiescent(&mut vm_no_adapter);
    vm_no_adapter.request_start().unwrap();
    run_until_quiescent(&mut vm_no_adapter);
    assert_eq!(int_field(&vm_no_adapter, b"failures"), 0);
    assert_eq!(int_field(&vm_no_adapter, b"siemensFeedbackOk"), 1);
}
