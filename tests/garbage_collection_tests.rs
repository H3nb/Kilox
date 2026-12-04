// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    classfile::parse_class,
    execution::{
        ExecutionError, HostObjectHandle, IntMachine, IntProgram, SchedulerRunStop, SchedulerStep,
        SchedulerTerminalOutcome, SchedulerThreadState, Step, Value,
    },
    session::{CallbackEntry, HeadlessSession},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::ErrorKind,
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{io::Write, sync::OnceLock};

const JAR: &[u8] = include_bytes!("fixtures/gc-proof-45_3.jar");
const SESSION_JAR: &[u8] = include_bytes!("fixtures/gc-session-45_3.jar");
const CLASS: &[u8] = b"GcSessionProof";
const GUEST_GC: &[u8] = include_bytes!("fixtures/compiled/GuestGcProof.class");

fn machine(class: &[u8], entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, class, entry, b"()I").unwrap())
}

#[test]
fn allocation_pressure_reclaims_garbage_without_executing_the_pending_instruction() {
    let mut vm = machine(b"GcProof", b"makeGarbage");
    let mut collections = 0;
    let mut highest_id = 0;
    let mut restored_after_collection = false;
    for _ in 0..20_000 {
        let frames = vm.frames().to_vec();
        match vm.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.frames(), frames);
                assert!(vm.object_count() < 64);
                collections += 1;
            }
            Step::Advanced { .. } => {
                if collections > 0 && !restored_after_collection {
                    #[cfg(feature = "legacy-checkpoint")]
                    if let Ok(image) = vm.checkpoint() {
                        assert_eq!(&image[8..12], &[0, 11, 0, 14]);
                        let mut restored = machine(b"GcProof", b"makeGarbage");
                        restored.restore_checkpoint(&image).unwrap();
                        assert_eq!(restored.checkpoint().unwrap(), image);
                        assert_eq!(restored, vm);
                        assert_eq!(restored.run(20_000), Some(42));
                        restored_after_collection = true;
                    }
                    #[cfg(not(feature = "legacy-checkpoint"))]
                    {
                        let mut fork = vm.fork_detached();
                        assert_eq!(fork, vm);
                        assert_eq!(fork.run(20_000), Some(42));
                        restored_after_collection = true;
                    }
                }
                for value in vm.frames().iter().flat_map(|frame| frame.operand_stack()) {
                    if let Value::Object(id) | Value::UninitializedObject(id) = value {
                        highest_id = highest_id.max(id.logical_id());
                    }
                }
            }
            Step::Returned(42) => break,
            step => panic!("unexpected allocation stop: {step:?}"),
        }
    }
    assert!(collections > 1);
    assert!(restored_after_collection);
    assert_eq!(highest_id, 512);
    assert_eq!(vm.run(1), Some(42));
}

#[test]
fn an_entirely_reachable_heap_fails_without_mutating_the_faulting_transition() {
    let mut vm = machine(b"GcProof", b"retainAll");
    for _ in 0..10_000 {
        let before_frames = vm.frames().to_vec();
        #[cfg(feature = "legacy-checkpoint")]
        let before_image = vm.checkpoint().ok();
        match vm.step() {
            Step::Advanced { .. } => {}
            Step::Failed(ExecutionError::ObjectLimitExceeded) => {
                assert_eq!(vm.frames(), before_frames);
                assert_eq!(vm.object_count(), 64);
                assert_eq!(
                    vm.static_field(b"retainedCount", b"I"),
                    Some(Value::Int(64))
                );
                let mut node = vm.static_field(b"retainedHead", b"LGcNode;");
                for value in (0..64).rev() {
                    let Some(Value::Object(id)) = node else {
                        panic!("broken retained chain")
                    };
                    assert_eq!(
                        vm.instance_field(id, b"value", b"I"),
                        Some(Value::Int(value))
                    );
                    node = vm.instance_field(id, b"next", b"LGcNode;");
                }
                assert_eq!(node, Some(Value::Null));
                #[cfg(feature = "legacy-checkpoint")]
                assert!(before_image.is_some());
                return;
            }
            step => panic!("unexpected reachable-heap stop: {step:?}"),
        }
    }
    panic!("live heap did not reach its bounded limit");
}

