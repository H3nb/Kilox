// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerRunStop, Value},
    host::{RecordStorage, RecordStorageError},
    session::{MidletRuntime, MidletState, SessionRecords},
    snapshot::SnapshotError,
    surface::Surface,
};
use std::sync::{Arc, Mutex};

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("../fixtures/rms-time-48_0.jar"),
        b"RmsTimeMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn cycle(vm: &mut MidletRuntime, clock: i64, times: [i64; 3], state: [i32; 4]) {
    vm.set_wall_clock_millis(clock);
    vm.request_start().unwrap();
    assert_eq!(vm.run(10000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    let scheduler = vm.session().scheduler();
    let owner = scheduler.launch_receiver().unwrap();
    for (field, expected) in ["before", "after", "other", "now"]
        .into_iter()
        .zip(times.into_iter().chain([clock]))
    {
        assert_eq!(
            scheduler.instance_field(owner, field.as_bytes(), b"J"),
            Some(Value::Long(expected)),
            "{field} at {clock}"
        );
    }
    for (field, expected) in ["version", "value", "events", "failures"]
        .into_iter()
        .zip(state)
    {
        assert_eq!(
            scheduler.instance_field(owner, field.as_bytes(), b"I"),
            Some(Value::Int(expected)),
            "{field} at {clock}"
        );
    }
    vm.request_pause().unwrap();
    assert_eq!(vm.run(2000).unwrap(), SchedulerRunStop::Complete);
}

#[test]
fn rms_time_follows_successful_mutations_and_survives_reopen_and_snapshot() {
    let mut vm = runtime();
    vm.run(2000).unwrap();
    let epoch = 1_797_134_798_817;
    cycle(&mut vm, epoch, [epoch; 3], [1, -1, 0, 0]);
    cycle(&mut vm, 20, [epoch, 20, epoch], [2, 7, 1, 0]);
    let checkpoint = vm.save_snapshot().unwrap();
    cycle(&mut vm, 30, [20, 30, epoch], [3, 8, 12, 0]);
    cycle(&mut vm, 40, [30, 30, epoch], [3, 8, 12, 1]);
    cycle(&mut vm, 50, [30, 50, epoch], [4, -1, 123, 1]);
    cycle(&mut vm, 60, [50, 50, epoch], [4, -1, 123, 1]);
    vm.restore_snapshot(&checkpoint).unwrap();
    assert_eq!(vm.save_snapshot().unwrap(), checkpoint);
    cycle(&mut vm, 70, [20, 70, epoch], [3, 8, 12, 0]);
}

#[derive(Clone, Default)]
struct Storage {
    bytes: Arc<Mutex<Option<Vec<u8>>>>,
    reject: Arc<Mutex<bool>>,
}

impl RecordStorage for Storage {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        Ok(self.bytes.lock().unwrap().clone())
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        if *self.reject.lock().unwrap() {
            return Err(RecordStorageError::Busy);
        }
        *self.bytes.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
}

#[test]
fn rms_time_rolls_back_with_records_and_events_on_storage_failure() {
    let storage = Storage::default();
    let mut vm = runtime();
    vm.attach_record_storage(Box::new(storage.clone())).unwrap();
    vm.run(2000).unwrap();
    cycle(&mut vm, 0, [0; 3], [1, -1, 0, 0]);
    let old = vm.save_snapshot().unwrap();
    cycle(&mut vm, 20, [0, 20, 0], [2, 7, 1, 0]);
    let durable = storage.load().unwrap().unwrap();
    *storage.reject.lock().unwrap() = true;
    assert_eq!(
        vm.restore_snapshot(&old),
        Err(SnapshotError::RecordStorageCommit)
    );
    cycle(&mut vm, 30, [20, 20, 0], [2, 7, 1, 1]);
    assert_eq!(storage.load().unwrap().unwrap(), durable);
    drop(vm);
    let mut reopened = runtime();
    assert!(reopened
        .attach_record_storage(Box::new(storage.clone()))
        .unwrap());
    reopened.run(2000).unwrap();
    cycle(&mut reopened, 40, [20, 20, 0], [2, 7, 0, 0]);
    *storage.reject.lock().unwrap() = false;
    reopened.restore_snapshot(&old).unwrap();
    assert_eq!(reopened.save_snapshot().unwrap(), old);
    cycle(&mut reopened, 50, [0, 50, 0], [2, 7, 1, 0]);
}

#[test]
fn rms_time_preserves_legacy_wire_bytes_and_rejects_truncated_timestamps() {
    for old in [
        &b"\0\x01\x01a\0\0\0\x01\0\0\0\x01X"[..],
        b"RMS\x02\0\x01\0\x01a\0\0\0\x01\0\0\0\x01\x01\0\0",
    ] {
        let mut bytes = Vec::new();
        SessionRecords::decode(old).unwrap().encode_into(&mut bytes);
        assert_eq!(bytes, old);
    }
    let mut vm = runtime();
    vm.run(2000).unwrap();
    cycle(&mut vm, -15, [-15; 3], [1, -1, 0, 0]);
    let records = vm.session().records();
    let mut bytes = Vec::new();
    records.encode_into(&mut bytes);
    assert!(bytes.starts_with(b"RMS\x03"));
    assert_eq!(bytes.len(), records.wire_len());
    assert_eq!(SessionRecords::decode(&bytes).unwrap(), *records);
    for end in 0..bytes.len() {
        assert!(SessionRecords::decode(&bytes[..end]).is_err());
    }
}
