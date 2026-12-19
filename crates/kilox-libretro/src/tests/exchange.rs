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
    game.input.pointers(pressed, |_, _, _, _| Ok(())).unwrap();
    game.unserialize(&padded).unwrap();
    game.input
        .pointers([None; crate::input::MAX_TOUCH_POINTERS], |_, _, _, _| {
            panic!("stale pointer")
        })
        .unwrap();
    let mut data = vec![0xaa; game.serialize_size().unwrap() + 32];
    assert!(game.serialize_into(&mut data).unwrap());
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
        fs::write(path.join("ffi"), ffi).unwrap();
        fs::write(path.join("retro"), retro).unwrap();
    }
}
