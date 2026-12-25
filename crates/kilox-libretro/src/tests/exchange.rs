// SPDX-License-Identifier: MPL-2.0
use super::*;
use kilox_ffi::{EngineConfig, KiloxEngine};

fn wrap(payload: &[u8]) -> Vec<u8> {
    let mut data = (payload.len() as u32).to_le_bytes().to_vec();
    data.extend_from_slice(payload);
    data.extend_from_slice(&[0; 32]);
    data
}

#[test]
fn snapshot_exchange() {
    let mut game = Game::new(
        FIXTURE.to_vec(),
        crate::options::Options::DEFAULT,
        crate::abi::Callbacks::new(),
    )
    .unwrap();
    let mut engine =
        KiloxEngine::prepare_runtime(FIXTURE, None, 1, 240, 320, EngineConfig::default()).unwrap();
    let dir = std::env::var_os("KILOX_EXCHANGE").map(PathBuf::from);
    let initial = if let Some(path) = &dir {
        fs::read(path.join("desktop")).unwrap()
    } else {
        game.engine.save_state().unwrap()
    };
    engine.load_state(&initial).unwrap();
    let ffi = engine.save_state().unwrap();
    assert_eq!(ffi, initial);
    let padded = wrap(&ffi);
    for bad in [&padded[..3], &padded[..ffi.len() + 3], &[255; 4]] {
        assert!(game.unserialize(bad).is_err());
    }
    let mut pressed = [None; crate::input::MAX_TOUCH_POINTERS];
    pressed[0] = Some((1, 1));
    game.input
        .pointers(pressed, (240, 320), |_, _, _, _| Ok(()))
        .unwrap();
    game.unserialize(&padded).unwrap();
    game.input
        .pointers(
            [None; crate::input::MAX_TOUCH_POINTERS],
            (240, 320),
            |_, _, _, _| panic!("stale pointer"),
        )
        .unwrap();
    let mut data_uninit = vec![MaybeUninit::new(0xaa); game.serialize_size().unwrap() + 32];
    assert!(game.serialize_into(&mut data_uninit).unwrap());
    // SAFETY: `serialize_into` returned `true`, which initializes every byte of `data_uninit`.
    #[allow(unsafe_code)]
    let data: Vec<u8> = data_uninit
        .into_iter()
        .map(|b| unsafe { b.assume_init() })
        .collect();
    assert_eq!(data, padded);
    let retro = &data[4..4 + ffi.len()];
    engine.load_state(retro).unwrap();
    game.advance().unwrap();
    engine.step_frame(FRAME_NANOS).unwrap();
    assert_eq!(game.engine.framebuffer_argb(), engine.framebuffer_argb());
    let next = engine.save_state().unwrap();
    assert_eq!(game.engine.save_state().unwrap(), next);
    if let Some(path) = dir {
        assert_eq!(next, fs::read(path.join("next")).unwrap());
        assert_eq!(
            engine
                .framebuffer_argb()
                .iter()
                .flat_map(|p| p.to_le_bytes())
                .collect::<Vec<_>>(),
            fs::read(path.join("pixels")).unwrap()
        );
        exchange_records(&path);
        fs::write(path.join("ffi"), ffi).unwrap();
        fs::write(path.join("retro"), retro).unwrap();
    }
}

fn exchange_records(path: &std::path::Path) {
    let mut engine =
        KiloxEngine::prepare_runtime(FIXTURE, None, 1, 240, 320, EngineConfig::default()).unwrap();
    let desktop = path.join("records.bin");
    engine
        .import_rms_bytes(&fs::read(&desktop).unwrap())
        .unwrap();
    engine.boot(0).unwrap();
    let second = engine.export_rms_bytes().unwrap();
    fs::write(desktop, &second).unwrap();
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let save = TempDirectory::new();
    let name = engine
        .package_digest()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let directory = save.0.join("kilox");
    fs::create_dir_all(&directory).unwrap();
    let slot = directory.join(format!("{name}.rms"));
    fs::write(&slot, &second).unwrap();
    init_frontend(Frontend {
        save_dir: Some(save.c_path()),
        ..Frontend::default()
    });
    assert!(load_bytes(FIXTURE));
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.launch_color, 0x902003));
    retro_unload_game();
    retro_deinit();
    let third = fs::read(slot).unwrap();
    assert_ne!(second, third);
    let mut receiver =
        KiloxEngine::prepare_runtime(FIXTURE, None, 1, 240, 320, EngineConfig::default()).unwrap();
    receiver.import_rms_bytes(&third).unwrap();
    assert_eq!(receiver.export_rms_bytes().unwrap(), third);
}
