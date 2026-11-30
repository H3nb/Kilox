// SPDX-License-Identifier: GPL-3.0-only
//! CLDC PrintStream. Prepared frames forward to the guest OutputStream and catch I/O failures.

use super::*;
use crate::class_library::{byte_array_output, integral, string};

const STREAM: ClassId = ClassId::PrintStream;
const OUTPUT: ClassId = ClassId::OutputStream;
const SYSTEM: ClassId = ClassId::System;
const STREAM_NAME: &[u8] = b"java/io/PrintStream";
const SYSTEM_NAME: &[u8] = b"java/lang/System";
const STREAM_DESCRIPTOR: &[u8] = b"Ljava/io/PrintStream;";
const OUTPUT_DESCRIPTOR: &[u8] = b"Ljava/io/OutputStream;";
const CONSTRUCTOR: &[u8] = b"(Ljava/io/OutputStream;)V";
const STANDARD_NAMES: [&[u8]; 2] = [b"out", b"err"];
pub(super) const MAX_STANDARD_SINK_BYTES: usize = 64 * 1024;
const RANGE: &[u8] = b"([BII)V";
const TRACE_METHOD: &[u8] = b"printStackTrace";
const TRACE_DESCRIPTOR: &[u8] = b"()V";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Encoding {
    Bool,
    Char,
    Chars,
    Int,
    Long,
    Float,
    Double,
    String,
}

impl Encoding {
    const ALL: [(Self, &'static [u8]); 8] = [
        (Self::Bool, b"(Z)V"),
        (Self::Char, b"(C)V"),
        (Self::Chars, b"([C)V"),
        (Self::Int, b"(I)V"),
        (Self::Long, b"(J)V"),
        (Self::Float, b"(F)V"),
        (Self::Double, b"(D)V"),
        (Self::String, b"(Ljava/lang/String;)V"),
    ];

    pub(super) fn input(self) -> ValueType {
        match self {
            Self::Bool | Self::Char | Self::Int => ValueType::Int,
            Self::Chars => ValueType::Reference(ClassId::CharArray),
            Self::Long => ValueType::Long,
            Self::Float => ValueType::Float,
            Self::Double => ValueType::Double,
            Self::String => ValueType::Reference(ClassId::String),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        self == Self::Chars && class == ClassId::NullPointerException
    }
}

pub(super) fn has_standard(environment: &ClassEnvironment) -> bool {
    environment.class(SYSTEM).is_some()
}

pub(super) fn has_layout(environment: &ClassEnvironment) -> bool {
    environment
        .class(STREAM)
        .is_some_and(|info| info.instance_field_count == 3)
}

fn stack_trace_owner<'a>(class: &ClassFile<'a>, index: usize) -> Option<&'a [u8]> {
    if !matches!(
        class.constant_pool.get(index),
        Some(Constant::Methodref { .. })
    ) {
        return None;
    }
    let (owner, name, descriptor) = method_reference(class, index as u16, 0).ok()?;
    (name == TRACE_METHOD && descriptor == TRACE_DESCRIPTOR).then_some(owner)
}

