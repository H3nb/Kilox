// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 `java.util.Random` guest bindings.

use super::*;
use crate::class_library::random::JavaRandom;

const STATE_FIELD: &[u8] = b"kiloxState";
const STATE_DESCRIPTOR: &[u8] = b"J";
const CLASS_NAME: &[u8] = b"java/util/Random";
const MASK: u64 = (1 << 48) - 1;
const PUBLIC_SYNCHRONIZED: u16 = 0x0021;
const PROTECTED_SYNCHRONIZED: u16 = 0x0024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Primitive {
    Next,
    SetSeed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    Next,
    NextDouble,
    NextFloat,
    NextInt,
    NextIntBound,
    NextLong,
    SetSeed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Constructor {
    Default,
    Seeded,
}

impl Member {
    const ALL: [Self; 7] = [
        Self::Next,
        Self::NextDouble,
        Self::NextFloat,
        Self::NextInt,
        Self::NextIntBound,
        Self::NextLong,
        Self::SetSeed,
    ];

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Next => (b"next", b"(I)I"),
            Self::NextDouble => (b"nextDouble", b"()D"),
            Self::NextFloat => (b"nextFloat", b"()F"),
            Self::NextInt => (b"nextInt", b"()I"),
            Self::NextIntBound => (b"nextInt", b"(I)I"),
            Self::NextLong => (b"nextLong", b"()J"),
            Self::SetSeed => (b"setSeed", b"(J)V"),
        }
    }

    fn access_flags(self) -> u16 {
        match self {
            Self::Next => PROTECTED_SYNCHRONIZED,
            Self::SetSeed => PUBLIC_SYNCHRONIZED,
            _ => 0x0001,
        }
    }

    fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Next | Self::NextIntBound => &[ValueType::Int],
            Self::SetSeed => &[ValueType::Long],
            Self::NextDouble | Self::NextFloat | Self::NextInt | Self::NextLong => &[],
        }
    }

    fn return_type(self) -> ReturnType {
        match self {
            Self::NextDouble => ReturnType::Double,
            Self::NextFloat => ReturnType::Float,
            Self::NextLong => ReturnType::Long,
            Self::SetSeed => ReturnType::Void,
            Self::Next | Self::NextInt | Self::NextIntBound => ReturnType::Int,
        }
    }

    fn synchronized(self) -> bool {
        matches!(self, Self::Next | Self::SetSeed)
    }
}

impl Constructor {
    const ALL: [Self; 2] = [Self::Default, Self::Seeded];

    fn descriptor(self) -> &'static [u8] {
        match self {
            Self::Default => b"()V",
            Self::Seeded => b"(J)V",
        }
    }

    fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Default => &[],
            Self::Seeded => &[ValueType::Long],
        }
    }
}

pub(super) fn referenced(class_files: &[ClassFile<'_>]) -> bool {
    class_files.iter().any(|class| {
        class.class_name_bytes() == Some(CLASS_NAME)
            || class.constant_pool.iter().any(|constant| match constant {
                Constant::Class { name_index } => {
                    class.utf8_bytes(*name_index).is_some_and(|name| {
                        name == CLASS_NAME || descriptor_references_name(name, CLASS_NAME)
                    })
                }
                Constant::NameAndType {
                    descriptor_index, ..
                } => class
                    .utf8_bytes(*descriptor_index)
                    .is_some_and(|descriptor| descriptor_references_name(descriptor, CLASS_NAME)),
                Constant::String { string_index } => class
                    .utf8_bytes(*string_index)
                    .is_some_and(|name| name == b"java.util.Random"),
                _ => false,
            })
            || class.fields.iter().chain(&class.methods).any(|member| {
                class
                    .utf8_bytes(member.descriptor_index)
                    .is_some_and(|descriptor| descriptor_references_name(descriptor, CLASS_NAME))
            })
    })
}

fn descriptor_references_name(descriptor: &[u8], name: &[u8]) -> bool {
    descriptor.windows(name.len() + 2).any(|part| {
        part.first() == Some(&b'L')
            && part.last() == Some(&b';')
            && &part[1..part.len() - 1] == name
    })
}

pub(super) fn register_class(environment: &mut ClassEnvironment) {
    let class = environment
        .class_mut(ClassId::Random)
        .expect("Random bootstrap class");
    class.methods.extend(
        Constructor::ALL
            .into_iter()
            .map(|constructor| MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: constructor.descriptor().to_vec(),
                access_flags: 0x0001,
                program_method: None,
            }),
    );
    class.methods.extend(Member::ALL.into_iter().map(|member| {
        let (name, descriptor) = member.signature();
        MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: member.access_flags(),
            program_method: None,
        }
    }));
}

