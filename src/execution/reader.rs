// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Reader methods for guest-defined character streams.

use super::*;

const CLASS: ClassId = ClassId::Reader;
const NAME: &[u8] = b"java/io/Reader";
const RANGE: &[u8] = b"([CII)I";
pub(super) const SKIP_LOCK_LOCAL: usize = 3;
const SKIP_READ_LENGTH_LOCAL: usize = 10;
const SKIP_EXCEPTION_LOCAL: usize = 11;
const PROTECTED: u16 = 0x0004;
const PUBLIC: u16 = 0x0001;
const ABSTRACT: u16 = 0x0400;

pub(super) fn generated_skip(method: &MethodProgram) -> bool {
    method.owner == CLASS
        && !method.constructor
        && method.name == b"skip"
        && method.descriptor == b"(J)J"
}

pub(super) fn skip_monitor_lock_local(method: &MethodProgram, position: usize) -> Option<usize> {
    if !generated_skip(method) {
        return None;
    }
    let enter = method
        .instructions
        .iter()
        .position(|instruction| instruction.op == Op::MonitorEnter)?;
    let normal_exit = method
        .instructions
        .iter()
        .enumerate()
        .skip(enter + 1)
        .find_map(|(index, instruction)| (instruction.op == Op::MonitorExit).then_some(index))?;
    let handler = method
        .exception_handlers
        .iter()
        .find(|handler| handler.catch_class.is_none())?;
    let exceptional_exit = method
        .instructions
        .iter()
        .enumerate()
        .skip(handler.handler_index)
        .find_map(|(index, instruction)| (instruction.op == Op::MonitorExit).then_some(index))?;
    ((enter < position && position <= normal_exit)
        || (handler.handler_index..=exceptional_exit).contains(&position))
    .then_some(SKIP_LOCK_LOCAL)
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: PUBLIC | ABSTRACT,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), b"()V".as_slice(), PROTECTED),
            (b"<init>", b"(Ljava/lang/Object;)V", PROTECTED),
            (b"read", b"()I", PUBLIC),
            (b"read", b"([C)I", PUBLIC),
            (b"read", RANGE, PUBLIC | ABSTRACT),
            (b"close", b"()V", PUBLIC | ABSTRACT),
            (b"skip", b"(J)J", PUBLIC),
            (b"mark", b"(I)V", PUBLIC),
            (b"reset", b"()V", PUBLIC),
            (b"ready", b"()Z", PUBLIC),
            (b"markSupported", b"()Z", PUBLIC),
        ]
        .into_iter()
        .map(|(name, descriptor, access_flags)| MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        })
        .collect(),
    });
}

pub(super) fn install_lock(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    input_stream_reader_referenced: bool,
) -> Result<(), PrepareError> {
    if !environment
        .users
        .iter()
        .any(|class| environment.is_class_assignable(class.id, CLASS))
        && !input_stream_reader_referenced
    {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let id = fields.len();
    fields.push(FieldProgram {
        owner: CLASS,
        name: b"lock".to_vec(),
        descriptor: b"Ljava/lang/Object;".to_vec(),
        value_type: ValueType::Reference(ClassId::Object),
        constant_value: None,
        access_flags: PROTECTED,
        is_static: false,
        slot: 0,
    });
    let class = environment.class_mut(CLASS).expect("Reader class");
    class.declared_fields.push(id);
    class.instance_layout.push(id);
    class.instance_field_count = 1;
    Ok(())
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(CLASS)
        .and_then(|class| class.methods.get(index))
        .filter(|method| method.access_flags & ABSTRACT == 0)
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }

    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue
        .environment
        .class_mut(CLASS)
        .expect("Reader class")
        .methods[index]
        .program_method = Some(id);
    queue.methods[id] = Some(build(declaration, queue, pc)?);
    Ok(id)
}

