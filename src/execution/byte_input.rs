// SPDX-License-Identifier: GPL-3.0-only
//! CLDC byte input over guest-owned byte arrays and virtual InputStream methods.

use super::{byte_io::integer, *};

const BASE: ClassId = ClassId::InputStream;
const BUFFER: ClassId = ClassId::ByteArrayInputStream;
pub(super) const BUFFER_NAME: &[u8] = b"java/io/ByteArrayInputStream";
const ARRAY: ValueType = ValueType::Reference(ClassId::ByteArray);
const RANGE: &[ValueType] = &[ARRAY, ValueType::Int, ValueType::Int];
const FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (b"buf", b"[B", ARRAY),
    (b"pos", b"I", ValueType::Int),
    (b"mark", b"I", ValueType::Int),
    (b"count", b"I", ValueType::Int),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Constructor {
    Whole,
    Range,
}

impl Constructor {
    fn resolve(descriptor: &[u8]) -> Option<Self> {
        match descriptor {
            b"([B)V" => Some(Self::Whole),
            b"([BII)V" => Some(Self::Range),
            _ => None,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Whole => &[ARRAY],
            Self::Range => RANGE,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::NullPointerException
            || self == Self::Range && class == ClassId::IndexOutOfBoundsException
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Read,
    ReadRange,
    Skip,
    Available,
    Mark,
    Reset,
    Close,
    MarkSupported,
    BaseAvailable,
    BaseClose,
    BaseMark,
    BaseMarkSupported,
    BaseReset,
    CheckRange,
}

impl Call {
    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::BaseAvailable
            | Self::BaseClose
            | Self::BaseMark
            | Self::BaseMarkSupported
            | Self::BaseReset
            | Self::CheckRange => BASE,
            _ => BUFFER,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ReadRange | Self::CheckRange => RANGE,
            Self::Skip => &[ValueType::Long],
            Self::Mark | Self::BaseMark => &[ValueType::Int],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Read
            | Self::ReadRange
            | Self::Available
            | Self::MarkSupported
            | Self::BaseAvailable
            | Self::BaseMarkSupported => Some(ValueType::Int),
            Self::Skip => Some(ValueType::Long),
            _ => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::NullPointerException
            || class == ClassId::IndexOutOfBoundsException
                && matches!(self, Self::ReadRange | Self::CheckRange)
            || class == ClassId::IoException && self == Self::BaseReset
    }
}

const COMMON: &[(&[u8], &[u8], Call, Call)] = &[
    (b"available", b"()I", Call::BaseAvailable, Call::Available),
    (b"close", b"()V", Call::BaseClose, Call::Close),
    (b"mark", b"(I)V", Call::BaseMark, Call::Mark),
    (
        b"markSupported",
        b"()Z",
        Call::BaseMarkSupported,
        Call::MarkSupported,
    ),
    (b"reset", b"()V", Call::BaseReset, Call::Reset),
];

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, ClassId::InputStream | ClassId::ByteArrayInputStream)
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program_references_class(program, is_class)
        || program.fields.iter().any(|field| field.owner == BUFFER)
        || program.class_environment.users.iter().any(|class| {
            program
                .class_environment
                .is_class_assignable(class.id, BASE)
        })
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    for (id, name, parent) in [
        (BASE, b"java/io/InputStream".as_slice(), ClassId::Object),
        (BUFFER, BUFFER_NAME, BASE),
    ] {
        let methods = if id == BASE {
            vec![
                (b"<init>".as_slice(), b"()V".as_slice(), 1),
                (b"read", b"()I", 0x0401),
                (b"read", b"([B)I", 1),
            ]
        } else {
            vec![
                (b"<init>".as_slice(), b"([B)V".as_slice(), 1),
                (b"<init>", b"([BII)V", 1),
                (b"read", b"()I", 1),
            ]
        };
        let methods = methods
            .into_iter()
            .chain([
                (b"read".as_slice(), b"([BII)I".as_slice(), 1),
                (b"skip".as_slice(), b"(J)J".as_slice(), 1),
            ])
            .chain(
                COMMON
                    .iter()
                    .map(|&(name, descriptor, ..)| (name, descriptor, 1)),
            )
            .map(|(name, descriptor, access_flags)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            })
            .collect();
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            superclass: Some(parent),
            access_flags: if id == BASE { 0x0401 } else { 1 },
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: id == BASE,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
}

pub(super) fn has_layout(environment: &ClassEnvironment) -> bool {
    environment
        .class(BUFFER)
        .is_some_and(|class| class.instance_layout.len() == FIELDS.len())
}