fn bundle_type_index(types: &[(&[u8], usize)], name: &[u8]) -> Option<usize> {
    let entry = types
        .binary_search_by(|(candidate, _)| candidate.cmp(&name))
        .ok()?;
    types.get(entry).map(|(_, index)| *index)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThrowableAncestry {
    Unseen,
    InProgress,
    Throwable,
    Other,
}

fn bundle_type_is_throwable(
    environment: &ClassEnvironment,
    classes: &[ClassFile<'_>],
    types: &[(&[u8], usize)],
    states: &mut [ThrowableAncestry],
    path: &mut Vec<usize>,
    name: &[u8],
) -> bool {
    if let Some(class) = environment.id_for_name(name) {
        return environment.is_throwable(class);
    }
    let Some(mut current) = bundle_type_index(types, name) else {
        return false;
    };
    if states[current] != ThrowableAncestry::Unseen {
        return states[current] == ThrowableAncestry::Throwable;
    }

    path.clear();
    let mut result = false;
    for _ in 0..classes.len() {
        match states[current] {
            ThrowableAncestry::Other | ThrowableAncestry::InProgress => break,
            ThrowableAncestry::Throwable => {
                result = true;
                break;
            }
            ThrowableAncestry::Unseen => {}
        }
        path.push(current);
        states[current] = ThrowableAncestry::InProgress;
        let class = &classes[current];
        if class.super_class == 0 {
            break;
        }
        let Ok(parent_name) = referenced_class_name(class, class.super_class, 0) else {
            break;
        };
        if let Some(parent) = environment.id_for_name(parent_name) {
            result = environment.is_throwable(parent);
            break;
        }
        let Some(parent) = bundle_type_index(types, parent_name) else {
            break;
        };
        current = parent;
    }
    for index in path.drain(..) {
        states[index] = if result {
            ThrowableAncestry::Throwable
        } else {
            ThrowableAncestry::Other
        };
    }
    result
}

fn stack_trace_referenced(
    environment: &ClassEnvironment,
    classes: &[ClassFile<'_>],
) -> Result<bool, PrepareError> {
    let has_candidate = classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, _)| stack_trace_owner(class, index).is_some())
    });
    if !has_candidate {
        return Ok(false);
    }

    let mut types = Vec::new();
    types
        .try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (index, class) in classes.iter().enumerate() {
        if let Some(name) = class.class_name_bytes() {
            types.push((name, index));
        }
    }
    types.sort_unstable_by_key(|(name, _)| *name);

    let mut states = Vec::new();
    states
        .try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    states.resize(classes.len(), ThrowableAncestry::Unseen);
    let mut path = Vec::new();
    path.try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;

    Ok(classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .filter_map(|(index, _)| stack_trace_owner(class, index))
            .any(|owner| {
                bundle_type_is_throwable(
                    environment,
                    classes,
                    &types,
                    &mut states,
                    &mut path,
                    owner,
                )
            })
    }))
}

pub(super) fn register(
    environment: &mut ClassEnvironment,
    classes: &[ClassFile<'_>],
) -> Result<(), PrepareError> {
    let stack_trace = stack_trace_referenced(environment, classes)?;
    let referenced = stack_trace
        || classes.iter().any(|class| {
            class.constant_pool.iter().any(|constant| {
                matches!(constant, Constant::Utf8(bytes)
                    if *bytes == STREAM_NAME || bytes.windows(STREAM_DESCRIPTOR.len()).any(|part| part == STREAM_DESCRIPTOR))
            })
        });
    if !referenced {
        return Ok(());
    }

    let mut methods = vec![
        declaration(b"<init>", CONSTRUCTOR, 1),
        declaration(b"write", b"(I)V", 1),
        declaration(b"write", RANGE, 1),
        declaration(b"flush", b"()V", 1),
        declaration(b"close", b"()V", 1),
        declaration(b"checkError", b"()Z", 1),
        declaration(b"setError", b"()V", 4),
        declaration(b"println", b"()V", 1),
    ];
    for (_, descriptor) in Encoding::ALL {
        methods.push(declaration(b"print", descriptor, 1));
        methods.push(declaration(b"println", descriptor, 1));
    }
    methods.push(declaration(b"print", b"(Ljava/lang/Object;)V", 1));
    methods.push(declaration(b"println", b"(Ljava/lang/Object;)V", 1));
    register_class(environment, STREAM, STREAM_NAME, OUTPUT, 1, methods);

    let standard = stack_trace
        || classes.iter().any(|class| {
            class
                .constant_pool
                .iter()
                .enumerate()
                .any(|(index, entry)| {
                    matches!(entry, Constant::Fieldref { .. })
                        && field_reference(class, index as u16, 0).is_ok_and(
                            |(owner, name, descriptor)| {
                                owner == SYSTEM_NAME
                                    && STANDARD_NAMES.contains(&name)
                                    && descriptor == STREAM_DESCRIPTOR
                            },
                        )
                })
        });
    if standard {
        register_class(
            environment,
            SYSTEM,
            SYSTEM_NAME,
            ClassId::Object,
            0x0011,
            Vec::new(),
        );
    }
    Ok(())
}

fn register_class(
    environment: &mut ClassEnvironment,
    id: ClassId,
    name: &[u8],
    parent: ClassId,
    access_flags: u16,
    methods: Vec<MethodDeclaration>,
) {
    environment.by_name.insert(name.to_vec(), id);
    environment.bootstrap.push(ClassInfo {
        id,
        name: name.to_vec(),
        access_flags,
        superclass: Some(parent),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods,
    });
}

fn declaration(name: &[u8], descriptor: &[u8], access_flags: u16) -> MethodDeclaration {
    MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags,
        program_method: None,
    }
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    let standard = has_standard(environment);
    let Some(class) = environment.class(STREAM) else {
        return Ok(());
    };
    let count = 3 + 2 * usize::from(standard);
    if environment
        .bundle_limits()
        .fields
        .saturating_sub(fields.len())
        < count
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    debug_assert!(class.declared_fields.is_empty());
    fields
        .try_reserve(count)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, (name, descriptor, value_type, access_flags)) in [
        (
            b"destination".as_slice(),
            OUTPUT_DESCRIPTOR,
            ValueType::Reference(OUTPUT),
            0x0012,
        ),
        (b"error".as_slice(), b"Z".as_slice(), ValueType::Int, 2),
        (b"closed".as_slice(), b"Z".as_slice(), ValueType::Int, 2),
    ]
    .into_iter()
    .enumerate()
    {
        fields.push(FieldProgram {
            owner: STREAM,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags,
            is_static: false,
            slot,
        });
    }
    let class = environment.class_mut(STREAM).unwrap();
    class.declared_fields = (start..fields.len()).collect();
    class.instance_layout = class.declared_fields.clone();
    class.instance_field_count = class.instance_layout.len();
    if standard {
        let first_slot = fields.iter().filter(|field| field.is_static).count();
        for (slot, name) in (first_slot..).zip(STANDARD_NAMES) {
            environment
                .class_mut(SYSTEM)
                .unwrap()
                .declared_fields
                .push(fields.len());
            fields.push(FieldProgram {
                owner: SYSTEM,
                name: name.to_vec(),
                descriptor: STREAM_DESCRIPTOR.to_vec(),
                value_type: ValueType::Reference(STREAM),
                constant_value: None,
                access_flags: 0x0019,
                is_static: true,
                slot,
            });
        }
    }
    rebuild_instance_layouts(environment, fields)
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue.environment.class(STREAM).unwrap().methods[index].clone();
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue.environment.class_mut(STREAM).unwrap().methods[index].program_method = Some(id);
    queue.methods[id] = Some(build(declaration, queue, pc)?);
    Ok(id)
}

