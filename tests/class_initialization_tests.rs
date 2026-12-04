// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, SchedulerThreadState, Step, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_CLASS_INIT_TRANSFER";

fn midlet() -> MidletRuntime {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Initialization Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Class Init, , ClassInitMidlet\n\n";
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: &[(&str, &[u8])] = &[
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "BrokenBase.class",
                include_bytes!("fixtures/compiled/BrokenBase.class"),
            ),
            (
                "BrokenChild.class",
                include_bytes!("fixtures/compiled/BrokenChild.class"),
            ),
            (
                "ClassInitMidlet.class",
                include_bytes!("fixtures/compiled/ClassInitMidlet.class"),
            ),
            (
                "InitBase.class",
                include_bytes!("fixtures/compiled/InitBase.class"),
            ),
            (
                "InitChild.class",
                include_bytes!("fixtures/compiled/InitChild.class"),
            ),
            (
                "InitInterface.class",
                include_bytes!("fixtures/compiled/InitInterface.class"),
            ),
            (
                "InitLog.class",
                include_bytes!("fixtures/compiled/InitLog.class"),
            ),
            (
                "InitNewBase.class",
                include_bytes!("fixtures/compiled/InitNewBase.class"),
            ),
            (
                "InitNewChild.class",
                include_bytes!("fixtures/compiled/InitNewChild.class"),
            ),
            (
                "InitParentInterface.class",
                include_bytes!("fixtures/compiled/InitParentInterface.class"),
            ),
            (
                "InitReader.class",
                include_bytes!("fixtures/compiled/InitReader.class"),
            ),
        ];
        for &(name, bytes) in entries {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn assert_waiting(vm: &MidletRuntime) {
    let scheduler = vm.session().scheduler();
    assert!(matches!(
        scheduler.thread_state(2),
        Some(SchedulerThreadState::WaitingForClassInitialization(_))
    ));
    assert_eq!(
        scheduler.thread_state(3),
        Some(SchedulerThreadState::WaitingForTimer {
            deadline: 10_000_000
        })
    );
}

fn complete(vm: &mut MidletRuntime) {
    assert_waiting(vm);
    assert_eq!(
        vm.drive(10_000_000, 4096).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.static_field(b"verified", b"I"),
        Some(Value::Int(1))
    );
    for (field, descriptor, name) in [
        (
            b"firstFailure".as_slice(),
            b"Ljava/lang/Error;".as_slice(),
            "java.lang.Error",
        ),
        (
            b"retryFailure".as_slice(),
            b"Ljava/lang/NoClassDefFoundError;".as_slice(),
            "java.lang.NoClassDefFoundError",
        ),
    ] {
        let thrown = scheduler.static_object_field(field, descriptor).unwrap();
        assert_eq!(scheduler.exception_class_name(thrown), Some(name));
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn initializer_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let active = fs::read(&path).unwrap();
    let expected = fs::read(path.with_extension("final")).unwrap();
    let mut vm = midlet();
    vm.restore_checkpoint(&active).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), active);
    complete(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), expected);
    let mut restored = midlet();
    restored.restore_checkpoint(&expected).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), expected);
    for runtime in [&mut vm, &mut restored] {
        pause_after_initialization(runtime);
    }
    assert_eq!(vm.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

fn with_thread_waiting_on_initialization() -> MidletRuntime {
    let mut vm = midlet();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(
        vm.session()
            .scheduler()
            .static_field(b"constructorSeen", b"I"),
        Some(Value::Int(42))
    );
    vm.request_start().unwrap();
    assert_eq!(vm.run(1024).unwrap(), SchedulerRunStop::Quiescent);
    assert_waiting(&vm);
    vm
}

fn pause_after_initialization(runtime: &mut MidletRuntime) {
    runtime.request_pause().unwrap();
    assert_eq!(runtime.run(256).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(runtime.state(), Some(MidletState::Paused));
    assert_eq!(
        runtime
            .session()
            .scheduler()
            .static_field(b"verified", b"I"),
        Some(Value::Int(2))
    );
}

#[test]
fn recursive_initialization_releases_the_waiting_thread() {
    let mut vm = with_thread_waiting_on_initialization();
    complete(&mut vm);
    pause_after_initialization(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn recursive_initialization_and_a_waiting_thread_survive_fresh_process_restore() {
    let mut vm = with_thread_waiting_on_initialization();
    let active = vm.checkpoint().unwrap();
    complete(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-class-init-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, active).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "initializer_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn standalone_entry_initializes_once_before_its_first_instruction() {
    let bytes = include_bytes!("fixtures/compiled/ClassInitProof.class");
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], b"ClassInitProof", b"answer", b"()I")
            .unwrap();
    let mut source = IntMachine::new(program);
    assert_eq!(source.static_field(b"answer", b"I"), Some(Value::Int(0)));
    assert!(matches!(source.step(), Step::Advanced { .. }));
    assert_eq!(source.frames().len(), 2);
    let mut restored = source.fork_detached();
    assert_eq!(restored.run(64), Some(42));
}