pub(super) fn ensure_state_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if state_field_id(fields).is_some() {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let class = environment
        .class_mut(ClassId::Random)
        .expect("Random bootstrap class");
    let id = fields.len();
    let slot = class.instance_layout.len();
    fields.push(FieldProgram {
        owner: ClassId::Random,
        name: STATE_FIELD.to_vec(),
        descriptor: STATE_DESCRIPTOR.to_vec(),
        value_type: ValueType::Long,
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot,
    });
    class.instance_layout.push(id);
    class.declared_fields.push(id);
    class.instance_field_count = class.instance_layout.len();
    rebuild_instance_layouts(environment, fields)
}

fn state_field_id(fields: &[FieldProgram]) -> Option<usize> {
    fields.iter().position(|field| {
        field.owner == ClassId::Random
            && field.name == STATE_FIELD
            && field.descriptor == STATE_DESCRIPTOR
            && !field.is_static
    })
}

fn state_slot(fields: &[FieldProgram]) -> Option<usize> {
    state_field_id(fields).and_then(|id| fields.get(id).map(|field| field.slot))
}

pub(super) fn valid_object(
    environment: &ClassEnvironment,
    fields: &[FieldProgram],
    object: &ObjectRecord,
) -> bool {
    if !environment.is_assignable(object.class, ClassId::Random) {
        return true;
    }
    let Some(slot) = state_slot(fields) else {
        return false;
    };
    let Some(Value::Long(raw)) = object
        .instance_fields()
        .and_then(|fields| fields.get(slot))
        .copied()
    else {
        return false;
    };
    u64::try_from(raw).is_ok_and(|raw| raw <= MASK)
}

fn member_for_declaration(declaration: &MethodDeclaration) -> Option<Member> {
    Member::ALL.into_iter().find(|member| {
        member.signature()
            == (
                declaration.name.as_slice(),
                declaration.descriptor.as_slice(),
            )
    })
}

fn method_member(method: &MethodProgram) -> Option<Member> {
    if method.owner != ClassId::Random || method.is_static || method.constructor {
        return None;
    }
    Member::ALL
        .into_iter()
        .find(|member| member.signature() == (method.name.as_slice(), method.descriptor.as_slice()))
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method_member(method).is_some()
}

pub(super) fn has_state_field(fields: &[FieldProgram]) -> bool {
    state_field_id(fields).is_some()
}

pub(super) fn wrapper_holds_monitor(method: &MethodProgram, position: usize) -> bool {
    method_member(method).is_some_and(Member::synchronized)
        && (2..method.instructions.len() - 1).contains(&position)
}

pub(super) fn wrapper_method(method: &MethodProgram) -> bool {
    method_member(method).is_some_and(Member::synchronized)
}

pub(super) fn valid_wrapper_receiver(
    frame: &IntFrame,
    method: &MethodProgram,
    id: ObjectId,
) -> bool {
    if !wrapper_method(method) {
        return true;
    }
    let receiver = Value::Object(id);
    if frame.locals.first() != Some(&Some(receiver)) {
        return false;
    }
    match method
        .instructions
        .get(frame.position)
        .map(|instruction| instruction.op)
    {
        Some(Op::MonitorEnter) => frame.stack.first() == Some(&receiver),
        Some(Op::MonitorExit) => frame.stack.last() == Some(&receiver),
        Some(Op::Random(_)) => frame.stack.first() == Some(&receiver),
        _ => true,
    }
}

pub(super) fn permits_incomplete_receiver(
    method: &MethodProgram,
    receiver: ObjectId,
    frames: &[IntFrame],
    frame_index: usize,
) -> bool {
    if !wrapper_method(method)
        || method
            .instructions
            .get(
                frames
                    .get(frame_index)
                    .map_or(usize::MAX, |frame| frame.position),
            )
            .is_none_or(|instruction| !matches!(instruction.op, Op::MonitorEnter | Op::MonitorExit))
    {
        return false;
    }
    frames[..frame_index].iter().any(|frame| {
        frame.constructor_super_initialized && frame.invocation_receiver == Some(receiver)
    })
}

