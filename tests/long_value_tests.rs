// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::fs::{self, File};
#[cfg(feature = "legacy-checkpoint")]
use std::io::Write;
#[cfg(feature = "legacy-checkpoint")]
use std::path::{Path, PathBuf};
#[cfg(feature = "legacy-checkpoint")]
use std::process::{Command, Output};
#[cfg(feature = "legacy-checkpoint")]
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::classfile::{parse_class, Constant};
#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::execution::{
    IntMachine, IntProgram, PrepareErrorKind, SchedulerMachine, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const LONG_PROOF: &[u8] = include_bytes!("fixtures/compiled/LongValueProof.class");
const LONG_SCHEDULER_PROOF: &[u8] = include_bytes!("fixtures/compiled/LongSchedulerProof.class");
const LONG_ROOTS: &[(&[u8], &[u8])] = &[
    (b"reader", b"()I"),
    (b"publisher", b"()I"),
    (b"busy", b"()I"),
];

#[cfg(feature = "legacy-checkpoint")]
struct TempDir(PathBuf);

#[cfg(feature = "legacy-checkpoint")]
impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kilox-w18-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).expect("create temporary directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "legacy-checkpoint")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn single(entry: &[u8]) -> IntMachine {
    let program = IntProgram::prepare_reference_program_from_bytes(LONG_PROOF, entry, b"()I")
        .expect("prepare original long fixture entry");
    IntMachine::new(program)
}

fn run_to_long_checkpoint(vm: &mut IntMachine) {
    for _ in 0..256 {
        if vm.frames().len() == 2
            && vm.frames()[0]
                .operand_stack()
                .contains(&Value::Long(0x1122_3344_5566_7788))
            && vm.frames()[1].locals().get(2) == Some(&Some(Value::Long(7)))
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("checkpoint root did not reach a suspended long-return call");
}

fn int_continuation(vm: &mut IntMachine) -> Vec<(usize, usize, Step)> {
    let mut trace = Vec::new();
    for _ in 0..10_000 {
        let frame = vm.frames().last().expect("live method frame");
        let method = frame.method_id();
        let pc = vm.pc();
        let step = vm.step();
        match step {
            Step::GarbageCollected { .. } => continue,
            Step::Advanced { .. } => trace.push((method, pc, step)),
            Step::Returned(_) => {
                trace.push((method, pc, step));
                return trace;
            }
            other => panic!("long continuation stopped unexpectedly: {other:?}"),
        }
    }
    panic!("long continuation exceeded its bounded instruction window");
}

#[test]
fn signed_long_arithmetic_mixed_calls_and_narrowing_execute() {
    let mut vm = single(b"arithmetic");
    assert_eq!(vm.run(10_000), Some(42));

    let class = kilox::classfile::parse_class(LONG_PROOF).unwrap();
    let drop_long = class.methods[method_index(&class, b"dropLong")]
        .code
        .as_ref()
        .unwrap();
    let assigned = class.methods[method_index(&class, b"assigned")]
        .code
        .as_ref()
        .unwrap();
    assert!(drop_long.instructions.contains(&0x58), "fixture emits pop2");
    assert!(assigned.instructions.contains(&0x5c), "fixture emits dup2");
    assert!(matches!(
        IntProgram::prepare(&class, b"arithmetic"),
        Err(error) if error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x14)
            || error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x09)
    ));
    assert!(matches!(
        IntProgram::prepare_with_calls(&class, b"arithmetic", b"()I"),
        Err(error) if error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x14)
            || error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x09)
    ));
}