pub(super) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if has_layout(environment) {
        return Ok(());
    }
    if fields.len() + FIELDS.len() > environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(FIELDS.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, &(name, descriptor, value_type)) in FIELDS.iter().enumerate() {
        fields.push(FieldProgram {
            owner: BUFFER,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0004,
            is_static: false,
            slot,
        });
    }
    let class = environment.class_mut(BUFFER).expect("byte input class");
    class.instance_layout = (start..fields.len()).collect();
    class.declared_fields.clone_from(&class.instance_layout);
    class.instance_field_count = FIELDS.len();
    rebuild_instance_layouts(environment, fields)
}

fn resolve_call(owner: ClassId, name: &[u8], descriptor: &[u8]) -> Option<Call> {
    if !is_class(owner) {
        return None;
    }
    match (owner, name, descriptor) {
        (BUFFER, b"read", b"()I") => Some(Call::Read),
        (BUFFER, b"read", b"([BII)I") => Some(Call::ReadRange),
        (BUFFER, b"skip", b"(J)J") => Some(Call::Skip),
        _ => COMMON
            .iter()
            .find(|&&(member, desc, ..)| name == member && descriptor == desc)
            .map(|&(_, _, base, buffer)| if owner == BASE { base } else { buffer }),
    }
}

pub(super) fn native_call(method: &MethodProgram) -> Option<Call> {
    resolve_call(method.owner, &method.name, &method.descriptor)
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    method.owner == BASE && !method.constructor && native_call(method).is_none()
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
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if owner == BUFFER {
        ensure_fields(queue.environment, queue.fields, pc)?;
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue.environment.class_mut(owner).unwrap().methods[index].program_method = Some(id);
    queue.methods[id] = Some(build(owner, &declaration, queue, pc)?);
    Ok(id)
}

fn build(
    owner: ClassId,
    declaration: &MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let name = declaration.name.as_slice();
    let descriptor = declaration.descriptor.as_slice();
    if name == b"<init>" {
        if owner == BASE {
            return Ok(bootstrap_super_constructor(BASE, 1));
        }
        let kind = Constructor::resolve(descriptor).expect("input constructor");
        let parent = enqueue_builtin(BASE, 0, queue, pc)?;
        let mut method = bootstrap_super_constructor(BUFFER, parent);
        method.descriptor = descriptor.to_vec();
        method.parameters = kind.parameters().to_vec();
        method.max_locals = 1 + method.parameters.len();
        method.instructions.insert(
            2,
            Instruction {
                pc: 4,
                op: Op::ByteInputInit(kind),
            },
        );
        method.instructions[3].pc = 5;
        method.code_len = 6;
        return Ok(method);
    }
    let (parameters, return_type) =
        parse_reference_descriptor_in(descriptor, queue.environment).unwrap();
    let mut max_locals = parameter_local_slots(&parameters, true);
    let mut handlers = Vec::new();
    let ops = if let Some(call) = resolve_call(owner, name, descriptor) {
        let mut ops = vec![Op::LoadReference(0)];
        for (index, parameter) in parameters.iter().enumerate() {
            let local = index + 1;
            ops.push(match parameter {
                ValueType::Int => Op::LoadInt(local),
                ValueType::Long => Op::LoadLong(local),
                ValueType::Reference(_) => Op::LoadReference(local),
                _ => unreachable!("input argument type"),
            });
        }
        ops.push(Op::ByteIo(IoCall::Input(call)));
        ops.push(match return_type {
            ReturnType::Int => Op::ReturnInt,
            ReturnType::Long => Op::ReturnLong,
            ReturnType::Void => Op::ReturnVoid,
            _ => unreachable!("input result type"),
        });
        ops
    } else {
        match descriptor {
            b"([B)I" => {
                max_locals = 3;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"([BII)I", pc)?;
                vec![
                    Op::LoadReference(1),
                    Op::ArrayLength,
                    Op::StoreInt(2),
                    Op::LoadInt(2),
                    Op::ZeroBranch(Comparison::Equal, 11),
                    Op::LoadReference(0),
                    Op::LoadReference(1),
                    Op::Push(0),
                    Op::LoadInt(2),
                    Op::CallInstance(site),
                    Op::ReturnInt,
                    Op::Push(0),
                    Op::ReturnInt,
                ]
            }
            b"([BII)I" => {
                max_locals = 7;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"()I", pc)?;
                let (ops, handler) = default_read(site);
                handlers.push(handler);
                ops
            }
            b"(J)J" => {
                max_locals = 8;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"([BII)I", pc)?;
                default_skip(site)
            }
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        }
    };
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
        owner,
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn default_read(site: usize) -> (Vec<Op>, ExceptionHandlerProgram) {
    const LOOP: usize = 7;
    const CALL: usize = 11;
    const EOF: usize = 24;
    const CATCH: usize = 28;
    const RETURN_COUNT: usize = 33;
    let ops = vec![
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::ByteIo(IoCall::Input(Call::CheckRange)),
        Op::Push(0),
        Op::StoreInt(4),
        Op::LoadInt(4),
        Op::LoadInt(3),
        Op::CompareBranch(Comparison::Equal, RETURN_COUNT),
        Op::LoadReference(0),
        Op::CallInstance(site),
        Op::StoreInt(5),
        Op::LoadInt(5),
        Op::Push(-1),
        Op::CompareBranch(Comparison::Equal, EOF),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(4),
        Op::Add,
        Op::LoadInt(5),
        Op::ArrayStore(ArrayKind::Byte),
        Op::Increment(4, 1),
        Op::Goto(LOOP),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::NotEqual, RETURN_COUNT),
        Op::Push(-1),
        Op::ReturnInt,
        Op::StoreReference(6),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::NotEqual, RETURN_COUNT),
        Op::LoadReference(6),
        Op::Throw,
        Op::LoadInt(4),
        Op::ReturnInt,
    ];
    (
        ops,
        ExceptionHandlerProgram {
            start_pc: CALL,
            end_pc: CALL + 1,
            handler_index: CATCH,
            catch_class: Some(ClassId::IoException),
        },
    )
}

