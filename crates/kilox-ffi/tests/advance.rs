// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{EngineConfig, EngineState, KiloxEngine, RunStatus};

#[test]
fn startup_and_first_frame_match_manual_calls_at_each_boundary() {
    let open = || {
        let mut engine = KiloxEngine::prepare_runtime(
            include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar"),
            None,
            1,
            16,
            24,
            EngineConfig::default(),
        )
        .unwrap();
        engine.set_boot_budget(65_536);
        engine
    };
    let (mut engine, mut manual) = (open(), open());
    use RunStatus::*;
    for (dt, expected) in [
        (0, BudgetExhausted),
        (0, BudgetExhausted),
        (0, Quiescent),
        (9_999_999, Quiescent),
        (1, Complete),
    ] {
        assert!(engine.is_booting());
        let tick = engine.advance(dt).unwrap();
        assert_eq!(tick.execution, expected);
        assert_eq!(tick.execution, manual.boot(dt).unwrap());
        assert_eq!(engine.save_state().unwrap(), manual.save_state().unwrap());
    }
    assert!(!engine.is_booting());
    let tick = engine.advance(1_000_000).unwrap();
    assert_eq!(tick, manual.step_frame(1_000_000).unwrap());
    assert_eq!(engine.save_state().unwrap(), manual.save_state().unwrap());
    assert!(tick.has_active_audio);
    assert_eq!(engine.framebuffer_argb()[0], 0xff11_2233);
}

#[test]
fn constructor_waits_for_host_time_and_ams_requests_are_independent() {
    let mut engine = KiloxEngine::prepare_runtime_for_class(
        include_bytes!("../../../tests/fixtures/constructor-clock-48_0.jar"),
        b"ConstructorClockMidlet",
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    engine.set_boot_budget(4096);
    engine.pause();
    assert_eq!(engine.advance(0).unwrap().execution, RunStatus::Paused);
    engine.resume();
    assert_eq!(
        engine.advance(0).unwrap().execution,
        RunStatus::BudgetExhausted
    );
    assert_eq!(
        engine.advance(1_000_000).unwrap().state,
        EngineState::Booting
    );
    assert_eq!(
        engine.advance(20_000_000).unwrap().state,
        EngineState::Active
    );
    assert!(!engine.is_booting());
    engine.request_midlet_pause().unwrap();
    engine.pause();
    let paused = engine.advance(5).unwrap();
    assert_eq!(
        (paused.execution, paused.state),
        (RunStatus::Paused, EngineState::Active)
    );
    engine.resume();
    assert_eq!(engine.advance(0).unwrap().state, EngineState::Paused);
    engine.request_midlet_start().unwrap();
    assert_eq!(engine.advance(0).unwrap().state, EngineState::Active);
    engine.request_midlet_destroy(true).unwrap();
    assert!(!engine.is_finished());
    assert_eq!(engine.advance(0).unwrap().state, EngineState::Destroyed);
    assert!(engine.is_finished());
}

#[test]
fn publication_skips_partial_paints_and_refreshes_after_restore() {
    let mut e = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar"),
        None,
        1,
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    for dt in [0, 10_000_000, 0] {
        e.advance(dt).unwrap();
    }
    let old = e.save_state().unwrap();
    let generation = e.frame_generation();
    assert_eq!(e.read_cpu_frame().unwrap().unwrap()[0], 0xff11_2233);
    e.advance(0).unwrap();
    assert_eq!(e.frame_generation(), generation);
    e.set_frame_budget(65536);
    e.send_key(49, true).unwrap();
    assert_eq!(
        e.advance(5_000_000).unwrap().execution,
        RunStatus::BudgetExhausted
    );
    assert_eq!(e.cpu_frame().unwrap()[0], 0xff11_2233);
    assert_eq!(e.frame_generation(), generation);
    e.advance(0).unwrap();
    let painted = e.frame_generation();
    assert_ne!(painted, generation);
    assert_eq!(e.cpu_frame().unwrap()[0], 0xff44_5566);
    assert!(e.load_state(b"invalid").is_err());
    assert_eq!(painted, e.frame_generation());
    e.load_state(&old).unwrap();
    let restored = e.frame_generation();
    assert_ne!(painted, restored);
    assert_eq!(e.cpu_frame().unwrap()[0], 0xff11_2233);
    e.invalidate_presentation();
    assert_ne!(restored, e.frame_generation());
    assert_eq!(e.save_state().unwrap(), old);
}