#[test]
fn long_constant_kind_index_and_word_stack_limit_are_checked() {
    let mut wrong_kind = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&wrong_kind, b"arithmetic");
    let code = wrong_kind.methods[arithmetic].code.as_ref().unwrap();
    assert_eq!(
        code.instructions[0], 0x14,
        "first arithmetic instruction is ldc2_w"
    );
    let constant_index = u16::from_be_bytes([code.instructions[1], code.instructions[2]]);
    wrong_kind.constant_pool[constant_index as usize] = Constant::Integer(7);
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_kind, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );

    let mut wrong_index = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&wrong_index, b"arithmetic");
    let mut instructions = wrong_index.methods[arithmetic]
        .code
        .as_ref()
        .unwrap()
        .instructions
        .to_vec();
    assert_eq!(instructions[0], 0x14);
    instructions[1..3].copy_from_slice(&u16::MAX.to_be_bytes());
    wrong_index.methods[arithmetic]
        .code
        .as_mut()
        .unwrap()
        .instructions = &instructions;
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_index, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );

    let mut short_stack = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&short_stack, b"arithmetic");
    let code = short_stack.methods[arithmetic].code.as_mut().unwrap();
    code.max_stack -= 1;
    assert_eq!(
        IntProgram::prepare_reference_program(&short_stack, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackOverflow,
        "a long pair consumes two max_stack words"
    );
}

fn method_index(class: &kilox::classfile::ClassFile<'_>, name: &[u8]) -> usize {
    class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(name))
        .expect("fixture method")
}

