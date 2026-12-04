// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{
        CallbackEntry, IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, Step, Value,
    },
    session::HeadlessSession,
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/guest-strings-45_3.jar");
const CLASS: &[u8] = b"StringGuestProof";
const STRING: &[u8] = b"Ljava/lang/String;";
const STRING_CONSTANT_VALUE_PRODUCER: &[u8] =
    include_bytes!("fixtures/compiled/StringConstantValueProducer.class");
const STRING_CONSTANT_VALUE_READER: &[u8] =
    include_bytes!("fixtures/compiled/StringConstantValueReader.class");

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

#[test]
fn original_guest_strings_preserve_units_methods_and_exception_rules() {
    for entry in [
        b"constructorsAndUnits".as_slice(),
        b"valueMethods",
        b"nullAndRangeFailuresAreAtomic",
        b"wideLdc",
        b"checkpointRoot",
    ] {
        let mut vm = machine(entry);
        assert_eq!(
            vm.run(10_000),
            Some(42),
            "{entry:?}: failure={:?}, exception={:?}",
            vm.failure(),
            vm.uncaught_exception()
        );
    }
}

#[test]
fn singleton_reference_preparer_uses_the_same_string_adapters() {
    let archive = PackageArchive::open(JAR).unwrap();
    let bytes = archive.read("StringGuestProof.class").unwrap().unwrap();
    let mut class = parse_class(&bytes).unwrap();
    // This preparer's historical boundary is 48.0; the original code/constant
    // pool is unchanged. Closed-bundle/process proofs consume the actual 45.3 JAR.
    class.major_version = 48;
    class.minor_version = 0;
    for entry in [
        b"valueMethods".as_slice(),
        b"nullAndRangeFailuresAreAtomic",
        b"checkpointRoot",
    ] {
        let program = IntProgram::prepare_reference_program(&class, entry, b"()I").unwrap();
        assert_eq!(IntMachine::new(program).run(10_000), Some(42));
    }
}

#[test]
fn native_returned_char_array_enables_its_heap_profile_without_other_char_operations() {
    let mut source = machine(b"arrayThroughObject");
    for _ in 0..1_000 {
        if let Some(Value::Object(id)) = source.operand_stack().last().copied() {
            if source.object_class_name(id) == Some(b"[C") {
                assert_eq!(source.char_array(id), Some([65, 66].as_slice()));
                #[cfg(feature = "legacy-checkpoint")]
                let mut restored = {
                    let image = source.checkpoint().unwrap();
                    assert_eq!(&image[8..12], &[0, 8, 0, 16]);
                    let mut restored = machine(b"arrayThroughObject");
                    restored.restore_checkpoint(&image).unwrap();
                    restored
                };
                #[cfg(not(feature = "legacy-checkpoint"))]
                let mut restored = source.fork_detached();
                assert_eq!(restored.char_array(id), Some([65, 66].as_slice()));
                assert_eq!(restored.run(1_000), Some(42));
                assert_eq!(
                    restored.static_field(b"objectArray", b"Ljava/lang/Object;"),
                    Some(Value::Object(id))
                );
                return;
            }
        }
        assert!(matches!(
            source.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("native String.toCharArray did not return its char array");
}

#[test]
fn string_payload_pressure_collects_before_retrying_the_same_instruction() {
    let mut vm = machine(b"payloadPressure");
    let mut collections = 0;
    for _ in 0..10_000 {
        let before = vm.pc();
        match vm.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.pc(), before);
                collections += 1;
            }
            Step::Advanced { .. } => {}
            Step::Returned(value) => {
                assert_eq!(value, 42);
                assert!(collections > 0);
                return;
            }
            step => panic!("unexpected String pressure transition: {step:?}"),
        }
    }
    panic!("String payload pressure did not finish");
}