#[test]
fn array_and_image_payload_pressure_collects_before_the_object_count_limit() {
    for (class, entry, expected) in [
        (b"GcProof".as_slice(), b"arrayGarbage".as_slice(), 3),
        (b"GcImageProof", b"createLatest", 1536),
    ] {
        let mut vm = machine(class, entry);
        let mut collected = false;
        for _ in 0..2_000 {
            match vm.step() {
                Step::GarbageCollected { objects } => {
                    assert_eq!(objects, 1);
                    assert_eq!(vm.object_count(), 1);
                    #[cfg(feature = "legacy-checkpoint")]
                    let mut restored = {
                        let image = vm.checkpoint().unwrap();
                        let mut restored = machine(class, entry);
                        restored.restore_checkpoint(&image).unwrap();
                        restored
                    };
                    #[cfg(not(feature = "legacy-checkpoint"))]
                    let mut restored = vm.fork_detached();
                    assert_eq!(restored, vm);
                    assert_eq!(restored.run(2_000), Some(expected));
                    collected = true;
                }
                Step::Advanced { .. } => {}
                Step::Returned(value) => {
                    assert_eq!(value, expected);
                    break;
                }
                step => panic!("unexpected payload stop: {step:?}"),
            }
        }
        assert!(collected);
        assert_eq!(vm.run(1), Some(expected));
        let Value::Object(id) = vm
            .static_field_for_class(
                class,
                if class == b"GcProof" {
                    b"latestArray"
                } else {
                    b"latestImage"
                },
                if class == b"GcProof" {
                    b"[I"
                } else {
                    b"Ljavax/microedition/lcdui/Image;"
                },
            )
            .unwrap()
        else {
            panic!("lost latest payload");
        };
        if class == b"GcProof" {
            let array = vm.int_array(id).unwrap();
            assert_eq!(array.len(), 524288);
            assert_eq!(array[0], 3);
            assert_eq!(array[524287], 0);
        } else {
            assert!(vm
                .image(id)
                .unwrap()
                .surface()
                .pixels()
                .iter()
                .all(|pixel| *pixel == 0xffff_ffff));
        }
    }
}

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        SESSION_JAR,
        CLASS,
        &[CallbackEntry {
            receiver_class: CLASS,
            name: b"tick",
            descriptor: b"(I)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn suspended_session() -> HeadlessSession {
    let mut vm = session();
    assert_eq!(vm.run(500), SchedulerRunStop::Complete);
    let receiver = vm.scheduler().launch_receiver().unwrap();
    let retained = vm
        .scheduler()
        .instance_object_field(receiver, b"retained", b"LGcNode;")
        .unwrap();
    let garbage = vm
        .scheduler()
        .instance_object_field(receiver, b"discarded", b"LGcNode;")
        .unwrap();
    let values = vm
        .scheduler()
        .instance_object_field(receiver, b"values", b"[I")
        .unwrap();
    vm.spawn_callback(receiver, b"tick", Some(512)).unwrap();
    let mut collected = false;
    for _ in 0..20_000 {
        let time = vm.timeline().now_nanos();
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.timeline().now_nanos(), time);
                assert_eq!(vm.scheduler().object_class_name(garbage), None);
                assert_eq!(
                    vm.scheduler()
                        .instance_object_field(receiver, b"retained", b"LGcNode;"),
                    Some(retained)
                );
                collected = true;
            }
            SchedulerStep::Quiescent => break,
            SchedulerStep::ExecutionFailed(failure) => panic!("GC callback failed: {failure:?}"),
            _ => {}
        }
    }
    assert!(collected);
    assert_eq!(vm.scheduler().next_timer_deadline(), Some(10));
    assert_eq!(
        vm.scheduler()
            .instance_object_field(receiver, b"alias", b"LGcNode;"),
        Some(retained)
    );
    assert_eq!(
        vm.scheduler().instance_field(retained, b"value", b"I"),
        Some(Value::Int(18))
    );
    assert_eq!(vm.scheduler().int_array(values), Some([7, 11].as_slice()));
    assert_eq!(
        vm.scheduler()
            .instance_field(receiver, b"retainedWide", b"J"),
        Some(Value::Long(0x1122334455667788))
    );
    vm
}

