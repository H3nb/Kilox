// SPDX-License-Identifier: MPL-2.0
#![cfg(feature = "workbench")]
use kilox::execution::{InspectedValue, PrimitiveScanQuery, PrimitiveValue, TraceMask};
use kilox_ffi::{EngineConfig, KiloxEngine};

#[test]
fn tracing_and_typed_edits_share_the_restore_boundary() {
    let mut engine = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/android-embedding.jar"),
        None,
        1,
        240,
        320,
        EngineConfig::default(),
    )
    .unwrap();
    engine.set_trace_mask(TraceMask::API, 256);
    engine.advance(0).unwrap();
    assert!(!engine.drain_trace_events().is_empty());
    assert!(engine.drain_trace_events().is_empty());
    let epoch = engine.watch_epoch();
    let addr = engine
        .inspection()
        .scan_primitives(PrimitiveScanQuery::default(), |v| {
            matches!(v, PrimitiveValue::Int(_))
        })[0]
        .address;
    let before = engine.inspection().read_watch_value(addr).unwrap();
    let saved = engine.save_state().unwrap();
    assert!(engine.load_state(&[]).is_err());
    assert!(engine
        .edit_watch(epoch, addr, PrimitiveValue::Int(999))
        .unwrap());
    assert_eq!(
        engine.inspection().read_watch_value(addr),
        Ok(InspectedValue::Primitive(PrimitiveValue::Int(999)))
    );
    engine.load_state(&saved).unwrap();
    assert!(!engine
        .edit_watch(epoch, addr, PrimitiveValue::Int(999))
        .unwrap());
    assert_eq!(engine.inspection().read_watch_value(addr).unwrap(), before);
}