pub(super) fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    ensure_state_field(queue.environment, queue.fields, pc)?;
    if declaration.name == b"<init>" {
        let method = constructor_target(&declaration, queue, pc)?;
        queue
            .environment
            .class_mut(ClassId::Random)
            .expect("Random bootstrap class")
            .methods[index]
            .program_method = Some(method);
        return Ok(method);
    }
    let member = member_for_declaration(&declaration)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let method = method_target(member, queue, pc)?;
    queue
        .environment
        .class_mut(ClassId::Random)
        .expect("Random bootstrap class")
        .methods[index]
        .program_method = Some(method);
    Ok(method)
}

fn constructor_target(
    declaration: &MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let constructor = Constructor::ALL
        .into_iter()
        .find(|constructor| constructor.descriptor() == declaration.descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = queue.methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::Random
                && method.constructor
                && method.descriptor == declaration.descriptor
        })
    }) {
        return Ok(id);
    }
    let (super_constructor, mut body) = if constructor == Constructor::Default {
        let seeded_declaration = queue
            .environment
            .class(ClassId::Random)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .find(|method| method.name == b"<init>" && method.descriptor == b"(J)V")
            })
            .cloned()
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let seeded_constructor = constructor_target(&seeded_declaration, queue, pc)?;
        (
            seeded_constructor,
            vec![Op::CurrentTimeMillis, Op::Call(seeded_constructor)],
        )
    } else {
        let object_constructor = queue
            .environment
            .class(ClassId::Object)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .find(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .and_then(|method| method.program_method)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let set_seed = ensure_virtual_call_site(Member::SetSeed, queue, pc)?;
        (
            object_constructor,
            vec![
                Op::LoadReference(0),
                Op::LoadLong(1),
                Op::CallInstance(set_seed),
            ],
        )
    };
    let method_id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let mut method = bootstrap_super_constructor(ClassId::Random, super_constructor);
    method.parameters = constructor.parameters().to_vec();
    method.max_locals = 1 + method
        .parameters
        .iter()
        .map(|p| p.local_slots())
        .sum::<usize>();
    method.max_stack = method.max_locals.max(3);
    method.descriptor = constructor.descriptor().to_vec();
    method.access_flags = 0x0001;
    method
        .instructions
        .truncate(if constructor == Constructor::Default {
            1
        } else {
            2
        });
    body.push(Op::ReturnVoid);
    append_ops(&mut method.instructions, body);
    method.code_len = method.instructions.len();
    queue.methods.push(Some(method));
    Ok(method_id)
}

fn method_target(
    member: Member,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue
        .methods
        .iter()
        .position(|method| method.as_ref().and_then(method_member) == Some(member))
    {
        return Ok(id);
    }
    let (name, descriptor) = member.signature();
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(Some(MethodProgram {
        instructions: Vec::new(),
        code_len: 0,
        max_stack: 4,
        max_locals: 1
            + member
                .parameters()
                .iter()
                .map(|p| p.local_slots())
                .sum::<usize>()
            + if member == Member::NextIntBound { 2 } else { 0 },
        parameters: member.parameters().to_vec(),
        return_type: member.return_type(),
        owner: ClassId::Random,
        access_flags: member.access_flags(),
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }));
    queue
        .environment
        .class_mut(ClassId::Random)
        .expect("Random bootstrap class")
        .methods
        .iter_mut()
        .find(|declaration| declaration.name == name && declaration.descriptor == descriptor)
        .expect("registered Random method")
        .program_method = Some(id);

    // Install the placeholder before building the call site so the site's
    // Random.next target resolves to this method without recursive generation.
    let next = if matches!(member, Member::Next | Member::SetSeed) {
        0
    } else {
        ensure_virtual_call_site(Member::Next, queue, pc)?
    };
    let body = build_method_body(member, next);
    let method = queue.methods[id]
        .as_mut()
        .expect("Random method placeholder");
    method.code_len = body.len();
    method.instructions = body;
    Ok(id)
}