fn build(
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (name, descriptor) = (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    );
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, queue.environment)
        .expect("declared PrintStream signature");
    let [destination, error_field, closed] =
        queue.environment.class(STREAM).unwrap().declared_fields[..]
    else {
        unreachable!("PrintStream layout installed before method preparation");
    };
    let mut max_locals = parameter_local_slots(&parameters, true);
    let mut ops = Vec::new();
    let mut handlers = Vec::new();
    let get_destination = [Op::LoadReference(0), Op::GetField(destination, STREAM)];
    let mark_error = set_flag(error_field);
    let mark_closed = set_flag(closed);
    let mut output_site =
        |method, signature| byte_io::virtual_site(queue, OUTPUT, method, signature, pc);
    match (name, descriptor) {
        (b"<init>", _) => {
            let index = queue
                .environment
                .class(OUTPUT)
                .unwrap()
                .methods
                .iter()
                .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
                .expect("OutputStream constructor");
            let parent = enqueue_bundle_method(OUTPUT, index, queue, pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::Call(parent),
                Op::LoadReference(1),
                Op::NullBranch(false, 6),
                Op::PushNull,
                Op::Throw,
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::PutField(destination, STREAM),
            ]);
        }
        (b"setError", _) => ops.extend(mark_error),
        (b"checkError", _) => {
            let flush = byte_io::virtual_site(queue, STREAM, b"flush", b"()V", pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::GetField(closed, STREAM),
                Op::ZeroBranch(Comparison::NotEqual, 5),
                Op::LoadReference(0),
                Op::CallInstance(flush),
                Op::LoadReference(0),
                Op::GetField(error_field, STREAM),
            ]);
        }
        (b"close", _) => {
            require_open(&mut ops, closed, &[]);
            ops.extend(mark_closed);
            let flush = output_site(b"flush", b"()V")?;
            let close = output_site(b"close", b"()V")?;
            for site in [flush, close] {
                ops.extend(get_destination);
                catch_io(&mut ops, &mut handlers, site, mark_error);
            }
        }
        (b"flush", _) | (b"write", _) => {
            require_open(&mut ops, closed, &mark_error);
            let site = output_site(name, descriptor)?;
            ops.extend(get_destination);
            if descriptor == RANGE {
                ops.extend([Op::LoadReference(1), Op::LoadInt(2), Op::LoadInt(3)]);
            } else if name == b"write" {
                ops.push(Op::LoadInt(1));
            }
            catch_io(&mut ops, &mut handlers, site, mark_error);
        }
        (b"println", b"()V") => {
            let site = byte_io::virtual_site(queue, STREAM, b"write", b"(I)V", pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::Push(i32::from(b'\n')),
                Op::CallInstance(site),
            ]);
        }
        (b"println", _) => {
            let print = byte_io::virtual_site(queue, STREAM, b"print", descriptor, pc)?;
            let newline = byte_io::virtual_site(queue, STREAM, b"println", b"()V", pc)?;
            ops.extend([
                Op::LoadReference(0),
                load(parameters[0]),
                Op::CallInstance(print),
                Op::LoadReference(0),
                Op::CallInstance(newline),
            ]);
        }
        (b"print", b"(Ljava/lang/Object;)V") => {
            let to_string = byte_io::virtual_site(
                queue,
                ClassId::Object,
                b"toString",
                b"()Ljava/lang/String;",
                pc,
            )?;
            let print_string =
                byte_io::virtual_site(queue, STREAM, b"print", b"(Ljava/lang/String;)V", pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::NullBranch(true, 6),
                Op::LoadReference(1),
                Op::CallInstance(to_string),
                Op::Goto(7),
                Op::PushNull,
                Op::CallInstance(print_string),
            ]);
        }
        (b"print", _) => {
            require_open(&mut ops, closed, &mark_error);
            let encoding = Encoding::ALL
                .iter()
                .find(|(_, sig)| *sig == descriptor)
                .unwrap()
                .0;
            let bytes = max_locals;
            max_locals += 1;
            let site = output_site(b"write", RANGE)?;
            ops.extend([
                load(parameters[0]),
                Op::PrintEncode(encoding),
                Op::StoreReference(bytes),
            ]);
            ops.extend(get_destination);
            ops.extend([
                Op::LoadReference(bytes),
                Op::Push(0),
                Op::LoadReference(bytes),
                Op::ArrayLength,
            ]);
            catch_io(&mut ops, &mut handlers, site, mark_error);
        }
        _ => unreachable!("declared PrintStream method"),
    }
    ops.push(if return_type == ReturnType::Int {
        Op::ReturnInt
    } else {
        Op::ReturnVoid
    });
    Ok(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: 4,
        max_locals,
        parameters,
        return_type,
        owner: STREAM,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor: name == b"<init>",
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn load(value_type: ValueType) -> Op {
    match value_type {
        ValueType::Int => Op::LoadInt(1),
        ValueType::Long => Op::LoadLong(1),
        ValueType::Float => Op::LoadFloat(1),
        ValueType::Double => Op::LoadDouble(1),
        ValueType::Reference(_) => Op::LoadReference(1),
    }
}

fn set_flag(field: usize) -> [Op; 3] {
    [
        Op::LoadReference(0),
        Op::Push(1),
        Op::PutField(field, STREAM),
    ]
}

fn require_open(ops: &mut Vec<Op>, closed: usize, on_closed: &[Op]) {
    let open = ops.len() + 4 + on_closed.len();
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(closed, STREAM),
        Op::ZeroBranch(Comparison::Equal, open),
    ]);
    ops.extend_from_slice(on_closed);
    ops.push(Op::ReturnVoid);
}