#[test]
fn long_locals_fields_and_suspended_caller_prefix_survive_checkpoint() {
    let mut source = single(b"checkpointRoot");
    run_to_long_checkpoint(&mut source);
    assert_eq!(
        source.frames()[0].operand_stack(),
        &[Value::Long(0x1122_3344_5566_7788)]
    );
    assert!(source.frames()[1].locals().contains(&Some(Value::Long(7))));
    assert_eq!(
        source.static_field(b"staticValue", b"J"),
        Some(Value::Long(7))
    );
    let Value::Object(shared) = source
        .static_field(b"shared", b"LLongValueProof;")
        .expect("saved shared object")
    else {
        panic!("shared field did not retain an object")
    };
    assert_eq!(
        source.instance_field(shared, b"payload", b"J"),
        Some(Value::Long(0x1122_3344_5566_7788))
    );

    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source
            .checkpoint()
            .expect("encode long stack, locals and fields");
        let mut restored = single(b"checkpointRoot");
        restored
            .restore_checkpoint(&image)
            .expect("restore long values with matching v7 semantics");
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source.fork_detached();
    let source_trace = int_continuation(&mut source);
    let restored_trace = int_continuation(&mut restored);
    assert_eq!(restored_trace, source_trace);
    assert_eq!(source.result(), Some(0x5566_778f));
    assert_eq!(restored.result(), source.result());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_rejects_long_in_upper_local_slot_without_mutation() {
    let mut source = single(b"checkpointRoot");
    run_to_long_checkpoint(&mut source);
    let image = source.checkpoint().unwrap();
    let start = singleton_local_offset(&image, 1, 2);
    assert_eq!(image[start], 4, "category-2 long value tag");
    assert_eq!(image[start + 9], 0, "reserved upper slot is empty");

    let mut invalid = image.clone();
    let long_bytes = image[start + 1..start + 9].to_vec();
    invalid[start] = 0;
    invalid[start + 1] = 4;
    invalid[start + 2..start + 10].copy_from_slice(&long_bytes);
    rechecksum(&mut invalid);

    let mut target = single(b"checkpointRoot");
    run_to_long_checkpoint(&mut target);
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.restore_checkpoint(&invalid),
        Err(CheckpointError::InvalidFrame)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    assert_eq!(int_continuation(&mut target), int_continuation(&mut source));
    assert_eq!(target.result(), Some(0x5566_778f));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_rejects_long_stack_word_overflow_without_mutation() {
    let mut source = single(b"checkpointRoot");
    run_to_long_checkpoint(&mut source);
    let mut invalid = source.checkpoint().unwrap();
    let count_offset = singleton_stack_count_offset(&invalid, 0);
    assert_eq!(read_u16(&invalid, count_offset), 1);
    let after_saved_long = count_offset + 2 + 9;
    invalid[count_offset..count_offset + 2].copy_from_slice(&3u16.to_be_bytes());
    let mut extra_values = Vec::new();
    for _ in 0..2 {
        extra_values.push(4);
        extra_values.extend_from_slice(&0i64.to_be_bytes());
    }
    invalid.splice(after_saved_long..after_saved_long, extra_values);
    rechecksum(&mut invalid);

    let mut target = single(b"checkpointRoot");
    run_to_long_checkpoint(&mut target);
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.restore_checkpoint(&invalid),
        Err(CheckpointError::InvalidFrame)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    assert_eq!(int_continuation(&mut target), int_continuation(&mut source));
    assert_eq!(target.result(), Some(0x5566_778f));
}

#[test]
fn scheduler_long_values_continue_with_saved_high_bits() {
    let mut vm = new_long_scheduler();
    wait_for_long_scheduler_witness(&mut vm);
    let report = finish_scheduler(&mut vm);
    assert!(report.contains("thread1=returned:"));
    assert!(report.contains("publicationValue=1234605616436508552\n"));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn scheduler_long_checkpoint_continues_after_process_exit_and_uses_saved_high_bits() {
    let directory = TempDir::new();
    let image_path = directory.path().join("long-scheduler.bin");
    let alternate_path = directory.path().join("long-scheduler-altered.bin");
    let report_a = directory.path().join("a.txt");
    let report_b = directory.path().join("b.txt");
    let report_c = directory.path().join("c.txt");

    let a = run_scheduler_worker("A", &image_path, &report_a);
    assert_success(&a, "long scheduler producer A");
    let baseline = fs::read(&report_a).expect("A report after process exit");
    let saved_image = fs::read(&image_path).expect("closed A checkpoint after process exit");
    let mut too_wide = saved_image.clone();
    let stack_count_offset = scheduler_stack_count_offset(&too_wide, 2);
    assert_eq!(read_u16(&too_wide, stack_count_offset), 0);
    too_wide[stack_count_offset..stack_count_offset + 2].copy_from_slice(&33u16.to_be_bytes());
    let mut long_stack = Vec::new();
    for _ in 0..33 {
        long_stack.push(4);
        long_stack.extend_from_slice(&0i64.to_be_bytes());
    }
    too_wide.splice(stack_count_offset + 2..stack_count_offset + 2, long_stack);
    rechecksum(&mut too_wide);
    let mut target = new_long_scheduler();
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.restore_checkpoint(&too_wide),
        Err(CheckpointError::InvalidFrame)
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let mut alternate = saved_image;
    alter_saved_long(&mut alternate, 0x7766_3344_5566_7788);
    fs::write(&alternate_path, alternate).expect("write checksummed alternate state");

    let b = run_scheduler_worker("B", &image_path, &report_b);
    assert_success(&b, "long scheduler restorer B");
    assert_eq!(fs::read(&report_b).unwrap(), baseline);

    let c = run_scheduler_worker("C", &alternate_path, &report_c);
    assert_success(&c, "altered long scheduler restorer C");
    let changed = fs::read_to_string(&report_c).unwrap();
    assert!(changed.contains("thread1=returned:99\n"));
    assert!(changed.contains("publicationValue=8603620506721482632\n"));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn long_scheduler_process_worker() {
    let Ok(role) = std::env::var("KILOX_W18_ROLE") else {
        return;
    };
    let image_path = PathBuf::from(std::env::var_os("KILOX_W18_IMAGE").unwrap());
    let report_path = PathBuf::from(std::env::var_os("KILOX_W18_REPORT").unwrap());

    let mut vm = new_long_scheduler();
    match role.as_str() {
        "A" => {
            wait_for_long_scheduler_witness(&mut vm);
            let image = vm.checkpoint().expect("encode v7 scheduler long state");
            let mut file = File::create(&image_path).unwrap();
            file.write_all(&image).unwrap();
            file.sync_all().unwrap();
            drop(file);
        }
        "B" | "C" => {
            vm.restore_checkpoint(&fs::read(&image_path).unwrap())
                .expect("restore saved long scheduler state");
        }
        _ => panic!("unknown worker role"),
    }
    let report = finish_scheduler(&mut vm);
    fs::write(report_path, report).unwrap();
}

fn wait_for_long_scheduler_witness(vm: &mut SchedulerMachine) {
    for _ in 0..1_000 {
        if vm.selected_thread_id() == Some(2)
            && (1..32).contains(&vm.remaining_quantum())
            && vm.thread_terminal_outcome(1).is_none()
            && vm.static_field(b"publicationReady", b"I") == Some(Value::Int(1))
            && vm.static_field(b"publicationValue", b"J")
                == Some(Value::Long(0x1122_3344_5566_7788))
            && vm
                .thread_frames(2)
                .unwrap()
                .iter()
                .flat_map(|frame| frame.locals())
                .any(|value| *value == Some(Value::Long(0x1122_3344_5566_7788)))
        {
            return;
        }
        assert!(matches!(vm.step(), SchedulerStep::Advanced { .. }));
    }
    panic!("scheduler did not reach the selected long-publisher witness");
}

fn finish_scheduler(vm: &mut SchedulerMachine) -> String {
    use std::fmt::Write as _;
    let mut report = String::new();
    for _ in 0..10_000 {
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            } => writeln!(report, "step={thread_id},{method_id},{pc},advanced").unwrap(),
            SchedulerStep::Returned {
                thread_id,
                method_id,
                pc,
                value,
            } => writeln!(report, "step={thread_id},{method_id},{pc},returned:{value}").unwrap(),
            SchedulerStep::ReturnedVoid { .. } => panic!("long-value root returned void"),
            SchedulerStep::Uncaught {
                thread_id,
                method_id,
                pc,
                object,
            } => writeln!(
                report,
                "step={thread_id},{method_id},{pc},uncaught:{}",
                object.logical_id()
            )
            .unwrap(),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("long scheduler fixture blocked unexpectedly")
            }
            SchedulerStep::Complete => break,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("long scheduler continuation failed: {failure:?}")
            }
        }
    }
    for thread_id in 1..=3 {
        match vm.thread_terminal_outcome(thread_id).unwrap() {
            SchedulerTerminalOutcome::Returned(value) => {
                writeln!(report, "thread{thread_id}=returned:{value}").unwrap()
            }
            SchedulerTerminalOutcome::Uncaught(object) => {
                writeln!(report, "thread{thread_id}=uncaught:{}", object.logical_id()).unwrap()
            }
            SchedulerTerminalOutcome::ReturnedVoid => panic!("long-value root returned void"),
            SchedulerTerminalOutcome::HostTerminated(_) => {
                panic!("raw scheduler root received a host outcome")
            }
        }
    }
    writeln!(
        report,
        "publicationValue={}",
        match vm.static_field(b"publicationValue", b"J").unwrap() {
            Value::Long(value) => value,
            other => panic!("publication long field has wrong type: {other:?}"),
        }
    )
    .unwrap();
    report
}

