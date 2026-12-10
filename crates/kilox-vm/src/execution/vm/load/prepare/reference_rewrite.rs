// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

const INIT_NAME: &[u8] = b"<init>";
const VOID_DESCRIPTOR: &[u8] = b"()V";
const ACC_ABSTRACT: u16 = 0x0400;

pub(super) struct ReferenceCompileState {
    pub(super) compiled: Vec<Option<MethodProgram>>,
    pub(super) member_to_id: Vec<Option<usize>>,
    pub(super) pending: VecDeque<usize>,
    pub(super) string_literals: Vec<JavaString>,
    pub(super) guest_method_count: usize,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compile_reference_method(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    member_index: usize,
    scheduler: bool,
    entry_count: usize,
    fields: &[FieldProgram],
    field_by_signature: &BTreeMap<(&[u8], &[u8]), usize>,
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
    state: &mut ReferenceCompileState,
) -> Result<(), PrepareError> {
    let method_id =
        state.member_to_id[member_index].ok_or(prepare_invariant(0, "queued method id"))?;
    let member = &class.methods[member_index];
    let method_name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(member.descriptor_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    let constructor = method_name == INIT_NAME;
    if member.access_flags & 0x0100 != 0 {
        if scheduler {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "native hooks are unsupported in scheduler closures",
                ),
            ));
        }
        let operation = check_native_hook(member, method_name, descriptor)?;
        state.compiled[method_id] = Some(MethodProgram {
            instructions: Vec::new(),
            code_len: 0,
            max_stack: 0,
            max_locals: 1,
            parameters: vec![ValueType::Int],
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: member.access_flags,
            is_static: true,
            constructor: false,
            name: method_name.to_vec(),
            descriptor: descriptor.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: Some(operation),
            switches: Vec::new(),
        });
        return Ok(());
    }
    let (parameters, return_type, catch_classes) = if constructor {
        check_guest_constructor(class, member)?;
        (Vec::new(), ReturnType::Void, Vec::new())
    } else {
        check_reference_method(class, member, guest_name)?
    };
    let code = member
        .code
        .as_ref()
        .ok_or(prepare_invariant(0, "validated Code presence"))?;
    let mut method = MethodProgram::decode_typed_with_admission(
        code,
        parameters,
        return_type,
        ClassId::User(0),
        constructor,
        OpcodeAdmission {
            calls: true,
            references: true,
            monitors: scheduler,
            large_methods: false,
        },
        !constructor,
    )?;
    method.name = method_name.to_vec();
    method.descriptor = descriptor.to_vec();
    if method.exception_handlers.len() != catch_classes.len() {
        return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
    }
    for (handler, catch_class) in method.exception_handlers.iter_mut().zip(catch_classes) {
        handler.catch_class = catch_class;
    }
    if constructor {
        if let Some(throwing) = method
            .instructions
            .iter()
            .find(|i| matches!(i.op, Op::Throw))
        {
            return Err(error(
                throwing.pc,
                PrepareErrorKind::UnsupportedMethod(
                    "direct athrow in guest constructor unsupported",
                ),
            ));
        }
    }
    rewrite_reference_instructions(
        class,
        guest_name,
        entry_count,
        fields,
        field_by_signature,
        members_by_signature,
        state,
        &mut method,
    )?;
    state.compiled[method_id] = Some(method);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn rewrite_reference_instructions(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    entry_count: usize,
    fields: &[FieldProgram],
    field_by_signature: &BTreeMap<(&[u8], &[u8]), usize>,
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
    state: &mut ReferenceCompileState,
    method: &mut MethodProgram,
) -> Result<(), PrepareError> {
    for instruction in &mut method.instructions {
        match instruction.op {
            Op::LoadConstant(cp_index) => {
                instruction.op = match class.constant_pool.get(cp_index as usize) {
                    Some(Constant::Integer(value)) => Op::Push(*value),
                    Some(Constant::String { .. }) => strings::literal(
                        class,
                        cp_index,
                        &mut state.string_literals,
                        instruction.pc,
                    )?,
                    Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                    _ => {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidConstantReference,
                        ))
                    }
                };
            }
            Op::WideConstant(cp_index) => {
                instruction.op = match class.constant_pool.get(cp_index as usize) {
                    Some(Constant::Long(value)) => Op::PushLong(*value),
                    Some(Constant::Double(bits)) => Op::PushDouble(*bits),
                    _ => {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidConstantReference,
                        ))
                    }
                };
            }
            Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
                let name = referenced_class_name(class, cp, instruction.pc)?;
                let target = class_id_for_name(name, guest_name).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                })?;
                instruction.op = if matches!(instruction.op, Op::CheckCastConstant(_)) {
                    Op::CheckCast(target)
                } else {
                    Op::InstanceOf(target)
                };
            }
            Op::New(cp_index) => {
                instruction.op =
                    rewrite_reference_new(class, guest_name, cp_index, instruction.pc)?;
            }
            Op::NewReferenceArrayConstant(cp_index) => {
                let component = referenced_class_name(class, cp_index, instruction.pc)?;
                if component != b"java/lang/Object" {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::UnsupportedMethod(
                            "anewarray supports only Object components",
                        ),
                    ));
                }
                instruction.op = Op::NewArray(ArrayKind::Reference);
            }
            Op::GetField(cp_index, _)
            | Op::PutField(cp_index, _)
            | Op::GetStatic(cp_index)
            | Op::PutStatic(cp_index) => {
                instruction.op = rewrite_reference_field(
                    class,
                    guest_name,
                    fields,
                    field_by_signature,
                    instruction.op,
                    cp_index as u16,
                    instruction.pc,
                )?;
            }
            Op::InvokeVirtual(cp) => {
                let (owner, name, descriptor) = method_reference(class, cp, instruction.pc)?;
                let call = StringCall::resolve(owner, name, descriptor).ok_or_else(|| {
                    error(
                        instruction.pc,
                        PrepareErrorKind::UnsupportedMethod("virtual call outside String subset"),
                    )
                })?;
                instruction.op = Op::StringCall(call);
            }
            Op::Invoke(cp_index) => {
                instruction.op = rewrite_reference_invoke(
                    class,
                    guest_name,
                    cp_index,
                    instruction.pc,
                    members_by_signature,
                    state,
                )?;
            }
            Op::InvokeSpecial(cp_index) => {
                instruction.op = rewrite_reference_special(
                    class,
                    guest_name,
                    entry_count,
                    cp_index,
                    instruction.pc,
                    members_by_signature,
                    state,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn rewrite_reference_new(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    cp_index: u16,
    pc: usize,
) -> Result<Op, PrepareError> {
    let class_name = referenced_class_name(class, cp_index, pc)?;
    let allocated_class = class_id_for_name(class_name, guest_name).ok_or_else(|| {
        error(
            pc,
            PrepareErrorKind::UnsupportedMethod("allocation outside bootstrap/guest subset"),
        )
    })?;
    if allocated_class == ClassId::User(0) && class.access_flags & ACC_ABSTRACT != 0 {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("abstract guest allocation unsupported"),
        ));
    }
    if is_array_class(allocated_class) || allocated_class == ClassId::Math {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    }
    Ok(Op::AllocateObject(allocated_class))
}