fn catch_io(
    ops: &mut Vec<Op>,
    handlers: &mut Vec<ExceptionHandlerProgram>,
    site: usize,
    mark_error: [Op; 3],
) {
    let pc = ops.len();
    ops.extend([Op::CallInstance(site), Op::Goto(pc + 6), Op::Pop]);
    ops.extend(mark_error);
    handlers.push(ExceptionHandlerProgram {
        start_pc: pc,
        end_pc: pc + 1,
        handler_index: pc + 2,
        catch_class: Some(ClassId::IoException),
    });
}

pub(super) fn install_standard(vm: &mut IntMachine) -> Result<(), ExecutionError> {
    let Some(class) = vm.program.class_environment.class(SYSTEM) else {
        return Ok(());
    };
    let slots = [
        vm.program.fields[class.declared_fields[0]].slot,
        vm.program.fields[class.declared_fields[1]].slot,
    ];
    for slot in slots {
        let sink = vm.allocate_object(ClassId::ByteArrayOutputStream)?;
        let storage = vm.allocate_array(
            ClassId::ByteArray,
            byte_array_output::DEFAULT_BUFFER_CAPACITY as usize,
        )?;
        vm.commit_stream(sink, Some(storage), 0);
        heap_object_mut(&mut vm.objects, sink)
            .unwrap()
            .construction_complete = true;
        let stream = vm.allocate_object(STREAM)?;
        let stream_object = heap_object_mut(&mut vm.objects, stream).unwrap();
        stream_object.instance_fields_mut().unwrap()[0] = Value::Object(sink);
        stream_object.construction_complete = true;
        vm.static_fields[slot] = Value::Object(stream);
    }
    Ok(())
}