#[test]
fn collected_cycles_expire_handles_while_aliases_and_paused_timer_restore_survive() {
    let mut source = suspended_session();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[62..66], &[0, 11, 0, 25]);
        let mut target = session();
        target.pause();
        target.set_speed_percent(200).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let mut vm = suspended_session();
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert_eq!(target.drive(100, 20_000), Ok(SchedulerRunStop::Paused));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
    target.resume();
    assert_eq!(target.drive(5, 20_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(source.drive(10, 20_000), Ok(SchedulerRunStop::Complete));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
    let receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(
        target.scheduler().instance_field(receiver, b"marker", b"I"),
        Some(Value::Int(42))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn gc_timer_process_probe() {
    let Ok(mode) = std::env::var("J2ME_GC_PROCESS_MODE") else {
        return;
    };
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_GC_PROCESS_IMAGE").unwrap());
    let mut vm = if mode == "produce" {
        let vm = suspended_session();
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        vm
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let mut vm = session();
        vm.restore_checkpoint(&std::fs::read(&path).unwrap())
            .unwrap();
        vm
    };
    assert_eq!(vm.drive(10, 20_000), Ok(SchedulerRunStop::Complete));
    let receiver = vm.scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.scheduler().instance_field(receiver, b"marker", b"I"),
        Some(Value::Int(42))
    );
    let final_image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(path.with_extension("expected"), final_image).unwrap();
    } else {
        assert_eq!(
            final_image,
            std::fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn run_gc_process_probe(worker: &str) {
    static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);
    let directory = loop {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("j2me-gc-{}-{sequence}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => break path,
            // A previous test process with a reused PID may have left a directory.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("could not create {}: {error}", path.display()),
        }
    };
    let image = directory.join("checkpoint");
    for mode in ["produce", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", worker, "--nocapture"])
            .env("J2ME_GC_PROCESS_MODE", mode)
            .env("J2ME_GC_PROCESS_IMAGE", &image)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for path in [
        image.with_extension("expected"),
        image.with_extension("pid"),
        image,
    ] {
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(directory).unwrap();
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn collected_heap_and_callback_timer_restore_in_a_different_process() {
    run_gc_process_probe("gc_timer_process_probe");
}

#[test]
fn guest_gc_collects_below_pressure_in_both_single_machine_preparers() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[GUEST_GC],
        b"GuestGcProof",
        b"direct",
        b"()I",
    )
    .unwrap();
    let class = parse_class(GUEST_GC).unwrap();
    let singleton = IntProgram::prepare_reference_program(&class, b"direct", b"()I").unwrap();
    for program in [program, singleton] {
        let mut vm = IntMachine::new(program);
        assert_eq!(vm.run(500), Some(42));
        assert_eq!(vm.object_count(), 1);
    }
}

fn guest_gc_session() -> HeadlessSession {
    static ARCHIVE: OnceLock<Vec<u8>> = OnceLock::new();
    let jar = ARCHIVE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let (entry, config) = archive.new_file("GuestGcProof.class").start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(GUEST_GC).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
        archive.finish().unwrap()
    });
    HeadlessSession::new(
        jar,
        &[
            (b"GuestGcProof", b"collect", b"()I"),
            (b"GuestGcProof", b"retainAcrossSleep", b"()I"),
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn before_guest_gc(vm: &mut HeadlessSession) -> HostObjectHandle {
    let mut discarded = None;
    for _ in 0..200 {
        match (discarded, vm.scheduler().static_field(b"discarded", b"[I")) {
            (Some(handle), Some(Value::Null)) => return handle,
            (_, Some(Value::Object(_))) => {
                discarded = vm.scheduler().static_object_field(b"discarded", b"[I");
            }
            _ => {}
        }
        assert!(matches!(
            vm.step(),
            SchedulerStep::Advanced { .. } | SchedulerStep::TimerBlocked { .. }
        ));
    }
    panic!("guest did not reach System.gc()");
}

#[test]
fn guest_gc_keeps_other_threads_roots() {
    let mut vm = guest_gc_session();
    let discarded = Some(before_guest_gc(&mut vm));
    assert_eq!(vm.scheduler().object_count(), 2);
    assert_eq!(
        vm.scheduler().thread_state(2),
        Some(SchedulerThreadState::WaitingForTimer {
            deadline: 1_000_000
        })
    );
    assert!(matches!(
        vm.step(),
        SchedulerStep::Advanced { thread_id: 1, .. }
    ));
    assert_eq!(vm.scheduler().object_count(), 1);
    if let Some(handle) = discarded {
        assert_eq!(vm.scheduler().object_class_name(handle), None);
    }
    assert_eq!(
        vm.drive(1_000_000, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    for (thread_id, answer) in [(1, 42), (2, 73)] {
        assert_eq!(
            vm.scheduler().thread_terminal_outcome(thread_id),
            Some(SchedulerTerminalOutcome::Returned(answer))
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_gc_process_probe() {
    let Ok(mode) = std::env::var("J2ME_GC_PROCESS_MODE") else {
        return;
    };
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_GC_PROCESS_IMAGE").unwrap());
    let mut vm = guest_gc_session();
    let discarded = if mode == "produce" {
        let handle = before_guest_gc(&mut vm);
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        Some(handle)
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let image = std::fs::read(&path).unwrap();
        vm.restore_checkpoint(&image).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        None
    };
    assert_eq!(vm.scheduler().object_count(), 2);
    assert_eq!(
        vm.scheduler().thread_state(2),
        Some(SchedulerThreadState::WaitingForTimer {
            deadline: 1_000_000
        })
    );
    assert!(matches!(
        vm.step(),
        SchedulerStep::Advanced { thread_id: 1, .. }
    ));
    assert_eq!(vm.scheduler().object_count(), 1);
    if let Some(handle) = discarded {
        assert_eq!(vm.scheduler().object_class_name(handle), None);
    }
    assert_eq!(
        vm.drive(1_000_000, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    for (thread_id, answer) in [(1, 42), (2, 73)] {
        assert_eq!(
            vm.scheduler().thread_terminal_outcome(thread_id),
            Some(SchedulerTerminalOutcome::Returned(answer))
        );
    }
    let final_image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(path.with_extension("expected"), final_image).unwrap();
    } else {
        assert_eq!(
            final_image,
            std::fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_gc_resumes_in_a_fresh_process_with_other_threads_roots() {
    run_gc_process_probe("guest_gc_process_probe");
}
