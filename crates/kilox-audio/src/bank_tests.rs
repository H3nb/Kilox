// SPDX-License-Identifier: MPL-2.0
use super::*;

fn bank(silent: bool) -> SoundBank {
    let mut data = include_bytes!("../../../tests/fixtures/embedding-sine.sf2").to_vec();
    if silent {
        let start = data.windows(4).position(|w| w == b"smpl").unwrap() + 4;
        let len = u32::from_le_bytes(data[start..start + 4].try_into().unwrap()) as usize;
        data[start + 4..start + 4 + len].fill(0);
    }
    SoundBank::from_bytes(&data).unwrap()
}

#[test]
fn bank_swap_revoices_held_live_keys_preserving_queue_and_controllers() {
    let mut mixer = AudioMixer::new_buffered(44100, Some(bank(false)));
    let renderer = mixer.renderer();
    let audible = || {
        let mut out = [0; 2048];
        renderer.render_interleaved_i16(&mut out, 2);
        out.iter().any(|&v| v != 0)
    };
    let mut events = vec![LiveMidiEvent {
        seq: 1,
        channel: 0,
        command: 0x90,
        data1: 69,
        data2: 100,
    }];
    events.extend((2..=260).map(|seq| LiveMidiEvent {
        seq,
        channel: 0,
        command: 0xB0,
        data1: 7,
        data2: 100,
    }));
    let sync = |m: &AudioMixer, events: &[_]| {
        m.sync_voices_extended(
            &[],
            &[],
            &[],
            &[LiveMidiVoiceInput {
                handle: 7,
                events,
                volume: 100,
                pitch_milli: 0,
            }],
        )
    };
    sync(&mixer, &events);
    assert!(audible());
    assert_eq!(mixer.delivered_midi_sequence(7), 256);
    mixer.set_sound_bank(Some(bank(true))).unwrap();
    assert!(!audible());
    assert_eq!(mixer.delivered_midi_sequence(7), 260);
    mixer.suspend_voices();
    mixer.set_sound_bank(Some(bank(false))).unwrap();
    assert!(!audible());
    sync(&mixer, &events);
    assert!(audible());
    sync(
        &mixer,
        &[LiveMidiEvent {
            seq: 261,
            channel: 0,
            command: 0xB0,
            data1: 7,
            data2: 0,
        }],
    );
    audible();
    mixer.set_sound_bank(Some(bank(false))).unwrap();
    assert!(!audible());
    assert_eq!(mixer.delivered_midi_sequence(7), 261);
    assert_eq!(mixer.remove_sound_bank(), [(7, 261)]);
    assert!(!audible());
}

#[test]
fn bank_swap_preserves_parked_smf_position_and_removal_silences_it() {
    let mut mixer = AudioMixer::new_buffered(44100, Some(bank(false)));
    let renderer = mixer.renderer();
    let audible = || {
        let mut out = [0; 4096];
        renderer.render_interleaved_i16(&mut out, 2);
        out.iter().any(|&v| v != 0)
    };
    let voice=MidiVoiceInput{handle:1,smf_bytes:b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0C\x00\x90\x45\x70\x60\x80\x45\x00\x00\xFF\x2F\x00",content_hash:1,position_nanos:0,duration_nanos:500_000_000,remaining_passes:1,volume:100,speed_milli:100000,pitch_milli:0,live_events:&[]};
    mixer.sync_voices(&[], &[voice]);
    assert!(audible());
    mixer.clear();
    mixer.set_sound_bank(Some(bank(true))).unwrap();
    mixer.sync_voices(&[], &[voice]);
    assert!(!audible());
    mixer.set_sound_bank(Some(bank(false))).unwrap();
    assert!(audible());
    mixer.set_sound_bank(None).unwrap();
    assert!(!audible());
}

#[test]
fn bank_swap_keeps_pcm_and_mp3_cursors() {
    for compressed in [false, true] {
        let mut mixer = AudioMixer::new_buffered(44100, None);
        let reference = AudioMixer::new_buffered(44100, None);
        let samples: Vec<i16> = (0..8192).collect();
        for m in [&mixer, &reference] {
            if compressed {
                m.sync_voices_extended(
                    &[],
                    &[],
                    &[Mp3VoiceInput {
                        handle: 1,
                        mp3_bytes: include_bytes!("../tests/fixtures/sine-440.mp3"),
                        content_hash: 1,
                        sample_rate_hz: 44100,
                        channels: 1,
                        position_nanos: 0,
                        duration_nanos: 130500000,
                        remaining_passes: 1,
                        volume: 100,
                        speed_milli: 100000,
                        pitch_milli: 0,
                    }],
                    &[],
                );
            } else {
                m.sync_voices(
                    &[PcmVoiceInput {
                        handle: 1,
                        samples: &samples,
                        sample_rate_hz: 44100,
                        channels: 1,
                        frame: 0,
                        remaining_passes: 1,
                        volume: 100,
                        speed_milli: 100000,
                        pitch_milli: 0,
                    }],
                    &[],
                );
            }
        }
        let pull = |r: &AudioRenderer| {
            let mut out = [0; 2048];
            r.render_interleaved_i16(&mut out, 2);
            out
        };
        let r = mixer.renderer();
        assert_eq!(pull(&r), pull(&reference.renderer()));
        mixer.set_sound_bank(Some(bank(false))).unwrap();
        let next = pull(&r);
        assert!(next.iter().any(|&v| v != 0));
        assert_eq!(next, pull(&reference.renderer()));
    }
}

#[test]
fn busy_renderer_zeroes_without_consuming() {
    let m = AudioMixer::new_buffered(48000, None);
    let r = m.renderer();
    let _busy = m.state.lock().unwrap();
    let mut pcm = [1; 513];
    r.render_interleaved_i16(&mut pcm, 2);
    assert_eq!(pcm, [0; 513]);
}

#[test]
#[ignore = "release measurement, run with --ignored --nocapture"]
fn callback_cost() {
    use std::time::Instant;
    for preset in [MidiSynthConfig::default(), MidiSynthConfig::low_spec()] {
        let mixer = AudioMixer::new_buffered_with_midi_config(48000, Some(bank(false)), preset);
        let r = mixer.renderer();
        let events: Vec<_> = (0..16)
            .map(|n| LiveMidiEvent {
                seq: n + 1,
                channel: 0,
                command: 0x90,
                data1: 55 + n as u8,
                data2: 100,
            })
            .collect();
        let live = [LiveMidiVoiceInput {
            handle: 1,
            events: &events,
            volume: 100,
            pitch_milli: 0,
        }];
        let mut sync = || mixer.sync_voices_extended(&[], &[], &[], &live);
        sync();
        let mut pcm = [0; 512];
        let mut pull = || {
            r.render_interleaved_i16(&mut pcm, 2);
            std::hint::black_box(&pcm);
        };
        pull();
        let time = |action: &mut dyn FnMut()| {
            let start = Instant::now();
            for _ in 0..2000 {
                action();
            }
            start.elapsed().as_nanos() / 2000
        };
        let callback = time(&mut pull);
        let sync_time = time(&mut sync);
        let _lock = mixer.state.lock().unwrap();
        let busy = time(&mut pull);
        println!(
            "polyphony={} callback_ns={callback} sync_ns={sync_time} busy_ns={busy}",
            preset.maximum_polyphony
        );
    }
}
