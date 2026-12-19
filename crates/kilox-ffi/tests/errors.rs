// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{
    EngineConfig, ErrorKind, FfiError, KiloxEngine, KiloxPackage, MidletError, MidletFault,
    SnapshotError, TimelineError,
};

#[test]
fn host_can_branch_on_kind_and_retain_the_cause() {
    let jar = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
    assert_eq!(
        KiloxPackage::inspect(b"bad", None).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    let mut limits = EngineConfig::default().limits.archive;
    limits.archive_bytes = 1;
    assert_eq!(
        KiloxPackage::inspect_with_limits(jar, None, limits)
            .unwrap_err()
            .kind(),
        ErrorKind::Limit
    );
    let mut engine =
        KiloxEngine::prepare_runtime(jar, None, 2, 16, 24, EngineConfig::default()).unwrap();
    assert_eq!(
        engine.step_frame(0).unwrap_err().kind(),
        ErrorKind::InvalidState
    );
    assert_eq!(
        engine.load_state(b"bad").unwrap_err().kind(),
        ErrorKind::Snapshot
    );
    assert_eq!(
        engine.import_rms_bytes(b"bad").unwrap_err().kind(),
        ErrorKind::Storage
    );
    assert_eq!(
        FfiError::Snapshot(SnapshotError::RecordStorageCommit).kind(),
        ErrorKind::Storage
    );
    assert_eq!(
        FfiError::Timeline(TimelineError::PointerUnavailable).kind(),
        ErrorKind::Host
    );
    assert_eq!(
        FfiError::Timeline(TimelineError::QueueFull).kind(),
        ErrorKind::Limit
    );
    let error = engine.boot(0).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::GuestFault);
    assert!(matches!(
        error,
        FfiError::Midlet(MidletError::Fault(MidletFault::Execution(_)))
    ));
    assert_eq!(engine.boot(0).unwrap_err().kind(), ErrorKind::GuestFault);
}