fn default_skip(site: usize) -> Vec<Op> {
    const LOOP: usize = 9;
    const CHUNK: usize = 20;
    const STORE: usize = 21;
    const RETURN_TOTAL: usize = 41;
    vec![
        Op::PushLong(0),
        Op::StoreLong(3),
        Op::LoadLong(1),
        Op::PushLong(0),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::LessOrEqual, RETURN_TOTAL),
        Op::Push(256),
        Op::NewArray(ArrayKind::Byte),
        Op::StoreReference(5),
        Op::LoadLong(1),
        Op::PushLong(0),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::Equal, RETURN_TOTAL),
        Op::LoadLong(1),
        Op::PushLong(256),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::Greater, CHUNK),
        Op::LoadLong(1),
        Op::LongToInt,
        Op::Goto(STORE),
        Op::Push(256),
        Op::StoreInt(6),
        Op::LoadReference(0),
        Op::LoadReference(5),
        Op::Push(0),
        Op::LoadInt(6),
        Op::CallInstance(site),
        Op::StoreInt(7),
        Op::LoadInt(7),
        Op::ZeroBranch(Comparison::LessOrEqual, RETURN_TOTAL),
        Op::LoadLong(1),
        Op::LoadInt(7),
        Op::IntToLong,
        Op::SubtractLong,
        Op::StoreLong(1),
        Op::LoadLong(3),
        Op::LoadInt(7),
        Op::IntToLong,
        Op::AddLong,
        Op::StoreLong(3),
        Op::Goto(LOOP),
        Op::LoadLong(3),
        Op::ReturnLong,
    ]
}