fn assert_aliases(vm: &IntMachine) {
    let canonical = vm.static_field(b"checkpointCanonical", STRING).unwrap();
    assert!(matches!(canonical, Value::Object(_)));
    assert_eq!(vm.static_field(b"checkpointAlias", STRING), Some(canonical));
    assert_ne!(
        vm.static_field(b"checkpointCopied", STRING),
        Some(canonical)
    );
}

fn suspended() -> IntMachine {
    let mut vm = machine(b"checkpointRoot");
    for _ in 0..10_000 {
        if vm.frames().len() == 2
            && vm.frame_method_signature(1)
                == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
        {
            assert_aliases(&vm);
            return vm;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("String guest did not reach its checkpoint gate");
}

#[test]
fn literal_intern_identity_survives_core_restore_before_first_literal_load() {
    let mut source = suspended();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[10..12], &16u16.to_be_bytes());
        let mut restored = machine(b"checkpointRoot");
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source.fork_detached();
    assert_aliases(&restored);
    assert_eq!(source.run(10_000), Some(42));
    assert_eq!(restored.run(10_000), Some(42));
}

fn entry(phase: &str) -> &'static [u8] {
    match phase {
        "canonical" => b"checkpointRoot",
        "collected" => b"payloadPressure",
        _ => panic!("unknown phase"),
    }
}

fn suspended_core(phase: &str) -> (IntMachine, u64) {
    if phase == "canonical" {
        let vm = suspended();
        let Value::Object(id) = vm.static_field(b"checkpointCanonical", STRING).unwrap() else {
            unreachable!()
        };
        return (vm, id.logical_id());
    }
    let mut vm = machine(entry(phase));
    let mut canonical = None;
    let mut collected = false;
    for _ in 0..10_000 {
        if vm.frame_method_signature(vm.frames().len() - 1)
            == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
        {
            if let Some(Value::Object(id)) = vm.static_field(b"retainedIntern", STRING) {
                canonical = Some(id.logical_id());
            }
            if collected
                && matches!(
                    vm.static_field(b"pressureSecond", STRING),
                    Some(Value::Object(_))
                )
            {
                assert_eq!(
                    vm.static_field(b"pressureSecond", STRING),
                    vm.static_field(b"pressureAlias", STRING)
                );
                return (vm, canonical.unwrap());
            }
        }
        match vm.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                collected = true;
            }
            Step::Advanced { .. } => {}
            step => panic!("String suspension: {step:?}"),
        }
    }
    panic!("missing completed post-GC String gate");
}