fn rewrite_reference_field(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    fields: &[FieldProgram],
    field_by_signature: &BTreeMap<(&[u8], &[u8]), usize>,
    op: Op,
    cp_index: u16,
    at: usize,
) -> Result<Op, PrepareError> {
    let (owner, name, field_descriptor) = field_reference(class, cp_index, at)?;
    if owner == math::CLASS_NAME {
        return math::read_constant(op, name, field_descriptor, at);
    }
    if owner != guest_name {
        return Err(error(at, PrepareErrorKind::InvalidFieldReference));
    }
    let field_id = field_by_signature
        .get(&(name, field_descriptor))
        .copied()
        .ok_or_else(|| error(at, PrepareErrorKind::UnresolvedField))?;
    let field = &fields[field_id];
    let expects_static = matches!(op, Op::GetStatic(_) | Op::PutStatic(_));
    if field.is_static != expects_static {
        return Err(error(at, PrepareErrorKind::InvalidFieldReference));
    }
    Ok(match op {
        Op::GetField(..) => Op::GetField(field_id, field.owner),
        Op::PutField(..) => Op::PutField(field_id, field.owner),
        Op::GetStatic(_) => Op::GetStatic(field_id),
        Op::PutStatic(_) => Op::PutStatic(field_id),
        _ => unreachable!(),
    })
}

