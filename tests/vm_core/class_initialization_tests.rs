// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, SchedulerThreadState, Step, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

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
                include_bytes!("../fixtures/compiled/BrokenBase.class"),
            ),
            (
                "BrokenChild.class",
                include_bytes!("../fixtures/compiled/BrokenChild.class"),
            ),
            (
                "ClassInitMidlet.class",
                include_bytes!("../fixtures/compiled/ClassInitMidlet.class"),
            ),
            (
                "InitBase.class",
                include_bytes!("../fixtures/compiled/InitBase.class"),
            ),
            (
                "InitChild.class",
                include_bytes!("../fixtures/compiled/InitChild.class"),
            ),
            (
                "InitInterface.class",
                include_bytes!("../fixtures/compiled/InitInterface.class"),
            ),
            (
                "InitLog.class",
                include_bytes!("../fixtures/compiled/InitLog.class"),
            ),
            (
                "InitNewBase.class",
                include_bytes!("../fixtures/compiled/InitNewBase.class"),
            ),
            (
                "InitNewChild.class",
                include_bytes!("../fixtures/compiled/InitNewChild.class"),
            ),
            (
                "InitParentInterface.class",
                include_bytes!("../fixtures/compiled/InitParentInterface.class"),
            ),
            (
                "InitReader.class",
                include_bytes!("../fixtures/compiled/InitReader.class"),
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

#[test]
fn standalone_entry_initializes_once_before_its_first_instruction() {
    let bytes = include_bytes!("../fixtures/compiled/ClassInitProof.class");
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