pub(super) fn standard_error_field(
    environment: &ClassEnvironment,
    fields: &[FieldProgram],
) -> Option<usize> {
    environment
        .resolve_field(fields, SYSTEM, b"err", STREAM_DESCRIPTOR)
        .filter(|&field| fields[field].is_static)
}

pub(super) fn valid_instance(environment: &ClassEnvironment, object: &ObjectRecord) -> bool {
    !environment.is_class_assignable(object.class, STREAM)
        || object
            .instance_fields()
            .is_some_and(|fields| matches!(fields.first(), Some(Value::Object(_))))
}

pub(super) fn validate_standard(
    program: &IntProgram,
    fields: &[Value],
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    let Some(class) = program.class_environment.class(SYSTEM) else {
        return Ok(());
    };
    let mut destinations = [(ObjectId(0), ObjectId(0)); 2];
    for (&field, destination) in class.declared_fields.iter().zip(&mut destinations) {
        let index = program.fields[field].slot;
        let Some(Value::Object(stream)) = fields.get(index) else {
            return Err(CheckpointError::InvalidObjectGraph);
        };
        let stream = heap_object(objects, *stream)
            .filter(|object| object.class == STREAM)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let Some(Value::Object(id)) = stream.instance_fields().and_then(|fields| fields.first())
        else {
            return Err(CheckpointError::InvalidObjectGraph);
        };
        let object = heap_object(objects, *id)
            .filter(|object| object.class == ClassId::ByteArrayOutputStream)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let Some([Value::Object(buffer), Value::Int(count), ..]) = object.instance_fields() else {
            return Err(CheckpointError::InvalidObjectGraph);
        };
        let length = heap_object(objects, *buffer)
            .and_then(ObjectRecord::array_len)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if *count < 0 || *count as usize > length {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        *destination = (*id, *buffer);
    }
    if destinations[0].0 == destinations[1].0 || destinations[0].1 == destinations[1].1 {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}

pub(super) fn is_standard_sink(vm: &IntMachine, receiver: ObjectId) -> bool {
    STANDARD_NAMES.into_iter().any(|name| {
        let Some(Value::Object(stream)) =
            vm.static_field_for_class(SYSTEM_NAME, name, STREAM_DESCRIPTOR)
        else {
            return false;
        };
        let Some(Value::Object(sink)) = heap_object(&vm.objects, stream)
            .and_then(ObjectRecord::instance_fields)
            .and_then(|fields| fields.first())
            .copied()
        else {
            return false;
        };
        sink == receiver
    })
}

fn standard_bytes<'a>(vm: &'a IntMachine, name: &[u8]) -> Option<&'a [i8]> {
    let Value::Object(id) = vm.static_field_for_class(SYSTEM_NAME, name, STREAM_DESCRIPTOR)? else {
        return None;
    };
    let Value::Object(sink) = *heap_object(&vm.objects, id)?.instance_fields()?.first()? else {
        return None;
    };
    let (Value::Object(storage), count) = vm.stream_fields(sink).ok()? else {
        return None;
    };
    vm.byte_array(storage)?.get(..usize::try_from(count).ok()?)
}

pub(super) fn allocation_need(vm: &IntMachine, kind: Encoding, value: Value) -> gc::AllocationNeed {
    let len = match (kind, value) {
        (Encoding::Chars, Value::Null) => return gc::AllocationNeed::Object,
        (Encoding::Chars, Value::Object(id)) => vm.char_array(id).map_or(0, <[u16]>::len),
        (Encoding::String, Value::Object(_)) => vm
            .string_value(value)
            .map_or(0, |text| text.as_units().len()),
        _ => 32,
    };
    gc::AllocationNeed::Array(len)
}

impl IntMachine {
    /// Bytes written to the VM's CLDC standard output, when the suite links it.
    pub fn standard_output(&self) -> Option<&[i8]> {
        standard_bytes(self, b"out")
    }

    /// Bytes written to the VM's CLDC standard error, when the suite links it.
    pub fn standard_error(&self) -> Option<&[i8]> {
        standard_bytes(self, b"err")
    }