fn build(
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .expect("Reader method descriptor");
    let mut max_locals = parameter_local_slots(&parameters, true);
    let mut max_stack = 4;
    let mut handlers = Vec::new();
    let constructor = declaration.name == b"<init>";
    let ops = match (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    ) {
        (b"<init>", _) => {
            let lock = *queue
                .environment
                .class(CLASS)
                .and_then(|class| class.declared_fields.first())
                .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
            let parent = queue
                .environment
                .declared_method(ClassId::Object, b"<init>", b"()V")
                .and_then(|method| method.program_method)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            let mut ops = vec![Op::LoadReference(0), Op::Call(parent)];
            if !parameters.is_empty() {
                ops.extend([
                    Op::LoadReference(1),
                    Op::NullBranch(false, 6),
                    Op::PushNull,
                    Op::Throw,
                ]);
            }
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(usize::from(!parameters.is_empty())),
                Op::PutField(lock, CLASS),
                Op::ReturnVoid,
            ]);
            ops
        }
        (b"read", b"()I") => {
            let site = byte_io::virtual_site(queue, CLASS, b"read", RANGE, pc)?;
            max_locals = 2;
            vec![
                Op::Push(1),
                Op::NewArray(ArrayKind::Char),
                Op::StoreReference(1),
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::Push(1),
                Op::CallInstance(site),
                Op::ZeroBranch(Comparison::Less, 13),
                Op::LoadReference(1),
                Op::Push(0),
                Op::ArrayLoad(ArrayKind::Char),
                Op::ReturnInt,
                Op::Push(-1),
                Op::ReturnInt,
            ]
        }
        (b"read", b"([C)I") => {
            let site = byte_io::virtual_site(queue, CLASS, b"read", RANGE, pc)?;
            vec![
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::LoadReference(1),
                Op::ArrayLength,
                Op::CallInstance(site),
                Op::ReturnInt,
            ]
        }
        (b"skip", b"(J)J") => {
            max_stack = 7;
            let site = byte_io::virtual_site(queue, CLASS, b"read", RANGE, pc)?;
            let lock = *queue
                .environment
                .class(CLASS)
                .and_then(|class| class.declared_fields.first())
                .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
            let invalid_argument = ensure_illegal_argument_constructor(queue, pc)?;
            let io_exception = checked_exception::enqueue(ClassId::IoException, 0, queue, pc)?;
            max_locals = 12;

            let mut ops = Vec::new();

            ops.extend([Op::LoadLong(1), Op::PushLong(0), Op::CompareLong]);
            let negative_branch = ops.len();
            ops.push(Op::ZeroBranch(Comparison::Less, 0));
            ops.extend([Op::LoadLong(1), Op::PushLong(0), Op::CompareLong]);
            let zero_branch = ops.len();
            ops.push(Op::ZeroBranch(Comparison::Equal, 0));

            ops.extend([
                Op::Push(64),
                Op::NewArray(ArrayKind::Char),
                Op::StoreReference(4),
                Op::LoadReference(0),
                Op::GetField(lock, CLASS),
                Op::StoreReference(SKIP_LOCK_LOCAL),
                Op::LoadReference(SKIP_LOCK_LOCAL),
                Op::MonitorEnter,
                Op::PushLong(0),
                Op::StoreLong(5),
                Op::LoadLong(1),
                Op::StoreLong(7),
            ]);

            let loop_start = ops.len();
            ops.extend([Op::LoadLong(7), Op::PushLong(0), Op::CompareLong]);
            let finished_branch = ops.len();
            ops.push(Op::ZeroBranch(Comparison::Equal, 0));
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(4),
                Op::Push(0),
                Op::LoadLong(7),
                Op::PushLong(64),
                Op::CompareLong,
            ]);
            let chunk_branch = ops.len();
            ops.push(Op::ZeroBranch(Comparison::Greater, 0));
            ops.extend([Op::LoadLong(7), Op::LongToInt]);
            let call_branch = ops.len();
            ops.push(Op::Goto(0));
            let chunk = ops.len();
            ops.push(Op::Push(64));
            let call = ops.len();
            ops.extend([
                Op::Duplicate,
                Op::StoreInt(SKIP_READ_LENGTH_LOCAL),
                Op::CallInstance(site),
                Op::StoreInt(9),
                Op::LoadInt(9),
                Op::LoadInt(SKIP_READ_LENGTH_LOCAL),
            ]);
            let oversized_branch = ops.len();
            ops.push(Op::CompareBranch(Comparison::Greater, 0));
            ops.extend([Op::LoadInt(9), Op::Push(-1)]);
            let invalid_negative_branch = ops.len();
            ops.push(Op::CompareBranch(Comparison::Less, 0));
            ops.extend([Op::LoadInt(9), Op::Push(-1)]);
            let eof_branch = ops.len();
            ops.push(Op::CompareBranch(Comparison::Equal, 0));
            ops.push(Op::LoadInt(9));
            let empty_branch = ops.len();
            ops.push(Op::ZeroBranch(Comparison::Equal, 0));
            ops.extend([
                Op::LoadLong(5),
                Op::LoadInt(9),
                Op::IntToLong,
                Op::AddLong,
                Op::StoreLong(5),
                Op::LoadLong(7),
                Op::LoadInt(9),
                Op::IntToLong,
                Op::SubtractLong,
                Op::StoreLong(7),
            ]);
            ops.push(Op::Goto(loop_start));

            let bad_read = ops.len();
            ops.extend([
                Op::AllocateObject(ClassId::IoException),
                Op::Duplicate,
                Op::Call(io_exception),
                Op::Throw,
            ]);
            let release = ops.len();
            ops.extend([
                Op::LoadReference(SKIP_LOCK_LOCAL),
                Op::MonitorExit,
                Op::LoadLong(5),
                Op::ReturnLong,
            ]);
            let zero = ops.len();
            ops.extend([Op::PushLong(0), Op::ReturnLong]);
            let invalid = ops.len();
            ops.extend([
                Op::AllocateObject(ClassId::IllegalArgumentException),
                Op::Duplicate,
                Op::Call(invalid_argument),
                Op::Throw,
            ]);
            let catch = ops.len();
            ops.extend([
                Op::StoreReference(SKIP_EXCEPTION_LOCAL),
                Op::LoadReference(SKIP_LOCK_LOCAL),
                Op::MonitorExit,
                Op::LoadReference(SKIP_EXCEPTION_LOCAL),
                Op::Throw,
            ]);

            if let Op::ZeroBranch(_, target) = &mut ops[negative_branch] {
                *target = invalid;
            }
            if let Op::ZeroBranch(_, target) = &mut ops[zero_branch] {
                *target = zero;
            }
            if let Op::ZeroBranch(_, target) = &mut ops[finished_branch] {
                *target = release;
            }
            if let Op::ZeroBranch(_, target) = &mut ops[chunk_branch] {
                *target = chunk;
            }
            if let Op::Goto(target) = &mut ops[call_branch] {
                *target = call;
            }
            if let Op::CompareBranch(_, target) = &mut ops[eof_branch] {
                *target = release;
            }
            if let Op::CompareBranch(_, target) = &mut ops[oversized_branch] {
                *target = bad_read;
            }
            if let Op::CompareBranch(_, target) = &mut ops[invalid_negative_branch] {
                *target = bad_read;
            }
            if let Op::ZeroBranch(_, target) = &mut ops[empty_branch] {
                *target = release;
            }
            handlers.push(ExceptionHandlerProgram {
                start_pc: loop_start,
                end_pc: release,
                handler_index: catch,
                catch_class: None,
            });
            ops
        }
        (b"ready" | b"markSupported", b"()Z") => vec![Op::Push(0), Op::ReturnInt],
        (b"mark" | b"reset", _) => {
            let exception = ClassId::IoException;
            let init = checked_exception::enqueue(exception, 0, queue, pc)?;
            vec![
                Op::AllocateObject(exception),
                Op::Duplicate,
                Op::Call(init),
                Op::Throw,
            ]
        }
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    Ok(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner: CLASS,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn ensure_illegal_argument_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue
        .environment
        .declared_method(ClassId::IllegalArgumentException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
    {
        return Ok(id);
    }
    let parent = queue
        .environment
        .declared_method(ClassId::RuntimeException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let class = queue
        .environment
        .class_mut(ClassId::IllegalArgumentException)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    class
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalArgumentException,
        parent,
    )));
    class.methods.push(MethodDeclaration {
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        access_flags: PUBLIC,
        program_method: Some(id),
    });
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspended_skip_checkpoint_requires_the_captured_lock_monitor() {
        let jar = include_bytes!("../../tests/fixtures/reader-45_3.jar");
        let program = IntProgram::prepare_scheduler_bundle_from_jar(
            jar,
            &[
                (b"ReaderProof", b"run", b"()I"),
                (b"ReaderProof", b"idle", b"()I"),
            ],
        )
        .unwrap();
        let mut vm = SchedulerMachine::new(program).unwrap();
        for _ in 0..2_000 {
            if vm.thread_frame_owner_name(1, 2) == Some(b"java/io/Reader")
                && vm.thread_frame_method_signature(1, 2) == Some((b"skip", b"(J)J"))
                && vm.thread_frame_owner_name(1, 3) == Some(b"FixtureReader")
            {
                vm.checkpoint().unwrap();
                vm.contexts[0].frames[2].locals[SKIP_LOCK_LOCAL] = Some(Value::Null);
                assert_eq!(vm.checkpoint(), Err(CheckpointError::InvalidFrame));
                return;
            }
            match vm.step() {
                SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::GarbageCollected { .. } => {}
                step => panic!("unexpected reader checkpoint step: {step:?}"),
            }
        }
        panic!("did not reach the pending Reader.skip virtual read");
    }
    #[test]
    fn skip_releases_monitors_after_returns_and_guest_exceptions() {
        let jar = include_bytes!("../../tests/fixtures/reader-45_3.jar");
        let program = IntProgram::prepare_scheduler_bundle_from_jar(
            jar,
            &[
                (b"ReaderProof", b"run", b"()I"),
                (b"ReaderProof", b"idle", b"()I"),
            ],
        )
        .unwrap();
        let mut vm = SchedulerMachine::new(program).unwrap();
        assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
        assert!(vm
            .monitors
            .iter()
            .flatten()
            .all(|monitor| { monitor.owner_thread.is_none() && monitor.reentry_count == 0 }));
    }
}