#[cfg(feature = "legacy-checkpoint")]
fn run_scheduler_worker(role: &str, image: &Path, report: &Path) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "long_scheduler_process_worker", "--nocapture"])
        .env("KILOX_W18_ROLE", role)
        .env("KILOX_W18_IMAGE", image)
        .env("KILOX_W18_REPORT", report)
        .output()
        .expect("start independent scheduler worker process")
}

#[cfg(feature = "legacy-checkpoint")]
fn assert_success(output: &Output, worker: &str) {
    assert!(
        output.status.success(),
        "{worker} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn scheduler_static_offsets(image: &[u8]) -> Vec<usize> {
    assert_eq!(image.get(8..10), Some(&7u16.to_be_bytes()[..]));
    let mut offset = 20usize;
    offset = skip_program_identity(image, offset);
    offset += 8 + 1 + 8;
    let ready_count = read_u16(image, offset);
    offset += 2 + ready_count * 8;
    let static_count = read_u16(image, offset);
    offset += 2;
    let mut values = Vec::new();
    for _ in 0..static_count {
        values.push(offset);
        offset = skip_value(image, offset);
    }
    values
}

fn new_long_scheduler() -> SchedulerMachine {
    let program =
        IntProgram::prepare_scheduler_program_from_bytes(LONG_SCHEDULER_PROOF, LONG_ROOTS)
            .expect("prepare original long scheduler roots");
    SchedulerMachine::new(program).unwrap()
}

#[cfg(feature = "legacy-checkpoint")]
fn scheduler_stack_count_offset(image: &[u8], wanted_thread_id: u64) -> usize {
    assert_eq!(image.get(8..10), Some(&7u16.to_be_bytes()[..]));
    let mut offset = 20usize;
    offset = skip_program_identity(image, offset);
    offset += 8 + 1 + 8;
    let ready_count = read_u16(image, offset);
    offset += 2 + ready_count * 8;
    let static_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..static_count {
        offset = skip_value(image, offset);
    }
    assert_eq!(
        read_u16(image, offset),
        0,
        "long scheduler proof allocates no objects"
    );
    offset += 2;
    let monitor_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..monitor_count {
        offset += 2 + 8 + 4;
        let entry_count = read_u16(image, offset);
        offset += 2 + entry_count * 8;
    }
    let context_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..context_count {
        let thread_id = u64::from_be_bytes(image[offset..offset + 8].try_into().unwrap());
        offset += 8 + 2;
        match image[offset] {
            0 => offset += 1,
            1 => offset += 1 + 4,
            2 => offset += 1 + 2,
            _ => panic!("unknown terminal encoding"),
        }
        match image[offset] {
            0 => offset += 1,
            1 => offset += 3,
            _ => panic!("unknown blocked-cause encoding"),
        }
        let frame_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..frame_count {
            offset += 2 + 2;
            if image[offset] == 1 {
                offset += 1 + 2;
            } else {
                offset += 1;
            }
            if image[offset] == 1 {
                offset += 1 + 2;
            } else {
                offset += 1;
            }
            let local_count = read_u16(image, offset);
            offset += 2;
            for _ in 0..local_count {
                offset = skip_value(image, offset);
            }
            if thread_id == wanted_thread_id {
                return offset;
            }
            let stack_count = read_u16(image, offset);
            offset += 2;
            for _ in 0..stack_count {
                offset = skip_value(image, offset);
            }
        }
    }
    panic!("requested live scheduler thread exists")
}

#[cfg(feature = "legacy-checkpoint")]
fn alter_saved_long(image: &mut [u8], value: i64) {
    let offsets = scheduler_static_offsets(image);
    assert_eq!(offsets.len(), 2);
    let saved = offsets[1];
    assert_eq!(image[saved], 4, "long field value tag");
    assert_eq!(
        i64::from_be_bytes(image[saved + 1..saved + 9].try_into().unwrap()),
        0x1122_3344_5566_7788
    );
    assert_eq!(value as u32, 0x5566_7788);
    image[saved + 1..saved + 9].copy_from_slice(&value.to_be_bytes());
    rechecksum(image);
}

#[cfg(feature = "legacy-checkpoint")]
fn singleton_local_offset(image: &[u8], frame_index: usize, local_index: usize) -> usize {
    assert_eq!(image.get(8..10), Some(&7u16.to_be_bytes()[..]));
    let mut offset = 20usize;
    offset = skip_program_identity(image, offset);
    let pending = image[offset];
    offset += 1 + 8;
    if pending == 1 {
        offset += 1 + 8 + 4 + 2;
    }
    let static_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..static_count {
        offset = skip_value(image, offset);
    }
    let object_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..object_count {
        offset += 2 + 2 + 1;
        let field_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..field_count {
            offset = skip_value(image, offset);
        }
        offset = skip_trace(image, offset);
    }
    let frame_count = read_u16(image, offset);
    offset += 2;
    assert!(frame_index < frame_count);
    for index in 0..frame_count {
        offset += 2 + 2;
        if image[offset] == 1 {
            offset += 1 + 2;
        } else {
            offset += 1;
        }
        if image[offset] == 1 {
            offset += 1 + 2;
        } else {
            offset += 1;
        }
        let local_count = read_u16(image, offset);
        offset += 2;
        if index == frame_index {
            assert!(local_index < local_count);
            for _ in 0..local_index {
                offset = skip_value(image, offset);
            }
            return offset;
        }
        for _ in 0..local_count {
            offset = skip_value(image, offset);
        }
        let stack_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..stack_count {
            offset = skip_value(image, offset);
        }
    }
    unreachable!()
}

#[cfg(feature = "legacy-checkpoint")]
fn singleton_stack_count_offset(image: &[u8], wanted_frame: usize) -> usize {
    assert_eq!(image.get(8..10), Some(&7u16.to_be_bytes()[..]));
    let mut offset = 20usize;
    offset = skip_program_identity(image, offset);
    let pending = image[offset];
    offset += 1 + 8;
    if pending == 1 {
        offset += 1 + 8 + 4 + 2;
    }
    let static_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..static_count {
        offset = skip_value(image, offset);
    }
    let object_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..object_count {
        offset += 2 + 2 + 1;
        let field_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..field_count {
            offset = skip_value(image, offset);
        }
        offset = skip_trace(image, offset);
    }
    let frame_count = read_u16(image, offset);
    offset += 2;
    assert!(wanted_frame < frame_count);
    for frame_index in 0..frame_count {
        offset += 2 + 2;
        if image[offset] == 1 {
            offset += 1 + 2;
        } else {
            offset += 1;
        }
        if image[offset] == 1 {
            offset += 1 + 2;
        } else {
            offset += 1;
        }
        let local_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..local_count {
            offset = skip_value(image, offset);
        }
        if frame_index == wanted_frame {
            return offset;
        }
        let stack_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..stack_count {
            offset = skip_value(image, offset);
        }
    }
    unreachable!()
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u16(bytes: &[u8], offset: usize) -> usize {
    u16::from_be_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_program_identity(bytes: &[u8], mut offset: usize) -> usize {
    offset += 1;
    let roots = read_u16(bytes, offset);
    offset += 2;
    for _ in 0..roots {
        for _ in 0..3 {
            let length = read_u16(bytes, offset);
            offset += 2 + length;
        }
    }
    let classes = read_u16(bytes, offset);
    offset += 2;
    for _ in 0..classes {
        let length = read_u32(bytes, offset);
        offset += 4 + length;
    }
    offset
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_value(bytes: &[u8], offset: usize) -> usize {
    offset
        + match bytes[offset] {
            0 | 2 => 1,
            1 => 5,
            3 => 3,
            4 => 9,
            _ => panic!("unknown v7 value tag"),
        }
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_trace(bytes: &[u8], offset: usize) -> usize {
    match bytes[offset] {
        0 => offset + 1,
        1 => offset + 3 + read_u16(bytes, offset + 1) * 4,
        _ => panic!("unknown throwable trace tag"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let payload_len = (image.len() - 20) as u32;
    image[12..16].copy_from_slice(&payload_len.to_be_bytes());
    let checksum = test_crc32(&image[..16], &image[20..]);
    image[16..20].copy_from_slice(&checksum.to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
fn test_crc32(first: &[u8], second: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in first.iter().chain(second) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