    pub(super) fn encode_print(
        &mut self,
        kind: Encoding,
        value: Value,
    ) -> Result<Value, StringFault> {
        let mut short = [0u16; 65];
        let formatted;
        let units: &[u16] = match (kind, value) {
            (Encoding::Bool, Value::Int(i)) => {
                ascii_units(if i == 0 { b"false" } else { b"true" }, &mut short)
            }
            (Encoding::Char, Value::Int(unit)) => {
                short[0] = unit as u16;
                &short[..1]
            }
            (Encoding::Chars, Value::Null) => {
                return Err(StringFault::Guest(ClassId::NullPointerException))
            }
            (Encoding::Chars, Value::Object(id)) => self
                .char_array(id)
                .ok_or(ExecutionError::InvalidHeapState)?,
            (Encoding::Int, Value::Int(i)) => integral::decimal_units(&mut short, i64::from(i)),
            (Encoding::Long, Value::Long(i)) => integral::decimal_units(&mut short, i),
            (Encoding::Float, Value::Float(bits)) => {
                formatted = double_text::format_float(bits)?;
                &formatted
            }
            (Encoding::Double, Value::Double(bits)) => {
                formatted = double_text::format(bits)?;
                &formatted
            }
            (Encoding::String, Value::Null) => ascii_units(b"null", &mut short),
            (Encoding::String, Value::Object(_)) => self.string_value(value)?.as_units(),
            _ => unreachable!("verified PrintStream argument"),
        };
        let encoded = string::encode_latin1(units);
        let len = encoded.clone().count();
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(len)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        bytes.extend(encoded);
        self.install_byte_array(bytes)
            .map(Value::Object)
            .map_err(Into::into)
    }
}

fn ascii_units<'a>(text: &[u8], storage: &'a mut [u16]) -> &'a [u16] {
    let units = &mut storage[..text.len()];
    for (unit, &byte) in units.iter_mut().zip(text) {
        *unit = u16::from(byte);
    }
    units
}

impl SchedulerMachine {
    /// Bytes written to the VM's CLDC standard output, when the suite links it.
    pub fn standard_output(&self) -> Option<&[i8]> {
        self.engine.standard_output()
    }

    /// Bytes written to the VM's CLDC standard error, when the suite links it.
    pub fn standard_error(&self) -> Option<&[i8]> {
        self.engine.standard_error()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest_class(
        name: &'static [u8],
        parent: &'static [u8],
        calls_trace: bool,
    ) -> ClassFile<'static> {
        ClassFile {
            minor_version: 0,
            major_version: 45,
            constant_pool: vec![
                Constant::Unusable,
                Constant::Utf8(name),
                Constant::Class { name_index: 1 },
                Constant::Utf8(parent),
                Constant::Class { name_index: 3 },
                Constant::Utf8(TRACE_METHOD),
                Constant::Utf8(TRACE_DESCRIPTOR),
                Constant::NameAndType {
                    name_index: 5,
                    descriptor_index: 6,
                },
                if calls_trace {
                    Constant::Methodref {
                        class_index: 9,
                        name_and_type_index: 7,
                    }
                } else {
                    Constant::Unusable
                },
                Constant::Class { name_index: 10 },
                Constant::Utf8(name),
            ],
            access_flags: 0x0001,
            this_class: 2,
            super_class: 4,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            attributes: Vec::new(),
        }
    }

    fn environment() -> ClassEnvironment {
        let mut environment = ClassEnvironment::bootstrap();
        checked_exception::register(&mut environment, &[]);
        environment
    }

    #[test]
    fn trace_reference_follows_exact_bundle_hierarchy_without_name_suffixes() {
        let classes = [
            guest_class(b"OddTrouble", b"MiddleTrouble", true),
            guest_class(b"MiddleTrouble", b"java/lang/Exception", false),
        ];
        let mut environment = environment();
        assert!(stack_trace_referenced(&environment, &classes).unwrap());
        register(&mut environment, &classes).unwrap();
        assert!(has_standard(&environment));
    }

    #[test]
    fn non_throwable_exception_named_method_does_not_register_standard_streams() {
        let classes = [guest_class(b"PretendException", b"java/lang/Object", true)];
        let mut environment = environment();
        assert!(!stack_trace_referenced(&environment, &classes).unwrap());
        register(&mut environment, &classes).unwrap();
        assert!(!has_standard(&environment));
    }
}
