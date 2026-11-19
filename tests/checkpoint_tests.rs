// SPDX-License-Identifier: GPL-3.0-only
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::classfile::parse_class;
use kilox::execution::{
    CheckpointError, IntMachine, IntProgram, ReferenceProgramError, Step, Value,
};

const GUEST_STATE_GRAPH: &[u8] = include_bytes!("fixtures/compiled/GuestStateGraph.class");
const CHECKPOINT_STATE: &[u8] = include_bytes!("fixtures/compiled/CheckpointState.class");
const FINISH_DESCRIPTOR: &[u8] = b"(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kilox-w14-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).expect("create unique test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn prepare_guest() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(GUEST_STATE_GRAPH, b"evaluate", b"()I")
            .expect("prepare original fixture from exact class bytes"),
    )
}

fn stop_before_finish_field_read(machine: &mut IntMachine) {
    for _ in 0..10_000 {
        let Some(depth) = machine.frames().len().checked_sub(1) else {
            panic!("fixture returned before finish");
        };
        let at_finish = machine.frame_method_signature(depth)
            == Some((b"finish".as_slice(), FINISH_DESCRIPTOR))
            && machine.frame_pc(depth) == Some(0);
        if at_finish {
            assert!(matches!(machine.step(), Step::Advanced { next_pc: 1 }));
            assert_eq!(machine.operand_stack().len(), 1);
            return;
        }
        let step = machine.step();
        assert!(
            matches!(step, Step::Advanced { .. }),
            "unexpected step {step:?} at {:?} pc {:?}",
            machine.frame_method_signature(machine.frames().len() - 1),
            machine.frame_pc(machine.frames().len() - 1),
        );
    }
    panic!("fixture did not reach its selected safe point");
}

fn run_worker(role: &str, image_path: &Path, report_path: &Path) -> Output {
    Command::new(std::env::current_exe().expect("test executable path"))
        .arg("--exact")
        .arg("checkpoint_process_worker")
        .arg("--nocapture")
        .env("KILOX_W14_ROLE", role)
        .env("KILOX_W14_IMAGE", image_path)
        .env("KILOX_W14_REPORT", report_path)
        .output()
        .expect("launch independent worker process")
}

