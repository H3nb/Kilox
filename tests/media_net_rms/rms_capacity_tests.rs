// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room regression tests for configurable RMS quota ceilings (`RecordLimits`
//! in `MidletLimits` / `SessionRecords`), durable `RecordSlot` bounds, rollback on
//! commit failure, and snapshot wire compatibility across limit profiles.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use kilox::{
    execution::{SchedulerRunStop, Value, MAX_RUN_STEPS},
    host::{RecordStorage, RecordStorageError},
    session::{
        MidletLimits, MidletRuntime, MidletState, RecordError, RecordLimits, RecordSlot,
        SessionRecords,
    },
    snapshot::{crc32_ieee, SnapshotError},
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/RmsCapacityProbe.class");
const CLASS: &[u8] = b"net/RmsCapacityProbe";

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn probe_jar() -> Vec<u8> {
    let manifest = b"Manifest-Version: 1.0\r\nMIDlet-1: RmsCap, , net.RmsCapacityProbe\r\n\
         MicroEdition-Configuration: CLDC-1.1\r\nMicroEdition-Profile: MIDP-2.0\r\n\r\n";
    build_stored_zip(&[
        ("META-INF/MANIFEST.MF", manifest),
        ("net/RmsCapacityProbe.class", PROBE_CLASS),
    ])
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_to_complete(vm: &mut MidletRuntime) {
    for _ in 0..32 {
        match vm.run(MAX_RUN_STEPS).unwrap() {
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => return,
            SchedulerRunStop::BudgetExhausted => {}
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    panic!("probe did not complete");
}

#[test]
fn rms_default_limits_reject_oversized_records_while_opt_in_large_allows_them() {
    let jar = probe_jar();

    // 1. Default RecordLimits (64 KiB/record, 256 KiB total) reject 96 KiB record cleanly.
    let mut default_vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits {
            records: RecordLimits::default(),
            ..MidletLimits::frontend_defaults()
        },
    )
    .unwrap();
    run_to_complete(&mut default_vm);
    default_vm.request_start().unwrap();
    run_to_complete(&mut default_vm);
    assert_eq!(default_vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&default_vm, b"initialAvailable"), 256 * 1024);
    assert_eq!(int_field(&default_vm, b"largeWriteOk"), 0);
    assert_eq!(int_field(&default_vm, b"overflowRejectedOk"), 1);
    assert_eq!(int_field(&default_vm, b"finalRecordCount"), 0);

    // 2. Opt-in large limits (512 KiB/record, 4 MiB total) accept 3 x 96 KiB (288 KiB)
    //    and still reject the 600 KiB record (> 512 KiB single-record cap).
    let large_limits = MidletLimits {
        records: RecordLimits::large(),
        ..MidletLimits::frontend_defaults()
    };
    let mut large_vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        large_limits,
    )
    .unwrap();
    run_to_complete(&mut large_vm);
    large_vm.request_start().unwrap();
    run_to_complete(&mut large_vm);
    assert_eq!(large_vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&large_vm, b"initialAvailable"), 4 * 1024 * 1024);
    assert_eq!(int_field(&large_vm, b"largeWriteOk"), 1);
    assert_eq!(
        int_field(&large_vm, b"afterWritesAvailable"),
        4 * 1024 * 1024 - 3 * 96 * 1024
    );
    assert_eq!(int_field(&large_vm, b"overflowRejectedOk"), 1);
    assert_eq!(int_field(&large_vm, b"finalRecordCount"), 3);

    // 3. Snapshot round-trip: large snapshot restores into large runtime and is
    //    rejected cleanly with LimitExceeded by a default-limit runtime without mutation.
    let large_snap = large_vm.save_snapshot().unwrap();
    let mut restored_large = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        large_limits,
    )
    .unwrap();
    restored_large.restore_snapshot(&large_snap).unwrap();
    assert_eq!(
        restored_large.session().records().record_count("heavy"),
        Ok(3)
    );
    assert_eq!(
        restored_large.session().records().limits(),
        RecordLimits::large()
    );

    let default_before = default_vm.session().records().store_size("heavy");
    assert_eq!(
        default_vm.restore_snapshot(&large_snap),
        Err(SnapshotError::LimitExceeded)
    );
    assert_eq!(
        default_vm.session().records().store_size("heavy"),
        default_before
    );

    // 4. Default snapshot restores cleanly into a large-limit runtime while keeping large limits.
    let default_snap = default_vm.save_snapshot().unwrap();
    restored_large.restore_snapshot(&default_snap).unwrap();
    assert_eq!(
        restored_large.session().records().limits(),
        RecordLimits::large()
    );
    assert_eq!(
        restored_large.session().records().record_count("heavy"),
        Ok(0)
    );
}