fn build_method_body(member: Member, next_site: usize) -> Vec<Instruction> {
    let mut ops = Vec::new();
    match member {
        Member::Next | Member::SetSeed => {
            ops.extend([Op::LoadReference(0), Op::MonitorEnter, Op::LoadReference(0)]);
            match member {
                Member::Next => {
                    ops.extend([Op::LoadInt(1), Op::Random(Primitive::Next)]);
                }
                Member::SetSeed => {
                    ops.extend([Op::LoadLong(1), Op::Random(Primitive::SetSeed)]);
                }
                _ => unreachable!(),
            }
            ops.extend([Op::LoadReference(0), Op::MonitorExit]);
            ops.push(if member == Member::Next {
                Op::ReturnInt
            } else {
                Op::ReturnVoid
            });
        }
        Member::NextInt => {
            ops.extend([
                Op::LoadReference(0),
                Op::Push(32),
                Op::CallInstance(next_site),
                Op::ReturnInt,
            ]);
        }
        Member::NextLong => {
            ops.extend([
                Op::LoadReference(0),
                Op::Push(32),
                Op::CallInstance(next_site),
                Op::IntToLong,
                Op::Push(32),
                Op::ShiftLeftLong,
                Op::LoadReference(0),
                Op::Push(32),
                Op::CallInstance(next_site),
                Op::IntToLong,
                Op::AddLong,
                Op::ReturnLong,
            ]);
        }
        Member::NextFloat => {
            ops.extend([
                Op::LoadReference(0),
                Op::Push(24),
                Op::CallInstance(next_site),
                Op::IntToFloat,
                Op::PushFloat(((1u32 << 24) as f32).to_bits()),
                Op::DivideFloat,
                Op::ReturnFloat,
            ]);
        }
        Member::NextDouble => {
            ops.extend([
                Op::LoadReference(0),
                Op::Push(26),
                Op::CallInstance(next_site),
                Op::IntToLong,
                Op::Push(27),
                Op::ShiftLeftLong,
                Op::LoadReference(0),
                Op::Push(27),
                Op::CallInstance(next_site),
                Op::IntToLong,
                Op::AddLong,
                Op::LongToDouble,
                Op::PushDouble(((1u64 << 53) as f64).to_bits()),
                Op::DivideDouble,
                Op::ReturnDouble,
            ]);
        }
        Member::NextIntBound => build_bounded_int(next_site, &mut ops),
    }
    ops.into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect()
}

fn build_bounded_int(next_site: usize, ops: &mut Vec<Op>) {
    ops.extend([Op::LoadInt(1), Op::RandomBoundCheck]);
    let power_test = ops.len();
    ops.extend([
        Op::LoadInt(1),
        Op::LoadInt(1),
        Op::Negate,
        Op::And,
        Op::LoadInt(1),
        Op::CompareBranch(Comparison::NotEqual, usize::MAX),
        Op::LoadInt(1),
        Op::IntToLong,
        Op::LoadReference(0),
        Op::Push(31),
        Op::CallInstance(next_site),
        Op::IntToLong,
        Op::MultiplyLong,
        Op::Push(31),
        Op::ShiftRightLong,
        Op::LongToInt,
        Op::ReturnInt,
    ]);
    let loop_start = ops.len();
    ops.extend([
        Op::LoadReference(0),
        Op::Push(31),
        Op::CallInstance(next_site),
        Op::StoreInt(2),
        Op::LoadInt(2),
        Op::LoadInt(1),
        Op::Remainder,
        Op::StoreInt(3),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::Subtract,
        Op::LoadInt(1),
        Op::Push(1),
        Op::Subtract,
        Op::Add,
        Op::ZeroBranch(Comparison::Less, loop_start),
        Op::LoadInt(3),
        Op::ReturnInt,
    ]);
    if let Op::CompareBranch(_, target) = &mut ops[power_test + 5] {
        *target = loop_start;
    }
}

fn append_ops(instructions: &mut Vec<Instruction>, ops: Vec<Op>) {
    let start = instructions.len();
    instructions.extend(ops.into_iter().enumerate().map(|(offset, op)| Instruction {
        pc: start + offset,
        op,
    }));
}

