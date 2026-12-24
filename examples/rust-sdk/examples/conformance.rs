// SPDX-License-Identifier: MIT
#![forbid(unsafe_code)]

// SDK5D consumer. Keep the output limited to observations checked by the shared runner.
use kilox_ffi::{EngineConfig, KiloxEngine, KiloxPackage, PointerAction, RunStatus};
use std::{env, fs, path::PathBuf};

fn frame(engine: &KiloxEngine) {
    let pixels = engine.cpu_frame().unwrap();
    assert_eq!(engine.logical_size(), (16, 24));
    assert_eq!(pixels.len(), 16 * 24);
    assert!(pixels.iter().all(|&p| p == pixels[0]));
    println!("{:08x}", pixels[0]);
}

fn keys(engine: &mut KiloxEngine, codes: [i32; 2]) {
    for code in codes {
        engine.send_key(code, true).unwrap();
        engine.send_key(code, false).unwrap();
    }
    engine.advance(16_666_667).unwrap();
    frame(engine);
}

fn main() {
    let folder = PathBuf::from(env::args_os().nth(1).unwrap());
    let read = |name: &str| fs::read(folder.join(name)).unwrap();
    let jar = read("guest.jar");
    let suite = KiloxPackage::inspect(&jar, None).unwrap();
    let digest: String = suite
        .package_digest()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(suite.entries().len(), 1);
    let entry = &suite.entries()[0];
    println!(
        "{} {} {} {digest}",
        suite.name().unwrap(),
        entry.number,
        entry.class_name
    );
    for file in ["broken.jar", "boundary.jar", "overflow.jar"] {
        match KiloxPackage::inspect(&read(file), None) {
            Ok(package) => println!("{}", package.name().unwrap()),
            Err(e) => println!("{:?}", e.kind()),
        }
    }

    for cycle in 0..2 {
        let mut engine =
            KiloxEngine::prepare_runtime(&jar, None, 1, 16, 24, EngineConfig::default()).unwrap();
        assert_eq!(engine.package_digest(), suite.package_digest());
        let caps = engine.capabilities();
        assert_eq!(caps.aac, caps.bundled_soundfont);
        let first = engine.advance(0).unwrap();
        assert_eq!(first.execution, RunStatus::BudgetExhausted);
        assert!(engine.is_booting());
        for _ in 0..16 {
            if !engine.is_booting() {
                break;
            }
            engine.advance(16_666_667).unwrap();
        }
        assert!(!engine.is_booting() && !engine.is_finished());
        if cycle == 0 {
            println!("{}", if caps.aac { "standard" } else { "minimal" });
            println!("pending");
            frame(&engine);
            let mut samples = [0; 2048];
            assert_eq!(engine.pull_audio_pcm(&mut samples), 1024);
            assert!(samples.iter().any(|&v| v != 0));
            println!("pcm");
            let saved = engine.save_state().unwrap();
            keys(&mut engine, [49, 50]);
            fs::write(folder.join("rust.bin"), engine.save_state().unwrap()).unwrap();
            engine.send_pointer(3, 5, PointerAction::Pressed).unwrap();
            engine.send_pointer(9, 7, PointerAction::Released).unwrap();
            engine.advance(16_666_667).unwrap();
            frame(&engine);
            let error = engine.load_state(&saved[..saved.len() - 1]).unwrap_err();
            println!("{:?}", error.kind());
            frame(&engine);
            engine.load_state(&saved).unwrap();
            assert!(engine.take_restore_audio_warning().is_none());
            frame(&engine);
            keys(&mut engine, [50, 49]);
            for file in env::args().skip(2) {
                engine.load_state(&read(&file)).unwrap();
                assert!(engine.take_restore_audio_warning().is_none());
                assert!(engine.cpu_frame().unwrap().iter().all(|&p| p == 0xffa11234));
                engine.send_key(50, true).unwrap();
                engine.advance(16_666_667).unwrap();
                assert_eq!(engine.cpu_frame().unwrap()[0], 0xffa12343);
            }
        }
        engine.request_midlet_destroy(true).unwrap();
        engine.advance(0).unwrap();
        assert!(engine.is_finished());
        drop(engine);
        println!("closed");
    }
}