#[test]
fn rms_limits_clamping_downward_guard_durable_slot_and_rollback() {
    // Hard ceilings clamp extreme caller values safely.
    let clamped = RecordLimits {
        max_stores: usize::MAX,
        max_records: usize::MAX,
        max_record_bytes: usize::MAX,
        max_payload_bytes: usize::MAX,
    }
    .sanitized();
    assert_eq!(clamped.max_stores, RecordLimits::HARD_MAX_STORES);
    assert_eq!(clamped.max_records, RecordLimits::HARD_MAX_RECORDS);
    assert_eq!(
        clamped.max_record_bytes,
        RecordLimits::HARD_MAX_RECORD_BYTES
    );
    assert_eq!(
        clamped.max_payload_bytes,
        RecordLimits::HARD_MAX_PAYLOAD_BYTES
    );

    // Downward set_limits refuses if live data exceeds new ceiling without mutating.
    let mut records = SessionRecords::new_with_limits(RecordLimits::large());
    records.create_store("rpg").unwrap();
    records.add_record("rpg", &vec![0xAB; 128 * 1024]).unwrap();
    assert_eq!(
        records.set_limits(RecordLimits::default()),
        Err(RecordError::LimitExceeded)
    );
    assert_eq!(records.limits(), RecordLimits::large());
    assert_eq!(records.record_count("rpg"), Ok(1));

    // Durable RecordSlot::open_with_limits persists > 256 KiB payload cleanly,
    // and rollback on failing storage preserves live state & limits.
    let jar = probe_jar();
    let large_limits = MidletLimits {
        records: RecordLimits::large(),
        ..MidletLimits::frontend_defaults()
    };
    let dir = test_directory("large-slot");
    {
        let mut vm = MidletRuntime::new_from_package_with_limits(
            &jar,
            None,
            1,
            Surface::new(16, 16, 0).unwrap(),
            large_limits,
        )
        .unwrap();
        let slot = RecordSlot::open_with_limits(&dir, RecordLimits::large()).unwrap();
        vm.attach_record_slot(slot).unwrap();
        run_to_complete(&mut vm);
        vm.request_start().unwrap();
        run_to_complete(&mut vm);
        assert_eq!(int_field(&vm, b"largeWriteOk"), 1);
    }
    {
        let mut reopened = MidletRuntime::new_from_package_with_limits(
            &jar,
            None,
            1,
            Surface::new(16, 16, 0).unwrap(),
            large_limits,
        )
        .unwrap();
        let slot = RecordSlot::open_with_limits(&dir, RecordLimits::large()).unwrap();
        assert!(reopened.attach_record_slot(slot).unwrap());
        assert_eq!(reopened.session().records().record_count("heavy"), Ok(3));
    }
    {
        // Default RecordSlot::open refuses the > 256 KiB file safely.
        let mut small = MidletRuntime::new_from_package_with_limits(
            &jar,
            None,
            1,
            Surface::new(16, 16, 0).unwrap(),
            MidletLimits {
                records: RecordLimits::default(),
                ..MidletLimits::frontend_defaults()
            },
        )
        .unwrap();
        let slot = RecordSlot::open(&dir).unwrap();
        assert!(small.attach_record_slot(slot).is_err());
    }
    fs::remove_dir_all(dir).unwrap();

    // Failing durable storage rolls back large-limit RMS writes cleanly.
    #[derive(Clone, Default)]
    struct FailingStorage {
        blob: Arc<Mutex<Option<Vec<u8>>>>,
    }
    impl RecordStorage for FailingStorage {
        fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
            Ok(self.blob.lock().unwrap().clone())
        }
        fn save(&mut self, _data: &[u8]) -> Result<(), RecordStorageError> {
            Err(RecordStorageError::Busy)
        }
    }
    let storage = FailingStorage::default();
    let mut vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        large_limits,
    )
    .unwrap();
    vm.attach_record_storage(Box::new(storage)).unwrap();
    run_to_complete(&mut vm);
    vm.request_start().unwrap();
    run_to_complete(&mut vm);
    assert_eq!(vm.session().records().store_names().count(), 0);
    assert_eq!(vm.session().records().limits(), RecordLimits::large());
}

fn test_directory(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kilox-rms-cap-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}
