// SPDX-License-Identifier: MPL-2.0
use kilox::session::RecordSlotError;
use kilox_ffi::{EngineConfig, FfiError, KiloxEngine, RunStatus};
const JAR: &[u8] = include_bytes!("../../../tests/fixtures/android-embedding.jar");
fn fresh() -> KiloxEngine {
    KiloxEngine::prepare_runtime(JAR, None, 1, 240, 320, EngineConfig::default()).unwrap()
}
fn reject(engine: &mut KiloxEngine, bytes: &[u8]) {
    let before = engine.export_rms_bytes().unwrap();
    assert!(matches!(
        engine.import_rms_bytes(bytes),
        Err(FfiError::Storage(_))
    ));
    assert_eq!(before, engine.export_rms_bytes().unwrap());
}
#[test]
fn rms_roundtrips_and_rejects_invalid_images_atomically() {
    let mut source = fresh();
    let empty = source.export_rms_bytes().unwrap();
    source.boot(0).unwrap();
    let records = source.export_rms_bytes().unwrap();
    assert_ne!(records, empty);
    let mut target = fresh();
    target.import_rms_bytes(&records).unwrap();
    assert_eq!(records, target.export_rms_bytes().unwrap());
    let mut corrupt = records.clone();
    corrupt[20] ^= 1;
    reject(&mut target, &corrupt);
    reject(&mut target, &records[..records.len() - 1]);
    let other = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/embedding-config-48_0.jar"),
        None,
        1,
        4,
        4,
        EngineConfig::default(),
    )
    .unwrap();
    assert!(matches!(
        target.import_rms_bytes(&other.export_rms_bytes().unwrap()),
        Err(FfiError::Storage(RecordSlotError::PackageMismatch))
    ));
    assert_eq!(records, target.export_rms_bytes().unwrap());
    target.import_rms_bytes(&empty).unwrap();
    assert_eq!(empty, target.export_rms_bytes().unwrap());
    let mut limits = EngineConfig::default();
    limits.limits.records.max_records = 0;
    let mut limited = KiloxEngine::prepare_runtime(JAR, None, 1, 240, 320, limits).unwrap();
    reject(&mut limited, &records);
}

#[test]
fn rms_import_window_closes_on_execution_pause_or_restore() {
    let mut engine = fresh();
    let empty = engine.export_rms_bytes().unwrap();
    let saved = engine.save_state().unwrap();
    engine.set_boot_budget(1);
    assert_eq!(engine.boot(0).unwrap(), RunStatus::BudgetExhausted);
    assert!(engine.is_booting());
    reject(&mut engine, &empty);
    engine.set_boot_budget(500_000);
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    reject(&mut engine, &empty);
    engine.pause();
    reject(&mut engine, &empty);
    let mut restored = fresh();
    restored.load_state(&saved).unwrap();
    assert!(restored.is_booting());
    reject(&mut restored, &empty);
    let mut paused = fresh();
    paused.pause();
    reject(&mut paused, &empty);
}

#[test]
fn rms_open_store_blocks_import_even_mid_boot() {
    let mut engine = fresh();
    let empty = engine.export_rms_bytes().unwrap();
    engine.set_boot_budget(1);
    for _ in 0..10_000 {
        if engine.boot(0).unwrap() == RunStatus::Complete {
            break;
        }
        if matches!(
            engine.import_rms_bytes(&empty),
            Err(FfiError::Storage(RecordSlotError::RecordsInUse))
        ) {
            return;
        }
    }
    panic!("fixture never exposed its open launches store");
}