fn enqueue_reference_member(
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
    target_name: &[u8],
    descriptor: &[u8],
    pc: usize,
    state: &mut ReferenceCompileState,
) -> Result<usize, PrepareError> {
    let target_index = match members_by_signature.get(&(target_name, descriptor)) {
        Some(Some(index)) => *index,
        Some(None) => return Err(error(pc, PrepareErrorKind::AmbiguousMethod)),
        None => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    if let Some(existing) = state.member_to_id[target_index] {
        return Ok(existing);
    }
    if state.guest_method_count >= MAX_METHODS {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("method count limit"),
        ));
    }
    let id = state.compiled.len();
    state.member_to_id[target_index] = Some(id);
    state.compiled.push(None);
    state.pending.push_back(target_index);
    state.guest_method_count += 1;
    Ok(id)
}

fn rewrite_reference_invoke(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    cp_index: u16,
    pc: usize,
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
    state: &mut ReferenceCompileState,
) -> Result<Op, PrepareError> {
    let (owner, target_name, descriptor) = method_reference(class, cp_index, pc)?;
    if let Some(call) = MathCall::resolve(owner, target_name, descriptor) {
        return Ok(Op::Math(call));
    }
    if let Some(call) = DoubleTextCall::resolve(owner, target_name, descriptor) {
        return Ok(Op::DoubleText(call));
    }
    if let Some(call) = FloatTextCall::resolve(owner, target_name, descriptor) {
        return Ok(Op::FloatText(call));
    }
    if let Some(call) = StringCall::resolve_static(owner, target_name, descriptor) {
        return Ok(Op::StringCall(call));
    }
    if let Some(call) = ScalarBitsCall::resolve(owner, target_name, descriptor) {
        return Ok(Op::ScalarBits(call));
    }
    if is_system_arraycopy(owner, target_name, descriptor) {
        return Ok(Op::ArrayCopy);
    }
    if owner != guest_name && is_system_gc(owner, target_name, descriptor) {
        return Ok(Op::SystemGc);
    }
    if let Some(call) = SystemCall::resolve(owner, target_name, descriptor) {
        return Ok(Op::SystemCall(call));
    }
    if owner != guest_name {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("only same-class static calls are supported"),
        ));
    }
    if method_reference_name_kind(target_name, pc)? != MethodNameKind::Ordinary {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "only ordinary same-class static calls are supported",
            ),
        ));
    }
    let target_id =
        enqueue_reference_member(members_by_signature, target_name, descriptor, pc, state)?;
    Ok(Op::Call(target_id))
}

fn rewrite_reference_special(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    entry_count: usize,
    cp_index: u16,
    pc: usize,
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
    state: &mut ReferenceCompileState,
) -> Result<Op, PrepareError> {
    let (owner, target_name, descriptor) = method_reference(class, cp_index, pc)?;
    let name_kind = method_reference_name_kind(target_name, pc)?;
    if name_kind != MethodNameKind::Constructor {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "only bootstrap constructor invocation is supported",
            ),
        ));
    }
    if owner == b"java/lang/String" {
        return Ok(Op::Call(strings::constructor_target(
            descriptor,
            &mut state.compiled,
            pc,
        )?));
    }
    if descriptor != VOID_DESCRIPTOR {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "only zero-argument bootstrap constructors are supported",
            ),
        ));
    }
    let owner_class = class_id_for_name(owner, guest_name).ok_or_else(|| {
        error(
            pc,
            PrepareErrorKind::UnsupportedMethod("constructor target outside bounded subset"),
        )
    })?;
    let target_id = if owner_class == ClassId::User(0) {
        enqueue_reference_member(members_by_signature, target_name, descriptor, pc, state)?
    } else {
        exception_constructor_id(owner_class, entry_count).ok_or_else(|| {
            error(
                pc,
                PrepareErrorKind::UnsupportedMethod("constructor target outside bounded subset"),
            )
        })?
    };
    Ok(Op::Call(target_id))
}
