// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome, Value},
    session::{
        HeadlessSession, KeyInput, MidletLimits, MidletRuntime, MidletState, RecordSlot, TimedInput,
    },
    surface::Surface,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const STORE: &str = "rms-proof";
const CLASS: &[u8] = b"RmsProof";

fn probe_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for &(name, bytes) in entries {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap()
}

const OWNER_CHECK: &[u8] = include_bytes!("../fixtures/compiled/OwnerCheck.class");
const IDENTITY: &str = "MIDlet-Vendor: Kilox\nMIDlet-Name: Demo\nMIDlet-Version: 1.0\n";

fn owner_probe(identity: &str, with_jad: bool, expected: i32) {
    let manifest = format!(
        "Manifest-Version: 1.0\n{identity}MIDlet-1: Probe,,RmsOwnerProbe\n\
        MicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\n\n"
    );
    let jar = probe_jar(&[
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("OwnerCheck.class", OWNER_CHECK),
        (
            "RmsOwnerProbe.class",
            include_bytes!("../fixtures/compiled/RmsOwnerProbe.class"),
        ),
    ]);
    let surface = Surface::new(1, 1, 0).unwrap();
    let mut vm = if with_jad {
        let jad = format!(
            "{identity}MIDlet-Jar-URL: probe.jar\nMIDlet-Jar-Size: {}\n",
            jar.len()
        );
        MidletRuntime::new_from_package(&jar, Some(jad.as_bytes()), 1, surface)
    } else {
        MidletRuntime::new(&jar, b"RmsOwnerProbe", surface)
    }
    .unwrap();
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session()
            .scheduler()
            .static_field_for_class(b"RmsOwnerProbe", b"result", b"I"),
        Some(Value::Int(expected)),
        "identity {identity:?}"
    );
    assert_eq!(vm.session().records().get("slot", 1), Some(&[42][..]));
}

#[test]
fn rms_shared_open_reuses_only_the_effective_suite_handle() {
    owner_probe(IDENTITY, false, 1);
    owner_probe(IDENTITY, true, 1);
}

#[test]
fn rms_shared_open_rejects_unknown_owners_without_incrementing_opens() {
    for identity in [
        "MIDlet-Vendor: kilox\nMIDlet-Name: Demo\n",
        "MIDlet-Vendor: Kilox\nMIDlet-Name: demo\n",
        "MIDlet-Vendor: Other\nMIDlet-Name: Other\n",
        "MIDlet-Name: Demo\n",
        "MIDlet-Vendor: Kilox\n",
        "",
    ] {
        owner_probe(identity, false, 2);
    }
}