fn ensure_virtual_call_site(
    member: Member,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let (name, descriptor) = member.signature();
    if let Some(index) = queue.call_sites.iter().position(|site| {
        site.owner == ClassId::Random
            && site.kind == CallKind::Virtual
            && site.name == name
            && site.descriptor == descriptor
    }) {
        return Ok(index);
    }
    let receiver_classes: Vec<ClassId> = queue
        .environment
        .users
        .iter()
        .chain(&queue.environment.bootstrap)
        .filter(|class| {
            !class.is_interface
                && !class.is_abstract
                && queue.environment.is_assignable(class.id, ClassId::Random)
        })
        .map(|class| class.id)
        .collect();
    let mut targets = Vec::new();
    targets
        .try_reserve_exact(receiver_classes.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    for receiver in receiver_classes {
        let (implementation_owner, implementation_index) =
            select_class_implementation(queue.environment, receiver, name, descriptor)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let method = queue
            .environment
            .class(implementation_owner)
            .and_then(|class| class.methods.get(implementation_index))
            .and_then(|method| method.program_method)
            .map_or_else(
                || enqueue_bundle_method(implementation_owner, implementation_index, queue, pc),
                Ok,
            )?;
        targets.push((receiver, method));
    }
    queue
        .call_sites
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let site = queue.call_sites.len();
    queue.call_sites.push(CallSiteProgram {
        owner: ClassId::Random,
        kind: CallKind::Virtual,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        parameters: member.parameters().to_vec(),
        return_type: member.return_type(),
        targets,
    });
    Ok(site)
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::Random(_) | Op::RandomBoundCheck))
}

impl IntMachine {
    pub(super) fn step_random(&mut self, current: usize, primitive: Primitive) -> Step {
        let frame = &self.frames[current];
        let count = 2;
        let start = frame.stack.len() - count;
        let [Value::Object(receiver), argument] = &frame.stack[start..] else {
            unreachable!("verified Random primitive arguments")
        };
        let result = self.random_primitive(*receiver, *argument, primitive);
        match result {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                if let Some(value) = value {
                    frame.stack.push(value);
                }
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(reason) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }

    fn random_primitive(
        &mut self,
        receiver: ObjectId,
        argument: Value,
        primitive: Primitive,
    ) -> Result<Option<Value>, ExecutionError> {
        let slot = state_slot(&self.program.fields).ok_or(ExecutionError::InvalidHeapState)?;
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, ClassId::Random)
        {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        let fields = object
            .instance_fields_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let Some(Value::Long(raw_state)) = fields.get(slot).copied() else {
            return Err(ExecutionError::InvalidHeapState);
        };
        match (primitive, argument) {
            (Primitive::Next, Value::Int(bits)) => {
                let raw_state =
                    u64::try_from(raw_state).map_err(|_| ExecutionError::InvalidHeapState)?;
                let mut random = JavaRandom::from_state_bits(raw_state)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let value = random.next_bits(bits);
                fields[slot] = Value::Long(random.state_bits() as i64);
                Ok(Some(Value::Int(value)))
            }
            (Primitive::SetSeed, Value::Long(seed)) => {
                fields[slot] = Value::Long(JavaRandom::new(seed).state_bits() as i64);
                Ok(None)
            }
            _ => Err(ExecutionError::InvalidHeapState),
        }
    }

    pub(super) fn step_random_bound_check(
        &mut self,
        current: usize,
        instruction_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let Some(Value::Int(bound)) = self.frames[current].stack.last().copied() else {
            unreachable!("verified Random bound")
        };
        if bound <= 0 {
            return self.throw_implicit_exception(
                ClassId::IllegalArgumentException,
                instruction_pc,
                owns_monitor,
            );
        }
        let frame = &mut self.frames[current];
        frame.stack.pop();
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_program() -> IntProgram {
        let mut environment = ClassEnvironment::bootstrap();
        environment.enable_random();
        let mut fields = Vec::new();
        ensure_state_field(&mut environment, &mut fields, 0).unwrap();
        IntProgram {
            methods: Vec::new(),
            entry: 0,
            entries: Vec::new(),
            fields,
            call_sites: Vec::new(),
            class_environment: environment,
            string_literals: Vec::new(),
            checkpoint_identity: None,
        }
    }

    fn random_object(state: i64) -> ObjectRecord {
        ObjectRecord {
            id: ObjectId(1),
            class: ClassId::Random,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(vec![Value::Long(state)]),
        }
    }

    #[test]
    fn checkpoint_heap_rejects_random_raw_state_outside_48_bits() {
        let program = state_program();
        assert_eq!(
            validate_object_graph(
                &program,
                &[],
                &[random_object(MASK as i64)],
                MidletHeapLimits::default()
            ),
            Ok(())
        );
        for invalid in [-1, (MASK + 1) as i64, i64::MAX] {
            assert_eq!(
                validate_object_graph(
                    &program,
                    &[],
                    &[random_object(invalid)],
                    MidletHeapLimits::default()
                ),
                Err(CheckpointError::InvalidObjectGraph)
            );
        }
    }
}
