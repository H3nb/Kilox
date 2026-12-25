// SPDX-License-Identifier: MIT
//! Local software timing probe. No display, audio device or wall-clock pacing.
#![forbid(unsafe_code)]

use kilox_ffi::{EngineConfig, KiloxEngine};
use std::time::Instant;

fn report(name: &str, mut ns: Vec<u128>) {
    ns.sort_unstable();
    println!(
        "{name} samples={} p50_ns={} p95_ns={} p99_ns={}",
        ns.len(),
        ns[ns.len() / 2],
        ns[ns.len() * 95 / 100],
        ns[ns.len() * 99 / 100]
    );
}

fn main() -> Result<(), kilox_ffi::FfiError> {
    let jar = include_bytes!("../../../tests/fixtures/android-embedding.jar");
    let mut boots = Vec::with_capacity(32);
    let mut ticks = Vec::with_capacity(32 * 300);
    let mut records: Option<Vec<u8>> = None;
    let mut pcm = [0i16; 1470];
    let start = Instant::now();
    for cycle in 0..34 {
        let boot = Instant::now();
        let mut e = KiloxEngine::prepare_runtime(jar, None, 1, 240, 320, EngineConfig::default())?;
        if let Some(bytes) = &records {
            e.import_rms_bytes(bytes)?;
        }
        e.advance(0)?;
        assert!(!e.is_booting());
        if cycle >= 2 {
            boots.push(boot.elapsed().as_nanos());
        }
        let saved = e.save_state()?;
        let mut heard = false;
        for frame in 0..300 {
            if frame == 150 {
                assert!(heard);
                heard = false;
                e.load_state(&saved)?;
                assert!(e.take_restore_audio_warning().is_none());
            }
            if frame == 1 || frame == 151 {
                e.send_key(53, true)?;
                e.send_key(53, false)?;
            }
            let tick = Instant::now();
            e.advance(16_666_667)?;
            assert_eq!(e.pull_audio_pcm(&mut pcm), 735);
            if cycle >= 2 {
                ticks.push(tick.elapsed().as_nanos());
            }
            heard |= pcm.iter().any(|&v| v != 0);
        }
        assert!(heard);
        let pixels = e.cpu_frame().unwrap_or_default();
        assert_eq!(pixels.len(), 240 * 320);
        assert_eq!(pixels[20 * 240 + 130] & 255, cycle + 1);
        assert_eq!(pixels[100 * 240 + 20], 0xffeabe33);
        records = Some(e.export_rms_bytes()?);
        e.request_midlet_destroy(true)?;
        e.advance(0)?;
        assert!(e.is_finished());
    }
    println!("total_ms={} warmup_sessions=2", start.elapsed().as_millis());
    report("prepare_import_boot", boots);
    report("advance_pull", ticks);
    Ok(())
}
