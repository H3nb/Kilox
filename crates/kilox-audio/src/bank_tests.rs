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
    mixer.set_sound_bank(None).unwrap();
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