fn finish_core(
    vm: &mut IntMachine,
    phase: &str,
    canonical: u64,
    mut at_return: impl FnMut(&IntMachine),
) {
    let archive = PackageArchive::open(JAR).unwrap();
    let bytes = archive.read("StringGuestProof.class").unwrap().unwrap();
    let class = parse_class(&bytes).unwrap();
    let code = class
        .methods
        .iter()
        .find(|m| class.utf8_bytes(m.name_index) == Some(entry(phase)))
        .unwrap()
        .code
        .as_ref()
        .unwrap();
    for _ in 0..10_000 {
        if vm.frames().len() == 1 && code.instructions[vm.pc()] == 0xac {
            assert_eq!(vm.operand_stack(), [Value::Int(42)]);
            let field = if phase == "canonical" {
                b"checkpointAlias".as_slice()
            } else {
                b"pressureInternAlias"
            };
            let Some(Value::Object(id)) = vm.static_field(field, STRING) else {
                panic!("missing canonical alias")
            };
            assert_eq!(id.logical_id(), canonical);
            at_return(vm);
            assert_eq!(vm.step(), Step::Returned(42));
            return;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("String continuation did not return");
}

fn callback(phase: &str) -> &'static [u8] {
    match phase {
        "canonical" => b"checkpointCallback",
        "collected" => b"pressureCallback",
        "literal" => b"literalCallback",
        _ => panic!("unknown phase"),
    }
}

fn session(phase: &str) -> HeadlessSession {
    HeadlessSession::new_for_class(
        JAR,
        CLASS,
        &[CallbackEntry {
            receiver_class: CLASS,
            name: callback(phase),
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn suspended_session(phase: &str) -> (HeadlessSession, u64) {
    let mut vm = session(phase);
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.scheduler().launch_receiver().unwrap();
    assert_eq!(receiver.logical_id(), 1);
    assert!(vm
        .scheduler()
        .instance_object_field(receiver, b"constructorLiteral", STRING)
        .is_some());
    let thread = vm.spawn_callback(receiver, callback(phase), None).unwrap();
    let mut canonical = None;
    let mut collected = false;
    for _ in 0..10_000 {
        let scheduler = vm.scheduler();
        let frames = scheduler.thread_frames(thread).unwrap();
        if scheduler.thread_frame_method_signature(thread, frames.len() - 1)
            == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
        {
            let field = if phase == "canonical" {
                b"checkpointCanonical".as_slice()
            } else {
                b"retainedIntern"
            };
            if let Some(handle) = scheduler.static_object_field(field, STRING) {
                canonical = Some(handle.logical_id());
            }
            if phase == "canonical"
                || (collected
                    && scheduler
                        .static_object_field(b"pressureSecond", STRING)
                        .is_some())
            {
                return (vm, canonical.unwrap());
            }
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } => {
                assert!(objects > 0);
                collected = true;
            }
            SchedulerStep::Advanced { .. } => {}
            step => panic!("String session suspension: {step:?}"),
        }
    }
    panic!("String callback did not suspend");
}

fn finish_session(vm: &mut HeadlessSession, phase: &str, canonical: u64) {
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    let scheduler = vm.scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    assert_eq!(receiver.logical_id(), 1);
    assert_eq!(
        scheduler.instance_field(receiver, b"callbackResult", b"I"),
        Some(Value::Int(42))
    );
    let field = if phase == "canonical" {
        b"checkpointAlias".as_slice()
    } else {
        b"pressureInternAlias"
    };
    assert_eq!(
        scheduler
            .static_object_field(field, STRING)
            .unwrap()
            .logical_id(),
        canonical
    );
}

#[test]
fn string_scheduler_preserves_launch_identity_pause_and_dynamic_context_profiles() {
    for phase in ["canonical", "collected"] {
        let (mut source, canonical) = suspended_session(phase);
        #[cfg(feature = "legacy-checkpoint")]
        let mut restored = {
            let image = source.checkpoint().unwrap();
            let mut restored = session(phase);
            restored.pause();
            restored.set_speed_percent(200).unwrap();
            restored.restore_checkpoint(&image).unwrap();
            restored
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut restored = {
            let (mut vm, replayed) = suspended_session(phase);
            assert_eq!(replayed, canonical);
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(restored.drive(100, 10_000), Ok(SchedulerRunStop::Paused));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
        restored.resume();
        finish_session(&mut source, phase, canonical);
        finish_session(&mut restored, phase, canonical);
        #[cfg(feature = "legacy-checkpoint")]
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(source.checkpoint().unwrap(), restored.checkpoint().unwrap());
    }
    let mut source = session("literal");
    assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
    source
        .spawn_callback(
            source.scheduler().launch_receiver().unwrap(),
            callback("literal"),
            None,
        )
        .unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let at = image
            .windows(8)
            .position(|bytes| bytes == b"J2MECP\0\0")
            .unwrap();
        assert_eq!(&image[at + 8..at + 12], &[0, 8, 0, 27]);
        let mut restored = session("literal");
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source;
    assert_eq!(restored.run(1_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.scheduler().instance_field(
            restored.scheduler().launch_receiver().unwrap(),
            b"callbackResult",
            b"I"
        ),
        Some(Value::Int(42))
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let mut checksum = !0u32;
    for byte in image[..16].iter().chain(&image[20..]) {
        checksum ^= u32::from(*byte);
        for _ in 0..8 {
            checksum = (checksum >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(checksum & 1));
        }
    }
    image[16..20].copy_from_slice(&(!checksum).to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn hostile_string_images_fail_before_replacing_the_target() {
    let source = suspended();
    let image = source.checkpoint().unwrap();
    let mut target = machine(b"checkpointRoot");
    let before = target.checkpoint().unwrap();
    let Value::Object(canonical) = source.static_field(b"checkpointCanonical", STRING).unwrap()
    else {
        unreachable!()
    };
    let Value::Object(copy) = source.static_field(b"checkpointCopied", STRING).unwrap() else {
        unreachable!()
    };
    let locate = |id: u64, interned: u8| {
        let mut record = (id as u16).to_be_bytes().to_vec();
        record.extend_from_slice(&[
            0, 25, 1, interned, 0, 0, 0, 4, 0, 76, 0, 65, 0, 84, 0, 69, 0,
        ]);
        let positions: Vec<_> = image
            .windows(record.len())
            .enumerate()
            .filter_map(|(at, bytes)| (bytes == record).then_some(at))
            .collect();
        assert_eq!(positions.len(), 1);
        positions[0]
    };
    let canonical_at = locate(canonical.logical_id(), 1);
    let copy_at = locate(copy.logical_id(), 0);
    for (offset, bytes, expected) in [
        (canonical_at + 5, vec![2], CheckpointError::InvalidEncoding),
        (
            canonical_at + 4,
            vec![0],
            CheckpointError::InvalidObjectGraph,
        ),
        (
            canonical_at + 6,
            524289u32.to_be_bytes().to_vec(),
            CheckpointError::InputTooLarge,
        ),
        (copy_at + 5, vec![1], CheckpointError::InvalidObjectGraph),
    ] {
        let mut hostile = image.clone();
        hostile[offset..offset + bytes.len()].copy_from_slice(&bytes);
        rechecksum(&mut hostile);
        assert_eq!(target.restore_checkpoint(&hostile), Err(expected));
        assert_eq!(target.checkpoint().unwrap(), before);
    }
    let mut old_runtime = image;
    old_runtime[10..12].copy_from_slice(&15u16.to_be_bytes());
    assert_eq!(
        target.restore_checkpoint(&old_runtime),
        Err(CheckpointError::UnsupportedRuntimeVersion)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
}

#[test]
fn caught_constructor_failures_are_collected_before_core_and_session_restore() {
    let name = b"nullAndRangeFailuresAreAtomic";
    let mut core = machine(name);
    let archive = PackageArchive::open(JAR).unwrap();
    let bytes = archive.read("StringGuestProof.class").unwrap().unwrap();
    let class = parse_class(&bytes).unwrap();
    let code = class
        .methods
        .iter()
        .find(|m| class.utf8_bytes(m.name_index) == Some(name.as_slice()))
        .unwrap()
        .code
        .as_ref()
        .unwrap();
    let mut collections = 0;
    let mut core_restored = false;
    for _ in 0..10_000 {
        if core.frames().len() == 1 && code.instructions[core.pc()] == 0xac {
            assert_eq!(core.operand_stack(), [Value::Int(42)]);
            assert!(collections > 0);
            #[cfg(feature = "legacy-checkpoint")]
            let mut restored = {
                let image = core.checkpoint().unwrap();
                let mut restored = machine(name);
                restored.restore_checkpoint(&image).unwrap();
                restored
            };
            #[cfg(not(feature = "legacy-checkpoint"))]
            let mut restored = core.fork_detached();
            assert_eq!(restored.run(100), Some(42));
            core_restored = true;
            break;
        }
        let pc = core.pc();
        match core.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(core.pc(), pc);
                collections += 1;
            }
            Step::Advanced { .. } => {}
            step => panic!("caught String constructor: {step:?}"),
        }
    }
    assert!(
        core_restored,
        "caught String faults never reached the return boundary"
    );
    let create = || {
        HeadlessSession::new(
            JAR,
            &[(CLASS, name, b"()I"), (CLASS, b"wideLdc", b"()I")],
            Surface::new(1, 1, 0).unwrap(),
        )
        .unwrap()
    };
    let pending = || {
        let mut source = create();
        let handler = usize::from(code.exceptions[0].handler_pc);
        let mut caught = false;
        for _ in 0..1_000 {
            if source.scheduler().selected_thread_id() == Some(1)
                && source.scheduler().thread_frames(1).unwrap().len() == 1
                && source.scheduler().thread_frame_pc(1, 0) == Some(handler)
            {
                caught = true;
                break;
            }
            assert!(matches!(
                source.step(),
                SchedulerStep::Advanced { .. } | SchedulerStep::GarbageCollected { .. }
            ));
        }
        assert!(caught);
        #[cfg(feature = "legacy-checkpoint")]
        {
            assert_eq!(
                source.checkpoint(),
                Err(kilox::session::SessionError::CoreCheckpoint(
                    CheckpointError::UnsupportedState
                ))
            );
        }
        let before_count = source.scheduler().object_count();
        let before_quantum = source.scheduler().remaining_quantum();
        let before_time = source.timeline().now_nanos();
        source.pause();
        assert_eq!(source.step(), SchedulerStep::Paused);
        assert_eq!(source.drive(100, 1_000), Ok(SchedulerRunStop::Paused));
        assert_eq!(source.scheduler().object_count(), before_count);
        source.resume();
        assert!(
            matches!(source.step(), SchedulerStep::GarbageCollected { objects } if objects > 0)
        );
        assert_eq!(source.scheduler().thread_frame_pc(1, 0), Some(handler));
        assert_eq!(source.scheduler().selected_thread_id(), Some(1));
        assert_eq!(source.scheduler().remaining_quantum(), before_quantum);
        assert_eq!(source.timeline().now_nanos(), before_time);
        source
    };
    let mut source = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut caught_restore = {
        let caught_image = source.checkpoint().unwrap();
        let mut caught_restore = create();
        caught_restore.restore_checkpoint(&caught_image).unwrap();
        caught_restore
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut caught_restore = pending();
    assert_eq!(caught_restore.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(source.run(10_000), SchedulerRunStop::Complete);
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = create();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source;
    assert_eq!(restored.run(100), SchedulerRunStop::Complete);
}

#[test]
fn reference_preparer_keeps_constant_values_and_clinit_outside_its_subset() {
    use kilox::{
        classfile::{Attribute, Constant},
        execution::PrepareErrorKind,
    };
    let archive = PackageArchive::open(JAR).unwrap();
    let bytes = archive.read("StringGuestProof.class").unwrap().unwrap();
    let mut class = parse_class(&bytes).unwrap();
    class.major_version = 48;
    class.minor_version = 0;
    let attribute = class.constant_pool.len() as u16;
    class.constant_pool.push(Constant::Utf8(b"ConstantValue"));
    class.fields[0].attributes.push(Attribute {
        name_index: attribute,
        info_offset: 0,
        info: &[0, 1],
    });
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"checkpointRoot", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("ConstantValue unsupported")
    );
    class.fields[0].attributes.pop();
    let method = class
        .methods
        .iter()
        .find(|m| class.utf8_bytes(m.name_index) == Some(b"poolPadding".as_slice()))
        .unwrap()
        .name_index;
    class.constant_pool[method as usize] = Constant::Utf8(b"<clinit>");
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"checkpointRoot", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("class initialization unsupported")
    );
}

#[cfg(feature = "legacy-checkpoint")]
const STRING_CONSTANT_VALUE_TRANSFER: &str = "KILOX_STRING_CONSTANT_VALUE_TRANSFER";

fn string_constant_value_machine() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            &[STRING_CONSTANT_VALUE_PRODUCER, STRING_CONSTANT_VALUE_READER],
            b"StringConstantValueReader",
            b"answer",
            b"()I",
        )
        .unwrap(),
    )
}

fn string_constant_value_initialized(vm: &IntMachine) -> bool {
    vm.frame_method_signature(0) == Some((b"answer".as_slice(), b"()I".as_slice()))
        && vm.frame_pc(0) == Some(0)
        && matches!(vm.static_field(b"VALUE", STRING), Some(Value::Object(_)))
        && vm.static_field(b"initSawValue", b"I") == Some(Value::Int(42))
}

fn reach_initialized_constant(vm: &mut IntMachine) {
    for _ in 0..1_000 {
        if string_constant_value_initialized(vm) {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert!(string_constant_value_initialized(vm));
}

#[test]
fn string_constant_value_is_interned_before_clinit() {
    let mut vm = string_constant_value_machine();
    reach_initialized_constant(&mut vm);
    assert_eq!(vm.run(10_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn string_constant_value_checkpoint_worker() {
    let Some(mode) = std::env::var_os(STRING_CONSTANT_VALUE_TRANSFER) else {
        return;
    };
    let mode = mode.to_str().unwrap();
    let path = std::env::var_os("KILOX_STRING_CONSTANT_VALUE_IMAGE").unwrap();
    let mut vm = string_constant_value_machine();
    match mode {
        "produce" => {
            reach_initialized_constant(&mut vm);
            let image = vm.checkpoint().unwrap();
            std::fs::write(path, image).unwrap();
            assert_eq!(vm.run(10_000), Some(42));
        }
        "restore" => {
            let image = std::fs::read(path).unwrap();
            vm.restore_checkpoint(&image).unwrap();
            assert_eq!(vm.checkpoint().unwrap(), image);
            assert!(string_constant_value_initialized(&vm));
            assert_eq!(vm.run(10_000), Some(42));
        }
        other => panic!("unexpected transfer mode {other}"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn string_constant_value_is_interned_before_clinit_and_restores_after_process_exit() {
    let directory = std::env::temp_dir().join(format!(
        "kilox-string-constant-value-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let image = directory.join("state.bin");
    for mode in ["produce", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "string_constant_value_checkpoint_worker",
                "--nocapture",
            ])
            .env(STRING_CONSTANT_VALUE_TRANSFER, mode)
            .env("KILOX_STRING_CONSTANT_VALUE_IMAGE", &image)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_file(image).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn maximum_guest_method_table_restores_with_all_string_constructor_wrappers() {
    use kilox::execution::SchedulerTerminalOutcome;
    const LIMIT_JAR: &[u8] = include_bytes!("fixtures/string-method-limit-45_3.jar");
    const LIMIT_CLASS: &[u8] = b"StringMethodLimitProof";
    let archive = PackageArchive::open(LIMIT_JAR).unwrap();
    let bytes = archive
        .read("StringMethodLimitProof.class")
        .unwrap()
        .unwrap();
    assert_eq!(parse_class(&bytes).unwrap().methods.len(), 64);
    let create_core = || {
        IntMachine::new(
            IntProgram::prepare_class_bundle_from_jar(LIMIT_JAR, LIMIT_CLASS, b"root", b"()I")
                .unwrap(),
        )
    };
    let mut source = create_core();
    let owners: Vec<_> = (0..80)
        .map_while(|id| source.method_owner_name(id))
        .collect();
    assert_eq!(owners.len(), 76); // 64 guest + six bootstrap + six String wrappers.
    assert_eq!(
        owners
            .iter()
            .filter(|owner| **owner == b"java/lang/String")
            .count(),
        6
    );
    for _ in 0..1_000 {
        if source.frames().len() == 1
            && matches!(
                source.static_field(b"retained", STRING),
                Some(Value::Object(_))
            )
        {
            break;
        }
        assert!(matches!(
            source.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert!(matches!(
        source.static_field(b"retained", STRING),
        Some(Value::Object(_))
    ));
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = create_core();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source.fork_detached();
    assert_eq!(source.run(2_000), Some(42));
    assert_eq!(restored.run(2_000), Some(42));

    let create_session = || {
        HeadlessSession::new(
            LIMIT_JAR,
            &[
                (LIMIT_CLASS, b"root", b"()I"),
                (LIMIT_CLASS, b"part61", b"()I"),
            ],
            Surface::new(1, 1, 0).unwrap(),
        )
        .unwrap()
    };
    let mut source = create_session();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = create_session();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = create_session();
    assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    for id in [1, 2] {
        assert_eq!(
            restored.scheduler().thread_terminal_outcome(id),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

#[test]
fn string_graphs_keep_canonical_identity_after_continuing() {
    for phase in ["canonical", "collected"] {
        let (mut vm, canonical) = suspended_core(phase);
        finish_core(&mut vm, phase, canonical, |_| {});
        let (mut session, canonical) = suspended_session(phase);
        finish_session(&mut session, phase, canonical);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn string_checkpoint_process_probe() {
    let Ok(mode) = std::env::var("J2ME_STRING_PROCESS_MODE") else {
        return;
    };
    let engine = std::env::var("J2ME_STRING_PROCESS_ENGINE").unwrap();
    let phase = std::env::var("J2ME_STRING_PROCESS_PHASE").unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_STRING_PROCESS_IMAGE").unwrap());
    let mut core = None;
    let mut headless = None;
    let (image, canonical) = if mode == "produce" {
        let (image, canonical) = if engine == "core" {
            let (vm, id) = suspended_core(&phase);
            let image = vm.checkpoint().unwrap();
            core = Some(vm);
            (image, id)
        } else {
            let (vm, id) = suspended_session(&phase);
            let image = vm.checkpoint().unwrap();
            headless = Some(vm);
            (image, id)
        };
        std::fs::write(&path, &image).unwrap();
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        std::fs::write(path.with_extension("canonical"), canonical.to_string()).unwrap();
        (image, canonical)
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let image = std::fs::read(&path).unwrap();
        let canonical = std::fs::read_to_string(path.with_extension("canonical"))
            .unwrap()
            .parse()
            .unwrap();
        if engine == "core" {
            let mut vm = machine(entry(&phase));
            vm.restore_checkpoint(&image).unwrap();
            core = Some(vm);
        } else {
            let mut vm = session(&phase);
            vm.restore_checkpoint(&image).unwrap();
            headless = Some(vm);
        }
        (image, canonical)
    };
    let final_image = if let Some(mut vm) = core {
        assert_eq!(vm.checkpoint().unwrap(), image);
        let mut image = Vec::new();
        finish_core(&mut vm, &phase, canonical, |vm| {
            image = vm.checkpoint().unwrap()
        });
        image
    } else {
        let mut vm = headless.unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        finish_session(&mut vm, &phase, canonical);
        vm.checkpoint().unwrap()
    };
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
fn core_and_session_string_graphs_restore_in_different_processes() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-string-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    for engine in ["core", "session"] {
        for phase in ["canonical", "collected"] {
            let image = directory.join(format!("{engine}-{phase}"));
            for mode in ["produce", "restore"] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "string_checkpoint_process_probe", "--nocapture"])
                    .env("J2ME_STRING_PROCESS_MODE", mode)
                    .env("J2ME_STRING_PROCESS_ENGINE", engine)
                    .env("J2ME_STRING_PROCESS_PHASE", phase)
                    .env("J2ME_STRING_PROCESS_IMAGE", &image)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{engine} {phase} {mode}: {} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            for path in [
                image.with_extension("expected"),
                image.with_extension("pid"),
                image.with_extension("canonical"),
                image,
            ] {
                std::fs::remove_file(path).unwrap();
            }
        }
    }
    std::fs::remove_dir(directory).unwrap();
}

#[cfg(feature = "legacy-checkpoint")]
const CASE_TRANSFER: &str = "KILOX_STRING_CASE_CHECKPOINT";

fn case_machine() -> IntMachine {
    let bytes = include_bytes!("fixtures/compiled/StringCaseProof.class");
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            &[bytes],
            b"StringCaseProof",
            b"answer",
            b"()I",
        )
        .unwrap(),
    )
}

fn in_case_verification(vm: &IntMachine) -> bool {
    vm.frame_method_signature(1) == Some((b"verify".as_slice(), b"()I".as_slice()))
}

fn assert_case_fault(vm: &IntMachine) {
    assert!(in_case_verification(vm));
    let Some(Value::Object(fault)) = vm.static_field(b"fault", b"Ljava/lang/NullPointerException;")
    else {
        panic!("caught NullPointerException is missing");
    };
    assert_eq!(
        vm.exception_class_name(fault),
        Some("java.lang.NullPointerException")
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn case_restore_worker() {
    let Some(path) = std::env::var_os(CASE_TRANSFER) else {
        return;
    };
    let image = std::fs::read(path).unwrap();
    let mut vm = case_machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_case_fault(&vm);
    assert_eq!(vm.run(1_000), Some(42));
}

#[test]
fn case_conversion_and_comparison_preserve_cldc_units_and_resume_in_a_fresh_process() {
    let mut vm = case_machine();
    for _ in 0..1_000 {
        if in_case_verification(&vm) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_case_fault(&vm);
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    assert_eq!(vm.run(1_000), Some(42));

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kilox-case-{}-{nonce}", std::process::id()));
        std::fs::write(&path, image).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "case_restore_worker", "--nocapture"])
            .env(CASE_TRANSFER, &path)
            .output();
        std::fs::remove_file(path).unwrap();
        let child = child.unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
const BYTE_TRANSFER: &str = "KILOX_STRING_BYTES_CHECKPOINT";

fn byte_string_machine(entry: &[u8]) -> IntMachine {
    let bytes = include_bytes!("fixtures/compiled/StringBytesProof.class");
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], b"StringBytesProof", entry, b"()I")
            .unwrap(),
    )
}

fn assert_encoded_bytes(vm: &IntMachine) {
    let Some(Value::Object(output)) = vm.static_field(b"output", b"Ljava/lang/Object;") else {
        panic!("String.getBytes() result is missing");
    };
    assert_eq!(
        vm.byte_array(output),
        Some([0, -128, -1, 63, 63, 63].as_slice())
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn byte_string_restore_worker() {
    let Some(path) = std::env::var_os(BYTE_TRANSFER) else {
        return;
    };
    let image = std::fs::read(path).unwrap();
    let mut vm = byte_string_machine(b"encodeOnly");
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_encoded_bytes(&vm);
    assert_eq!(vm.run(1_000), Some(42));
}

#[test]
fn string_byte_conversion_and_unit_search_preserve_guest_values_across_restore() {
    let mut round_trip = byte_string_machine(b"answer");
    assert_eq!(
        round_trip.run(1_000),
        Some(42),
        "{:?}",
        round_trip.failure()
    );

    let mut encoder = byte_string_machine(b"encodeOnly");
    for _ in 0..30 {
        if matches!(
            encoder.static_field(b"output", b"Ljava/lang/Object;"),
            Some(Value::Object(_))
        ) {
            break;
        }
        assert!(matches!(encoder.step(), Step::Advanced { .. }));
    }
    assert_encoded_bytes(&encoder);
    #[cfg(feature = "legacy-checkpoint")]
    let image = encoder.checkpoint().unwrap();
    assert_eq!(encoder.run(1_000), Some(42));

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("kilox-string-bytes-{}-{nonce}", std::process::id()));
        std::fs::write(&path, image).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "byte_string_restore_worker", "--nocapture"])
            .env(BYTE_TRANSFER, &path)
            .output();
        std::fs::remove_file(path).unwrap();
        let child = child.unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}
