// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{EngineConfig, KiloxEngine, RunStatus};

const JAR: &[u8] = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
fn open() -> KiloxEngine {
    let mut engine =
        KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, EngineConfig::default()).unwrap();
    engine.set_boot_budget(kilox::execution::MAX_RUN_STEPS);
    engine
}

#[test]
fn startup_continuations_roundtrip_and_reject_damaged_envelopes() {
    let mut engine = open();
    for dt in [0, 0, 0, 10_000_000, 0] {
        let saved = engine.save_state().unwrap();
        let mut copy = open();
        copy.load_state(&saved).unwrap();
        assert_eq!(copy.is_booting(), engine.is_booting());
        assert_eq!(copy.save_state().unwrap(), saved);
        assert_eq!(copy.boot(dt).unwrap(), engine.boot(dt).unwrap());
        assert_eq!(copy.save_state().unwrap(), engine.save_state().unwrap());
    }
    assert!(!engine.is_booting());
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    let saved = engine.save_state().unwrap();
    let n = saved.len() - 4;
    // Recompute CRC to exercise kind, package, layout, dimensions and phase validation.
    for offset in [8, 12, 13, 45, 77, 81, n - 1] {
        let mut bad = saved.clone();
        bad[offset] ^= 0xff;
        let crc = kilox::snapshot::crc32_ieee(&bad[..n]);
        bad[n..].copy_from_slice(&crc.to_le_bytes());
        assert!(engine.load_state(&bad).is_err());
        assert_eq!(engine.save_state().unwrap(), saved);
    }
}

#[test]
fn start_fault_cleanup_resumes_at_every_instruction() {
    fn prepare() -> KiloxEngine {
        let mut engine = KiloxEngine::prepare_runtime_for_class(
            include_bytes!("../../../tests/fixtures/midlet-faults.jar"),
            b"MidletStartFaultProof",
            16,
            24,
            EngineConfig::default(),
        )
        .unwrap();
        engine.set_boot_budget(1);
        engine
    }
    let mut original = prepare();
    let mut checkpoints = Vec::new();
    for _ in 0..100 {
        original.boot(0).unwrap();
        let bytes = original.save_state().unwrap();
        if bytes[bytes.len() - 10..bytes.len() - 4] == [3, 5, 0, 0, 0, 1] {
            checkpoints.push(bytes);
        }
        if !original.is_booting() {
            break;
        }
    }
    assert!(!original.is_booting());
    assert!(checkpoints.len() > 1);
    let end = original.save_state().unwrap();
    for (i, bytes) in checkpoints.iter().enumerate() {
        let mut copy = prepare();
        copy.load_state(bytes).unwrap();
        for expected in &checkpoints[i..] {
            assert_eq!(&copy.save_state().unwrap(), expected);
            copy.boot(0).unwrap();
        }
        assert!(!copy.is_booting());
        assert_eq!(copy.save_state().unwrap(), end);
    }
}