impl IntMachine {
    pub(super) fn install_resource_input(
        &mut self,
        bytes: &[u8],
    ) -> Result<ObjectId, ExecutionError> {
        if !has_layout(&self.program.class_environment) {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        if self.objects.len() + 2 > MAX_OBJECTS {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        let next_id = self
            .next_object_id
            .checked_add(2)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        self.array_allocation_budget(ArrayKind::Byte, bytes.len())?;
        self.objects
            .try_reserve(2)
            .map_err(|_| ExecutionError::AllocationFailed)?;

        let array = ObjectId(self.next_object_id);
        let stream = ObjectId(next_id - 1);
        let mut values = Vec::new();
        values
            .try_reserve_exact(bytes.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        values.extend(bytes.iter().map(|&byte| byte as i8));
        let fields = vec![
            Value::Object(array),
            Value::Int(0),
            Value::Int(0),
            Value::Int(values.len() as i32),
        ];
        self.objects.extend([
            ObjectRecord {
                id: array,
                class: ClassId::ByteArray,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::ByteArray(values.into_boxed_slice()),
            },
            ObjectRecord {
                id: stream,
                class: BUFFER,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(fields),
            },
        ]);
        self.next_object_id = next_id;
        Ok(stream)
    }
    pub(super) fn initialize_byte_input(
        &mut self,
        frame: usize,
        kind: Constructor,
    ) -> Result<(), IoFault> {
        let frame = &self.frames[frame];
        let receiver = frame
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let array = frame.locals[1].ok_or(ExecutionError::InvalidConstructorState)?;
        let (id, start, length) = match kind {
            Constructor::Whole => {
                let id = self.byte_array_reference(array)?;
                (
                    id,
                    0,
                    self.byte_array(id).expect("checked byte array").len() as i32,
                )
            }
            Constructor::Range => self.byte_array_range(
                array,
                integer(frame.locals[2].unwrap()),
                integer(frame.locals[3].unwrap()),
            )?,
        };
        let fields = self.input_fields_mut(receiver)?;
        fields.copy_from_slice(&[
            Value::Object(id),
            Value::Int(start),
            Value::Int(0),
            Value::Int(start + length),
        ]);
        Ok(())
    }

    fn input_fields_mut(&mut self, id: ObjectId) -> Result<&mut [Value], IoFault> {
        let environment = &self.program.class_environment;
        let object =
            heap_object_mut(&mut self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if !has_layout(environment) || !environment.is_class_assignable(object.class, BUFFER) {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        object
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(..FIELDS.len()))
            .ok_or(ExecutionError::InvalidHeapState.into())
    }

    pub(super) fn call_byte_input(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Option<Value>, IoFault> {
        let receiver = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(IoFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        let range = if matches!(call, Call::CheckRange | Call::ReadRange) {
            Some(self.byte_array_range(args[1], integer(args[2]), integer(args[3]))?)
        } else {
            None
        };
        match call {
            Call::CheckRange | Call::Close | Call::BaseClose | Call::BaseMark => return Ok(None),
            Call::BaseAvailable | Call::BaseMarkSupported => return Ok(Some(Value::Int(0))),
            Call::MarkSupported => return Ok(Some(Value::Int(1))),
            Call::BaseReset => return Err(IoFault::Guest(ClassId::IoException)),
            _ => {}
        }
        let fields = self.input_fields_mut(receiver)?;
        let [array, Value::Int(pos), Value::Int(mark), Value::Int(count)] = *fields else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let source = self.byte_array_reference(array)?;
        if pos < 0
            || mark < 0
            || pos > count
            || mark > count
            || count as usize > self.byte_array(source).expect("checked byte array").len()
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let remaining = (count - pos) as usize;
        let pos = pos as usize;
        let mut next = pos;
        let result = match call {
            Call::Read if remaining == 0 => Some(Value::Int(-1)),
            Call::Read => {
                next += 1;
                Some(Value::Int(i32::from(
                    self.byte_array(source).unwrap()[pos] as u8,
                )))
            }
            Call::ReadRange if remaining == 0 => Some(Value::Int(-1)),
            Call::ReadRange => {
                let (destination, offset, requested) = range.expect("checked input range");
                let offset = offset as usize;
                let length = remaining.min(requested as usize);
                let from = object_index(&self.objects, source).expect("live byte array");
                let to = object_index(&self.objects, destination).expect("live byte array");
                if from == to {
                    let ObjectBody::ByteArray(bytes) = &mut self.objects[from].body else {
                        unreachable!()
                    };
                    bytes.copy_within(pos..pos + length, offset);
                } else {
                    let (source, destination) = distinct_objects_mut(&mut self.objects, from, to);
                    let (ObjectBody::ByteArray(source), ObjectBody::ByteArray(destination)) =
                        (&source.body, &mut destination.body)
                    else {
                        unreachable!()
                    };
                    destination[offset..offset + length]
                        .copy_from_slice(&source[pos..pos + length]);
                }
                next += length;
                Some(Value::Int(length as i32))
            }
            Call::Skip => {
                let Value::Long(requested) = args[1] else {
                    unreachable!("verified skip argument")
                };
                let amount = requested.clamp(0, remaining as i64);
                next += amount as usize;
                Some(Value::Long(amount))
            }
            Call::Available => Some(Value::Int(remaining as i32)),
            Call::Mark => {
                self.input_fields_mut(receiver)?[2] = Value::Int(pos as i32);
                None
            }
            Call::Reset => {
                next = mark as usize;
                None
            }
            _ => unreachable!("byte-array input operation"),
        };
        if next != pos {
            self.input_fields_mut(receiver)?[1] = Value::Int(next as i32);
        }
        Ok(result)
    }
}
