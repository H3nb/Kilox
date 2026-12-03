// SPDX-License-Identifier: GPL-3.0-only

use kilox_audio::{AudioMixer, LiveMidiEvent, LiveMidiVoiceInput, SoundBank};

fn render(partitions: &[usize], output_rate: u32) -> Vec<f32> {
    let bank = SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
        .unwrap();
    let mixer = AudioMixer::new(output_rate, Some(bank));
    let renderer = mixer.renderer();
    let mut pcm = Vec::new();
    // Each event/pitch update lands at the same output-frame offset in both runs.
    for (seq, command, key, velocity, pitch, frames) in [
        (1, 0x90, 60, 100, 0, 1023),
        (2, 0x90, 67, 80, 7000, 641),
        (3, 0xb0, 64, 127, -7300, 1739),
        (4, 0x80, 60, 0, 0, 529),
        (5, 0xb0, 64, 0, 0, 601),
    ] {
        let events = [LiveMidiEvent {
            seq,
            channel: 0,
            command,
            data1: key,
            data2: velocity,
        }];
        mixer.sync_voices_extended(
            &[],
            &[],
            &[],
            &[LiveMidiVoiceInput {
                handle: 1,
                events: &events,
                volume: 90,
                pitch_milli: pitch,
            }],
        );
        let start = pcm.len();
        pcm.resize(start + 2 * frames, 0.0);
        let mut output = &mut pcm[start..];
        for &len in partitions.iter().cycle() {
            if output.is_empty() {
                break;
            }
            let (block, remaining) = output.split_at_mut(output.len().min(2 * len));
            renderer.render_interleaved_f32(block, 2);
            output = remaining;
        }
        assert_eq!(mixer.delivered_midi_sequence(1), seq);
    }
    pcm
}

#[test]
fn real_synth_output_is_identical_across_callback_partitions() {
    for rate in [11_025, 48_000] {
        let whole = render(&[usize::MAX / 2], rate);
        assert!(whole.iter().any(|frame| frame.abs() > 0.001));
        assert_eq!(whole, render(&[0, 1, 63, 6, 128, 21, 3], rate));
    }
}
