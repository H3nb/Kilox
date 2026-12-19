// SPDX-License-Identifier: MIT
//! Deterministic headless host for the repository's clean-room test suite.
#![forbid(unsafe_code)]

use kilox_ffi::{EngineConfig, KiloxEngine, KiloxPackage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let jar = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
    let suite = KiloxPackage::inspect(jar, None)?;
    let entry = suite.entries().first().ok_or("missing MIDlet")?;
    let mut config = EngineConfig::default();
    config.audio_sample_rate_hz = 48_000;
    let mut engine = KiloxEngine::prepare_runtime(jar, None, entry.number, 16, 24, config)?;
    println!("{} at {} Hz", entry.name, engine.audio_sample_rate());
    let mut pcm = [0i16; 1600];
    // Simulate 60 host ticks without accumulating rounding drift.
    let mut last = 0;
    for tick in 1..=60_u64 {
        let now = tick * 1_000_000_000 / 60;
        let step = engine.advance(now - last)?;
        last = now;
        if engine.is_finished() {
            return Ok(());
        }
        if engine.is_booting() {
            continue;
        }
        if tick == 10 {
            engine.send_key(i32::from(b'1'), true)?;
        } else if tick == 11 {
            engine.send_key(i32::from(b'1'), false)?;
        }
        let frames = engine.pull_audio_pcm(&mut pcm);
        if tick == 3 || tick == 12 {
            let pixel = engine.framebuffer_argb().first();
            let peak = pcm[..frames * 2].iter().map(|v| v.unsigned_abs()).max();
            println!("{:?} pixel={pixel:x?} peak={peak:?}", step.state);
        }
    }
    if engine.is_booting() {
        return Err("startup deadline exceeded".into());
    }
    let checkpoint = engine.save_state()?;
    engine.load_state(&checkpoint)?;
    if let Some(warning) = engine.take_restore_audio_warning() {
        eprintln!("restored with audio warning: {warning}");
    }
    engine.request_midlet_destroy(true)?;
    for _ in 0..60 {
        engine.advance(16_666_667)?;
        if engine.is_finished() {
            let records = engine.export_rms_bytes()?;
            println!("RMS export size {} bytes", records.len());
            return Ok(());
        }
    }
    Err("shutdown deadline exceeded".into())
}