fn assert_success(output: &Output, worker: &str) {
    assert!(
        output.status.success(),
        "{worker} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn checkpoint_cross_process_continuation_and_altered_heap_witness() {
    let directory = TempDir::new();
    let image_path = directory.path().join("state.bin");
    let alternate_path = directory.path().join("alternate.bin");
    let report_a = directory.path().join("a.txt");
    let report_b = directory.path().join("b.txt");
    let report_c = directory.path().join("c.txt");

    let a = run_worker("A", &image_path, &report_a);
    assert_success(&a, "producer A");
    let baseline = fs::read(&report_a).expect("A report after A exited");
    let mut alternate = fs::read(&image_path).expect("closed A checkpoint after A exited");
    alter_child_payload_and_rechecksum(&mut alternate, 14);
    fs::write(&alternate_path, alternate).expect("write valid altered-state image");

    // A's successful wait above is the process-separation barrier. The
    // supervisor has no IntMachine and launches B only after A has exited.
    let b = run_worker("B", &image_path, &report_b);
    assert_success(&b, "restorer B");
    let restored = fs::read(&report_b).expect("B report after B exited");
    assert_eq!(restored, baseline, "B must reproduce A's full continuation");

    let c = run_worker("C", &alternate_path, &report_c);
    assert_success(&c, "alternate-state restorer C");
    let alternate_report = fs::read_to_string(&report_c).expect("C report after C exited");
    assert!(alternate_report.contains("result=15\n"));
    assert!(alternate_report.contains("child_payload=14\n"));
}

#[test]
fn checkpoint_process_worker() {
    let Ok(role) = std::env::var("KILOX_W14_ROLE") else {
        return;
    };
    let image_path = PathBuf::from(std::env::var_os("KILOX_W14_IMAGE").unwrap());
    let report_path = PathBuf::from(std::env::var_os("KILOX_W14_REPORT").unwrap());
    match role.as_str() {
        "A" => {
            let mut machine = prepare_guest();
            stop_before_finish_field_read(&mut machine);
            let (_, child, _) = finish_arguments(&machine);
            assert_eq!(
                machine.instance_field(child, b"next", b"LGuestStateGraph;"),
                Some(Value::Null)
            );
            let image = machine.checkpoint().expect("encode running safe point");
            let mut file = File::create(&image_path).expect("create checkpoint file");
            file.write_all(&image).expect("write complete checkpoint");
            file.sync_all().expect("flush checkpoint before close");
            drop(file);
            let report = continue_and_report(&mut machine, Some(0));
            fs::write(report_path, report).expect("write producer report");
        }
        "B" => {
            let mut machine = prepare_guest();
            machine
                .restore_checkpoint(&fs::read(image_path).expect("read A image"))
                .expect("restore exact A state in fresh process");
            let (_, child, _) = finish_arguments(&machine);
            assert_eq!(
                machine.instance_field(child, b"next", b"LGuestStateGraph;"),
                Some(Value::Null)
            );
            let report = continue_and_report(&mut machine, Some(0));
            fs::write(report_path, report).expect("write restorer report");
        }
        "C" => {
            let mut machine = prepare_guest();
            machine
                .restore_checkpoint(&fs::read(image_path).expect("read alternate image"))
                .expect("restore altered valid state in fresh process");
            let (_, child, _) = finish_arguments(&machine);
            assert_eq!(
                machine.instance_field(child, b"next", b"LGuestStateGraph;"),
                Some(Value::Null)
            );
            let report = continue_and_report(&mut machine, Some(15));
            fs::write(report_path, report).expect("write altered-state report");
        }
        other => panic!("unknown worker role {other}"),
    }
}

fn continue_and_report(machine: &mut IntMachine, expected: Option<i32>) -> String {
    let (parent, child, alias) = finish_arguments(machine);
    assert_eq!(machine.operand_stack(), &[Value::Object(parent)]);
    let mut trace = String::new();
    let mut completed_result = None;
    for _ in 0..65_536 {
        let depth_before = machine.frames().len();
        let top = depth_before.checked_sub(1).expect("running frame");
        let (name, descriptor) = machine.frame_method_signature(top).expect("top method");
        let name = std::str::from_utf8(name)
            .expect("ASCII method name")
            .to_owned();
        let descriptor = std::str::from_utf8(descriptor)
            .expect("ASCII method descriptor")
            .to_owned();
        let pre_pc = machine.frame_pc(top).expect("next instruction PC");
        let step = machine.step();
        let step_name = match step {
            Step::GarbageCollected { .. } => continue,
            Step::Advanced { .. } => "advanced".to_owned(),
            Step::MonitorBlocked(_)
            | Step::TimerBlocked { .. }
            | Step::ClassInitializationBlocked(_) => {
                panic!("singleton executor blocked")
            }
            Step::HostRequested(request) => {
                panic!("unexpected host request {:?}", request.operation)
            }
            Step::AwaitingHost => panic!("unexpected pending host call"),
            Step::HostPrecondition(reason) => panic!("unexpected host precondition {reason:?}"),
            Step::HostTerminated(reason) | Step::AlreadyHostTerminated(reason) => {
                panic!("unexpected terminal host outcome {reason:?}")
            }
            Step::Returned(value) => format!("returned:{value}"),
            Step::AlreadyReturned(value) => format!("already-returned:{value}"),
            Step::Failed(error) => panic!("unexpected host execution failure {error:?}"),
            Step::AlreadyFailed(error) => panic!("unexpected terminal host failure {error:?}"),
            Step::Uncaught(id) => panic!("unexpected uncaught Throwable {}", id.logical_id()),
            Step::AlreadyUncaught(id) => {
                panic!("unexpected repeated uncaught Throwable {}", id.logical_id())
            }
        };
        let depth_after = machine.frames().len();
        let (next_name, next_descriptor, next_pc) = if depth_after == 0 {
            ("-", "-", "-".to_owned())
        } else {
            let next_top = depth_after - 1;
            let (next_name, next_descriptor) = machine
                .frame_method_signature(next_top)
                .expect("next method");
            (
                std::str::from_utf8(next_name).expect("ASCII method name"),
                std::str::from_utf8(next_descriptor).expect("ASCII descriptor"),
                machine.frame_pc(next_top).expect("next PC").to_string(),
            )
        };
        use std::fmt::Write as _;
        writeln!(
            trace,
            "{name}{descriptor}|{pre_pc}|{depth_before}|{step_name}|{next_name}{next_descriptor}|{next_pc}|{depth_after}"
        )
        .unwrap();
        if let Some(result) = machine.result() {
            completed_result = Some(result);
            break;
        }
        assert!(depth_after > 0, "machine stopped without a result");
    }
    let result = completed_result.expect("guest completed within the bounded trace budget");
    if let Some(expected) = expected {
        assert_eq!(result, expected);
    }
    let Value::Object(root) = machine
        .static_field(b"root", b"LGuestStateGraph;")
        .expect("root static")
    else {
        panic!("root is not a guest object")
    };
    let Value::Int(calls) = machine
        .static_field(b"constructorCalls", b"I")
        .expect("constructor count")
    else {
        panic!("constructor count is not int")
    };
    let Value::Object(next) = machine
        .instance_field(parent, b"next", b"LGuestStateGraph;")
        .expect("parent edge")
    else {
        panic!("parent edge is not child")
    };
    let Value::Int(parent_payload) = machine
        .instance_field(parent, b"payload", b"I")
        .expect("parent payload")
    else {
        panic!("parent payload is not int")
    };
    let Value::Int(child_payload) = machine
        .instance_field(child, b"payload", b"I")
        .expect("child payload")
    else {
        panic!("child payload is not int")
    };
    assert_eq!(
        machine.instance_field(child, b"next", b"LGuestStateGraph;"),
        Some(Value::Null)
    );
    assert_eq!(alias, child);
    let mut report = String::new();
    use std::fmt::Write as _;
    write!(
        report,
        "trace:\n{trace}result={result}\nroot={}\nconstructor_calls={calls}\nparent={}\nchild={}\nalias={}\nparent_next={}\nchild_next=null\nparent_payload={parent_payload}\nchild_payload={child_payload}\nobject_count={}\n",
        root.logical_id(),
        parent.logical_id(),
        child.logical_id(),
        alias.logical_id(),
        next.logical_id(),
        machine.object_count(),
    )
    .unwrap();
    report
}

fn finish_arguments(
    machine: &IntMachine,
) -> (
    kilox::execution::ObjectId,
    kilox::execution::ObjectId,
    kilox::execution::ObjectId,
) {
    let top = machine.frames().last().expect("safe point frame");
    assert_eq!(
        machine.frame_method_signature(machine.frames().len() - 1),
        Some((b"finish".as_slice(), FINISH_DESCRIPTOR))
    );
    let values = &top.locals()[..3];
    let Value::Object(parent) = values[0].expect("parent local") else {
        panic!("parent ref")
    };
    let Value::Object(child) = values[1].expect("child local") else {
        panic!("child ref")
    };
    let Value::Object(alias) = values[2].expect("alias local") else {
        panic!("alias ref")
    };
    (parent, child, alias)
}

fn alter_child_payload_and_rechecksum(image: &mut [u8], payload: i32) {
    let offset = object_field_value_offset(image, 2, 1);
    assert_eq!(image[offset], 1, "payload uses int value tag");
    image[offset + 1..offset + 5].copy_from_slice(&payload.to_be_bytes());
    write_checksum(image);
}

fn object_field_value_offset(image: &[u8], wanted_id: u16, wanted_field: usize) -> usize {
    let mut cursor = 20;
    skip_identity(image, &mut cursor);
    cursor += 1 + 8; // outcome tag and next request sequence.
    let static_count = read_u16(image, &mut cursor) as usize;
    for _ in 0..static_count {
        skip_value(image, &mut cursor);
    }
    let object_count = read_u16(image, &mut cursor);
    for _ in 0..object_count {
        let id = read_u16(image, &mut cursor);
        cursor += 3; // class ID and constructor-completion flag.
        let field_count = read_u16(image, &mut cursor) as usize;
        for field_index in 0..field_count {
            let value_offset = cursor;
            skip_value(image, &mut cursor);
            if id == wanted_id && field_index == wanted_field {
                return value_offset;
            }
        }
        match image[cursor] {
            0 => cursor += 1,
            1 => {
                cursor += 1;
                let trace_len = read_u16(image, &mut cursor) as usize;
                cursor += trace_len * 4;
            }
            _ => panic!("known throwable trace tag"),
        }
    }
    panic!("requested field is present in image")
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> u16 {
    let value = u16::from_be_bytes(bytes[*cursor..*cursor + 2].try_into().unwrap());
    *cursor += 2;
    value
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> u32 {
    let value = u32::from_be_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
    *cursor += 4;
    value
}

fn skip_value(bytes: &[u8], cursor: &mut usize) {
    let tag = bytes[*cursor];
    *cursor += 1;
    *cursor += match tag {
        0 | 2 => 0,
        1 => 4,
        3 => 2,
        4 => 8,
        _ => panic!("known value tag"),
    };
}

fn write_checksum(image: &mut [u8]) {
    let checksum = crc32_parts(&image[..16], &image[20..]);
    image[16..20].copy_from_slice(&checksum.to_be_bytes());
}

fn crc32_parts(first: &[u8], second: &[u8]) -> u32 {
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

#[test]
fn restore_rejects_invalid_images_atomically_and_unbound_models() {
    let mut source = prepare_guest();
    stop_before_finish_field_read(&mut source);
    let image = source.checkpoint().expect("snapshot safe running state");

    for (malformed, expected) in [
        (
            image[..image.len() - 1].to_vec(),
            CheckpointError::InvalidLength,
        ),
        (
            {
                let mut bytes = image.clone();
                bytes[21] ^= 1;
                bytes
            },
            CheckpointError::ChecksumMismatch,
        ),
    ] {
        let mut target = prepare_guest();
        stop_before_finish_field_read(&mut target);
        let before = target.fork_detached();
        assert_eq!(target.restore_checkpoint(&malformed), Err(expected));
        assert_eq!(target, before);
        assert_eq!(target.run(10_000), Some(0));
    }

    let mut invalid_pc = image.clone();
    let first_frame_pc = frame_pc_offset(&invalid_pc, 0);
    invalid_pc[first_frame_pc..first_frame_pc + 2].copy_from_slice(&u16::MAX.to_be_bytes());
    write_checksum(&mut invalid_pc);
    let mut dangling = image.clone();
    let root_id = first_static_object_id_offset(&dangling);
    dangling[root_id..root_id + 2].copy_from_slice(&999u16.to_be_bytes());
    write_checksum(&mut dangling);

    for (candidate, expected) in [
        (invalid_pc, CheckpointError::InvalidFrame),
        (dangling, CheckpointError::InvalidObjectGraph),
    ] {
        let mut target = prepare_guest();
        stop_before_finish_field_read(&mut target);
        let before = target.fork_detached();
        assert_eq!(target.restore_checkpoint(&candidate), Err(expected));
        assert_eq!(target, before);
        assert_eq!(target.run(10_000), Some(0));
    }

    for old_runtime_version in 1u16..=5 {
        let mut wrong_version = image.clone();
        wrong_version[10..12].copy_from_slice(&old_runtime_version.to_be_bytes());
        write_checksum(&mut wrong_version);
        let mut target = prepare_guest();
        stop_before_finish_field_read(&mut target);
        let before = target.fork_detached();
        assert_eq!(
            target.restore_checkpoint(&wrong_version),
            Err(CheckpointError::UnsupportedRuntimeVersion)
        );
        assert_eq!(target, before);
        assert_eq!(target.run(10_000), Some(0));
    }

    for old_format_version in 1u16..=6 {
        let mut wrong_format = image.clone();
        wrong_format[8..10].copy_from_slice(&old_format_version.to_be_bytes());
        write_checksum(&mut wrong_format);
        assert_atomic_failure(wrong_format, CheckpointError::UnsupportedFormatVersion);
    }

    let mut wrong_mode = image.clone();
    wrong_mode[20] = 2;
    write_checksum(&mut wrong_mode);
    assert_atomic_failure(wrong_mode, CheckpointError::ProgramMismatch);

    let mut unknown_value = image.clone();
    let root_value_tag = first_static_object_id_offset(&unknown_value) - 1;
    unknown_value[root_value_tag] = 9;
    write_checksum(&mut unknown_value);
    assert_atomic_failure(unknown_value, CheckpointError::InvalidEncoding);

    let mut wrong_class = image.clone();
    let class_offset = class_file_bytes_offset(&wrong_class);
    wrong_class[class_offset] ^= 1;
    write_checksum(&mut wrong_class);
    assert_atomic_failure(wrong_class, CheckpointError::ProgramMismatch);

    let terminal_program =
        IntProgram::prepare_reference_program_from_bytes(GUEST_STATE_GRAPH, b"evaluate", b"()I")
            .unwrap();
    let mut terminal = IntMachine::new(terminal_program);
    assert_eq!(terminal.run(10_000), Some(0));
    let before = terminal.fork_detached();
    assert_eq!(
        terminal.restore_checkpoint(&image),
        Err(CheckpointError::BusyTarget)
    );
    assert_eq!(terminal, before);

    let class = parse_class(GUEST_STATE_GRAPH).unwrap();
    let unbound = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut target = IntMachine::new(unbound);
    stop_before_finish_field_read(&mut target);
    let before = target.fork_detached();
    assert_eq!(target.checkpoint(), Err(CheckpointError::UnboundProgram));
    assert_eq!(
        target.restore_checkpoint(&image),
        Err(CheckpointError::UnboundProgram)
    );
    assert_eq!(target, before);
    assert_eq!(target.run(10_000), Some(0));
}

#[test]
fn checkpoint_binding_includes_selected_entry_and_preserves_suspended_state() {
    let mut machine = IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(CHECKPOINT_STATE, b"evaluate", b"()I")
            .unwrap(),
    );
    for _ in 0..100 {
        if machine.frames().len() == 2
            && machine.frame_method_signature(1) == Some((b"helper".as_slice(), b"(I)I".as_slice()))
            && machine.frame_pc(1) == Some(2)
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    assert_eq!(
        machine.frame_method_signature(1),
        Some((b"helper".as_slice(), b"(I)I".as_slice()))
    );
    assert_eq!(machine.frame_pc(0), Some(33));
    assert_eq!(machine.frames()[0].operand_stack(), &[Value::Int(5)]);
    assert_eq!(
        machine.frames()[0].locals(),
        &[Some(Value::Int(2)), Some(Value::Int(99))]
    );
    assert_eq!(machine.frames()[1].locals(), &[Some(Value::Int(3))]);
    let image = machine
        .checkpoint()
        .expect("checkpoint while helper is active");

    let mut restored = IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(CHECKPOINT_STATE, b"evaluate", b"()I")
            .unwrap(),
    );
    restored
        .restore_checkpoint(&image)
        .expect("restore suspended caller");
    assert_eq!(restored.frames(), machine.frames());
    assert_eq!(restored.run(100), Some(13));

    let mut different_entry = IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(CHECKPOINT_STATE, b"altEntry", b"()I")
            .unwrap(),
    );
    let before = different_entry.fork_detached();
    assert_eq!(
        different_entry.restore_checkpoint(&image),
        Err(CheckpointError::ProgramMismatch)
    );
    assert_eq!(different_entry, before);
    assert_eq!(different_entry.run(10), Some(2));
}

#[test]
fn checkpoint_rejects_allocation_and_constructor_intermediate_states() {
    let mut machine = prepare_guest();
    for _ in 0..1_000 {
        if machine.frame_method_signature(machine.frames().len() - 1)
            == Some((b"create".as_slice(), b"()LGuestStateGraph;".as_slice()))
            && machine.frame_pc(machine.frames().len() - 1) == Some(3)
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    assert!(matches!(
        machine.operand_stack(),
        [Value::UninitializedObject(_)]
    ));
    assert_eq!(machine.checkpoint(), Err(CheckpointError::UnsupportedState));

    for _ in 0..100 {
        if machine
            .frame_method_signature(machine.frames().len() - 1)
            .is_some_and(|(name, _)| name == b"<init>")
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    assert_eq!(
        machine
            .frame_method_signature(machine.frames().len() - 1)
            .unwrap()
            .0,
        b"<init>"
    );
    assert_eq!(machine.checkpoint(), Err(CheckpointError::UnsupportedState));
}

#[test]
fn byte_preparation_rejects_oversize_input_before_class_parsing() {
    let too_large = vec![0; 512 * 1024 + 1];
    assert_eq!(
        IntProgram::prepare_reference_program_from_bytes(&too_large, b"evaluate", b"()I"),
        Err(ReferenceProgramError::InputTooLarge)
    );
    let oversized_image = vec![0; 1024 * 1024 + 1];
    assert_atomic_failure(oversized_image, CheckpointError::InputTooLarge);
}

#[test]
fn checkpoint_checksum_matches_crc32_iso_hdlc_vector() {
    assert_eq!(crc32_parts(b"1234", b"56789"), 0xCBF4_3926);
}

fn frame_pc_offset(image: &[u8], frame_index: usize) -> usize {
    let mut cursor = frames_offset(image);
    for _ in 0..frame_index {
        cursor += 2 + 2;
        let call_site = image[cursor];
        cursor += 1 + usize::from(call_site) * 2;
        let locals = read_u16(image, &mut cursor) as usize;
        for _ in 0..locals {
            skip_value(image, &mut cursor);
        }
        let stack = read_u16(image, &mut cursor) as usize;
        for _ in 0..stack {
            skip_value(image, &mut cursor);
        }
    }
    cursor + 2
}

fn assert_atomic_failure(image: Vec<u8>, expected: CheckpointError) {
    let mut target = prepare_guest();
    stop_before_finish_field_read(&mut target);
    let before = target.fork_detached();
    assert_eq!(target.restore_checkpoint(&image), Err(expected));
    assert_eq!(target, before);
    assert_eq!(target.run(10_000), Some(0));
}

fn class_file_bytes_offset(image: &[u8]) -> usize {
    let mut cursor = 20;
    cursor += 1;
    let root_count = read_u16(image, &mut cursor);
    for _ in 0..root_count {
        for _ in 0..3 {
            let len = read_u16(image, &mut cursor) as usize;
            cursor += len;
        }
    }
    let class_count = read_u16(image, &mut cursor);
    assert!(class_count > 0);
    cursor + 4
}

fn first_static_object_id_offset(image: &[u8]) -> usize {
    let mut cursor = 20;
    skip_identity(image, &mut cursor);
    cursor += 1 + 8;
    let static_count = read_u16(image, &mut cursor) as usize;
    assert!(static_count > 0);
    assert_eq!(image[cursor], 3);
    cursor + 1
}

fn frames_offset(image: &[u8]) -> usize {
    let mut cursor = 20;
    skip_identity(image, &mut cursor);
    cursor += 1 + 8;
    let static_count = read_u16(image, &mut cursor) as usize;
    for _ in 0..static_count {
        skip_value(image, &mut cursor);
    }
    let object_count = read_u16(image, &mut cursor) as usize;
    for _ in 0..object_count {
        cursor += 2 + 2 + 1;
        let fields = read_u16(image, &mut cursor) as usize;
        for _ in 0..fields {
            skip_value(image, &mut cursor);
        }
        match image[cursor] {
            0 => cursor += 1,
            1 => {
                cursor += 1;
                let trace_len = read_u16(image, &mut cursor) as usize;
                cursor += trace_len * 4;
            }
            _ => panic!("known throwable trace tag"),
        }
    }
    cursor + 2 // frame count precedes the first record.
}

fn skip_identity(image: &[u8], cursor: &mut usize) {
    *cursor += 1;
    let root_count = read_u16(image, cursor);
    for _ in 0..root_count {
        for _ in 0..3 {
            let len = read_u16(image, cursor) as usize;
            *cursor += len;
        }
    }
    let class_count = read_u16(image, cursor);
    for _ in 0..class_count {
        let len = read_u32(image, cursor) as usize;
        *cursor += len;
    }
}