#[test]
fn rms_shared_open_reads_manifest_for_static_session_roots() {
    let manifest = format!("Manifest-Version: 1.0\n{IDENTITY}\n");
    let jar = probe_jar(&[
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("OwnerCheck.class", OWNER_CHECK),
    ]);
    let mut vm = HeadlessSession::new(
        &jar,
        &[
            (b"OwnerCheck", b"check", b"()I"),
            (b"OwnerCheck", b"reopen", b"()I"),
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(vm.run(8_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
    run_second_root(&mut vm, 42);
}

fn names_probe(limits: MidletLimits) -> MidletRuntime {
    let jar = probe_jar(&[(
        "RmsNamesProbe.class",
        include_bytes!("../fixtures/compiled/RmsNamesProbe.class"),
    )]);
    let mut vm = MidletRuntime::new_with_limits(
        &jar,
        b"RmsNamesProbe",
        Surface::new(1, 1, 0).unwrap(),
        limits,
    )
    .unwrap();
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(30_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

#[test]
fn rms_gc_lists_all_names_after_dead_arrays_but_respects_live_objects() {
    let mut limits = MidletLimits::frontend_defaults();
    limits.heap.object_records = 90;
    let mut vm = names_probe(limits);
    assert_eq!(
        vm.session()
            .scheduler()
            .static_field_for_class(b"RmsNamesProbe", b"result", b"I"),
        Some(Value::Int(8))
    );
    vm.request_pause().unwrap();
    vm.run(30_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(
        vm.session()
            .scheduler()
            .static_field_for_class(b"RmsNamesProbe", b"liveLimit", b"I"),
        Some(Value::Int(1))
    );
}

#[test]
fn rms_gc_list_respects_reference_array_byte_limit() {
    let mut limits = MidletLimits::frontend_defaults();
    // The expected and returned arrays each need eight 8-byte references.
    for (bytes, expected) in [(127, 777), (128, 8)] {
        limits.heap.array_bytes = bytes;
        let vm = names_probe(limits);
        assert_eq!(
            vm.session()
                .scheduler()
                .static_field_for_class(b"RmsNamesProbe", b"result", b"I"),
            Some(Value::Int(expected))
        );
    }
}

fn session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("../fixtures/midp-rms-45_3.jar"),
        &[(CLASS, b"prepare", b"()I"), (CLASS, b"finish", b"()I")],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn attach(vm: &mut HeadlessSession, directory: &Path) {
    vm.attach_record_slot(RecordSlot::open(directory).unwrap())
        .unwrap();
}

fn assert_prepared(vm: &HeadlessSession) {
    assert_eq!(vm.records().record_count(STORE), Ok(2));
    assert_eq!(vm.records().get(STORE, 1), Some(&[0x12, 0x23, 0x34][..]));
    assert_eq!(vm.records().get(STORE, 2), Some(&[][..]));
}

fn run_second_root(vm: &mut HeadlessSession, expected: i32) {
    vm.enqueue_input(TimedInput {
        at_nanos: vm.timeline().now_nanos(),
        key: KeyInput::Pressed(0),
    })
    .unwrap();
    let id = vm.dispatch_ready_input(1).unwrap().unwrap().1;
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(id),
        Some(SchedulerTerminalOutcome::Returned(expected))
    );
}

fn finish(vm: &mut HeadlessSession) {
    run_second_root(vm, 127);
    assert!(vm.records().store_names().all(|name| name != STORE));
}

#[test]
fn rms_guest_handles_continue_and_durable_records_reopen() {
    let directory = test_directory("reopen");
    let mut vm = session();
    attach(&mut vm, &directory);
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(15))
    );
    assert_prepared(&vm);
    finish(&mut vm);
    drop(vm);
    let mut reopened = session();
    attach(&mut reopened, &directory);
    assert!(reopened.records().store_names().all(|name| name != STORE));
    drop(reopened);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn failed_store_commit_leaves_no_guest_store() {
    let directory = test_directory("failed-commit");
    let mut vm = session();
    attach(&mut vm, &directory);
    fs::create_dir(directory.join(".records.pending")).unwrap();

    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(-90))
    );
    assert!(vm.records().store_names().all(|name| name != STORE));
    drop(vm);
    fs::remove_dir(directory.join(".records.pending")).unwrap();

    let mut reopened = session();
    attach(&mut reopened, &directory);
    assert!(reopened.records().store_names().all(|name| name != STORE));
    drop(reopened);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn backing_records_can_be_removed_with_a_guest_handle_open() {
    let mut vm = session();
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_prepared(&vm);
    assert_eq!(vm.records_mut().delete_store(STORE), Ok(true));
    assert!(vm.records().store_names().all(|name| name != STORE));
}

fn test_directory(test: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "kilox-rms-{test}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    directory
}

#[test]
fn rms_staging_preserves_wire_order_versions_and_payload_limits() {
    use kilox::session::{RecordError, SessionRecords};
    let mut live = SessionRecords::default();
    live.put("legacy", 7, b"old").unwrap();
    let verify = |source: &SessionRecords| {
        let mut wire = Vec::new();
        source.encode_into(&mut wire);
        let copy = source.staged_clone().unwrap();
        assert_eq!(copy, SessionRecords::decode(&wire).unwrap());
        let mut actual = Vec::new();
        copy.encode_into(&mut actual);
        assert_eq!(actual, wire);
        copy
    };
    verify(&live);
    live.create_store("empty").unwrap();
    live.create_store("data").unwrap();
    for _ in 0..2 {
        live.add_record("data", &vec![42; 65_536]).unwrap();
    }
    let id = live.add_record("data", &[1]).unwrap();
    let discarded = live.add_record("data", &[]).unwrap();
    live.delete_record("data", discarded).unwrap();
    let mut staged = verify(&live);
    staged.set_record("data", id, &[2]).unwrap();
    assert_eq!(
        staged.store_version("data").unwrap(),
        live.store_version("data").unwrap() + 1
    );
    assert_eq!(staged.add_record("data", &[]), Ok(discarded + 1));
    assert_eq!(live.get("data", id), Some(&[1][..]));
    assert_eq!(
        staged.set_record("data", id, &vec![0; 65_537]),
        Err(RecordError::LimitExceeded)
    );
    assert_eq!(staged.get("data", id), Some(&[2][..]));
    verify(&staged);
}

#[test]
fn rms_failed_set_preserves_guest_and_durable_records() {
    use kilox::host::{RecordStorage, RecordStorageError};
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Storage {
        blob: Arc<Mutex<Option<Vec<u8>>>>,
        reject: Arc<Mutex<bool>>,
    }
    impl RecordStorage for Storage {
        fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
            Ok(self.blob.lock().unwrap().clone())
        }
        fn save(&mut self, data: &[u8]) -> Result<(), RecordStorageError> {
            if *self.reject.lock().unwrap() {
                return Err(RecordStorageError::Busy);
            }
            *self.blob.lock().unwrap() = Some(data.to_vec());
            Ok(())
        }
    }
    let storage = Storage::default();
    let mut vm = session();
    vm.attach_record_storage(Box::new(storage.clone())).unwrap();
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_prepared(&vm);
    let old = storage.load().unwrap().unwrap();
    let version = vm.records().store_version(STORE).unwrap();
    *storage.reject.lock().unwrap() = true;
    run_second_root(&mut vm, -93);
    assert_prepared(&vm);
    assert_eq!(vm.records().store_version(STORE), Ok(version));
    assert_eq!(storage.load().unwrap().unwrap(), old);
    let mut restored = session();
    assert!(restored.load_records_from_storage(&storage).unwrap());
    assert_eq!(restored.records(), vm.records());
}
