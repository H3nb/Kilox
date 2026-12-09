// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{
        CallbackEntry, IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, Step, Value,
    },
    session::HeadlessSession,
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/guest-strings-45_3.jar");
const CLASS: &[u8] = b"StringGuestProof";
const STRING: &[u8] = b"Ljava/lang/String;";
const STRING_CONSTANT_VALUE_PRODUCER: &[u8] =
    include_bytes!("../fixtures/compiled/StringConstantValueProducer.class");
const STRING_CONSTANT_VALUE_READER: &[u8] =
    include_bytes!("../fixtures/compiled/StringConstantValueReader.class");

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
fn literal_intern_identity_survives_a_detached_fork_before_first_literal_load() {
    let mut source = suspended();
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
        let mut restored = {
            let (mut vm, replayed) = suspended_session(phase);
            assert_eq!(replayed, canonical);
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(restored.drive(100, 10_000), Ok(SchedulerRunStop::Paused));
        restored.resume();
        finish_session(&mut source, phase, canonical);
        finish_session(&mut restored, phase, canonical);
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

#[test]
fn caught_constructor_failures_are_collected_in_core_and_session() {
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
    let mut caught_restore = pending();
    assert_eq!(caught_restore.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(source.run(10_000), SchedulerRunStop::Complete);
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

#[test]
fn maximum_guest_method_table_runs_with_all_string_constructor_wrappers() {
    use kilox::execution::SchedulerTerminalOutcome;
    const LIMIT_JAR: &[u8] = include_bytes!("../fixtures/string-method-limit-45_3.jar");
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
    let mut restored = create_session();
    assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    for id in [1, 2] {
        assert_eq!(
            restored.scheduler().thread_terminal_outcome(id),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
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

fn case_machine() -> IntMachine {
    let bytes = include_bytes!("../fixtures/compiled/StringCaseProof.class");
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

#[test]
fn case_conversion_and_comparison_preserve_cldc_units_and_faults() {
    let mut vm = case_machine();
    for _ in 0..1_000 {
        if in_case_verification(&vm) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_case_fault(&vm);
    assert_eq!(vm.run(1_000), Some(42));
}

fn byte_string_machine(entry: &[u8]) -> IntMachine {
    let bytes = include_bytes!("../fixtures/compiled/StringBytesProof.class");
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

#[test]
fn string_byte_conversion_and_unit_search_preserve_guest_values() {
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
    assert_eq!(encoder.run(1_000), Some(42));
}
