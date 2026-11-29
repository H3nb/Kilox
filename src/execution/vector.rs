// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Vector operations over the guest-visible protected Object[].

use super::*;
use byte_io::integer;

pub(super) mod enumeration;
mod search;
mod stack;

const CLASS: ClassId = ClassId::Vector;
const NAME: &[u8] = b"java/util/Vector";
const DATA: usize = 0;
const COUNT: usize = 1;
const CONSTRUCTORS: &[&[u8]] = &[b"()V", b"(I)V", b"(II)V"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Add,
    Insert,
    Put,
    Remove,
    Clear,
    CopyInto,
    At,
    First,
    Last,
    Size,
    Capacity,
    IsEmpty,
    SetSize,
    Ensure,
    Trim,
    Elements,
    HasMoreElements,
    NextElement,
}

const CALLS: &[Call] = &[
    Call::Add,
    Call::Insert,
    Call::Put,
    Call::Remove,
    Call::Clear,
    Call::CopyInto,
    Call::At,
    Call::First,
    Call::Last,
    Call::Size,
    Call::Capacity,
    Call::IsEmpty,
    Call::SetSize,
    Call::Ensure,
    Call::Trim,
    Call::Elements,
];

impl Call {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Add => (b"addElement", b"(Ljava/lang/Object;)V"),
            Self::Insert => (b"insertElementAt", b"(Ljava/lang/Object;I)V"),
            Self::Put => (b"setElementAt", b"(Ljava/lang/Object;I)V"),
            Self::Remove => (b"removeElementAt", b"(I)V"),
            Self::Clear => (b"removeAllElements", b"()V"),
            Self::CopyInto => (b"copyInto", b"([Ljava/lang/Object;)V"),
            Self::At => (b"elementAt", b"(I)Ljava/lang/Object;"),
            Self::First => (b"firstElement", b"()Ljava/lang/Object;"),
            Self::Last => (b"lastElement", b"()Ljava/lang/Object;"),
            Self::Size => (b"size", b"()I"),
            Self::Capacity => (b"capacity", b"()I"),
            Self::IsEmpty => (b"isEmpty", b"()Z"),
            Self::SetSize => (b"setSize", b"(I)V"),
            Self::Ensure => (b"ensureCapacity", b"(I)V"),
            Self::Trim => (b"trimToSize", b"()V"),
            Self::Elements => (b"elements", b"()Ljava/util/Enumeration;"),
            Self::HasMoreElements => (b"hasMoreElements", b"()Z"),
            Self::NextElement => (b"nextElement", b"()Ljava/lang/Object;"),
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Size | Self::Capacity | Self::IsEmpty | Self::HasMoreElements => {
                Some(ValueType::Int)
            }
            Self::At | Self::First | Self::Last | Self::NextElement => {
                Some(ValueType::Reference(ClassId::Object))
            }
            Self::Elements => Some(ValueType::Reference(ClassId::Enumeration)),
            _ => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => true,
            ClassId::IndexOutOfBoundsException => self == Self::CopyInto,
            ClassId::ArrayIndexOutOfBoundsException => {
                matches!(
                    self,
                    Self::Insert | Self::Put | Self::Remove | Self::At | Self::SetSize
                )
            }
            ClassId::NoSuchElementException => {
                matches!(self, Self::First | Self::Last | Self::NextElement)
            }
            ClassId::ArrayStoreException => {
                matches!(self, Self::Add | Self::Insert | Self::Put | Self::CopyInto)
            }
            _ => false,
        }
    }

    fn capacity(self, state: State, args: &[Value]) -> Option<usize> {
        let required = match self {
            Self::Add => state.len + 1,
            Self::Insert if checked_index(args[1], state.len + 1).is_ok() => state.len + 1,
            Self::SetSize | Self::Ensure => integer(args[0]).max(0) as usize,
            Self::Trim => return (state.len < state.capacity).then_some(state.len),
            _ => return None,
        };
        if required <= state.capacity {
            return None;
        }
        let increment = usize::try_from(state.increment)
            .ok()
            .filter(|&increment| increment != 0)
            .unwrap_or(state.capacity);
        Some(required.max(state.capacity + increment))
    }
}

pub(super) fn is_class(id: ClassId) -> bool {
    matches!(id, CLASS | stack::CLASS | enumeration::CLASS)
}

pub(super) fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    let stack = form::references(classes, &[stack::NAME]);
    if !stack && !form::references(classes, &[NAME]) && !hashtable::references_enumeration(classes)
    {
        return;
    }
    environment.by_name.insert(NAME.to_vec(), CLASS);
    let methods = CONSTRUCTORS
        .iter()
        .map(|&descriptor| (b"<init>".as_slice(), descriptor, 0x0001))
        .chain(
            CALLS
                .iter()
                .map(|call| call.signature())
                .chain(
                    search::Search::ALL
                        .into_iter()
                        .map(search::Search::signature),
                )
                .map(|(name, descriptor)| (name, descriptor, 0x0021)),
        );
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: methods
            .map(|(name, descriptor, access_flags)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            })
            .collect(),
    });
    if stack {
        stack::register(environment);
    }
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(CLASS).is_none() {
        return Ok(());
    }
    let layout = [
        (
            b"elementData".as_slice(),
            b"[Ljava/lang/Object;".as_slice(),
            ValueType::Reference(ClassId::ObjectArray),
        ),
        (b"elementCount", b"I", ValueType::Int),
        (b"capacityIncrement", b"I", ValueType::Int),
    ];
    if fields.len() + layout.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(layout.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, (name, descriptor, value_type)) in layout.into_iter().enumerate() {
        fields.push(FieldProgram {
            owner: CLASS,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0004,
            is_static: false,
            slot,
        });
    }
    let class = environment.class_mut(CLASS).expect("registered Vector");
    class.declared_fields = (start..fields.len()).collect();
    class.instance_layout.clone_from(&class.declared_fields);
    class.instance_field_count = layout.len();
    let layout = class.instance_layout.clone();
    if let Some(stack) = environment.class_mut(stack::CLASS) {
        stack.instance_field_count = layout.len();
        stack.instance_layout = layout;
    }
    Ok(())
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    is_class(method.owner) && !method.constructor
}

pub(super) fn wrapper_holds_monitor(method: &MethodProgram, position: usize) -> bool {
    generated(method) && generated_wrapper_holds_monitor(method, position)
}

pub(super) fn generated_wrapper_holds_monitor(method: &MethodProgram, position: usize) -> bool {
    method.exception_handlers.first().is_some_and(|handler| {
        (handler.start_pc..=handler.end_pc + 1).contains(&position)
            || (handler.handler_index..=handler.handler_index + 2).contains(&position)
    })
}

pub(super) fn valid_wrapper_receiver(
    frame: &IntFrame,
    method: &MethodProgram,
    id: ObjectId,
) -> bool {
    !generated(method) || wrapper_receiver_matches(frame, method, id)
}

pub(super) fn wrapper_receiver_matches(
    frame: &IntFrame,
    method: &MethodProgram,
    id: ObjectId,
) -> bool {
    let receiver = Value::Object(id);
    frame.locals.first() == Some(&Some(receiver))
        && method
            .instructions
            .get(frame.position)
            .is_some_and(|instruction| {
                !matches!(instruction.op, Op::MonitorEnter | Op::MonitorExit)
                    || frame.stack.last() == Some(&receiver)
            })
}

pub(super) fn enqueue(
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
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let method = if owner == enumeration::CLASS {
        enumeration::build(declaration)?
    } else if owner == stack::CLASS {
        stack::build(declaration, parameters, return_type, queue, pc)?
    } else if declaration.name == b"<init>" {
        let mut method = bootstrap_super_constructor(CLASS, 1);
        method.max_locals += parameters.len();
        method.parameters = parameters;
        method.descriptor = declaration.descriptor;
        method.instructions.insert(
            2,
            Instruction {
                pc: 4,
                op: Op::VectorInit,
            },
        );
        method.instructions[3].pc = 5;
        method.code_len = 6;
        method
    } else if let Some(search) = search::Search::resolve(&declaration.name, &declaration.descriptor)
    {
        search.build(declaration, parameters, queue, pc)?
    } else {
        let call = CALLS
            .iter()
            .copied()
            .find(|call| {
                call.signature()
                    == (
                        declaration.name.as_slice(),
                        declaration.descriptor.as_slice(),
                    )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let exception = parameters.len() + 1;
        synchronized_method(
            CLASS,
            declaration,
            parameters,
            return_type,
            vec![Op::LoadReference(0), Op::MonitorEnter, Op::Vector(call)],
            exception,
            2,
        )
    };
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("registered Vector family")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

pub(super) fn synchronized_method(
    owner: ClassId,
    declaration: MethodDeclaration,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    mut ops: Vec<Op>,
    exception: usize,
    max_stack: usize,
) -> MethodProgram {
    let end_pc = ops.len();
    ops.extend([
        Op::LoadReference(0),
        Op::MonitorExit,
        match return_type {
            ReturnType::Void => Op::ReturnVoid,
            ReturnType::Int => Op::ReturnInt,
            ReturnType::Reference(_) => Op::ReturnReference,
            _ => unreachable!("Vector wrapper result"),
        },
    ]);
    let handler_index = ops.len();
    ops.extend([
        Op::StoreReference(exception),
        Op::LoadReference(0),
        Op::MonitorExit,
        Op::LoadReference(exception),
        Op::Throw,
    ]);
    MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals: exception + 1,
        parameters,
        return_type,
        owner,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor: false,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: vec![ExceptionHandlerProgram {
            start_pc: 2,
            end_pc,
            handler_index,
            catch_class: None,
        }],
        native_hook: None,
        switches: Vec::new(),
    }
}

#[derive(Clone, Copy)]
struct State {
    data: ObjectId,
    len: usize,
    capacity: usize,
    increment: i32,
}

fn state(objects: &[ObjectRecord], receiver: ObjectId) -> Result<State, StringFault> {
    let fields = heap_object(objects, receiver)
        .and_then(ObjectRecord::instance_fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let [data, Value::Int(len), Value::Int(increment), ..] = fields else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let data = match data {
        Value::Object(id) => *id,
        Value::Null => return Err(StringFault::Guest(ClassId::NullPointerException)),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    let capacity = heap_object(objects, data)
        .and_then(ObjectRecord::array_len)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let len = usize::try_from(*len)
        .ok()
        .filter(|&len| len <= capacity)
        .ok_or(ExecutionError::InvalidHeapState)?;
    Ok(State {
        data,
        len,
        capacity,
        increment: *increment,
    })
}

fn arguments(frame: &IntFrame) -> Result<(ObjectId, [Value; 2]), ExecutionError> {
    let Some(Some(Value::Object(receiver))) = frame.locals.first().copied() else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let argument = |slot| {
        frame
            .locals
            .get(slot)
            .copied()
            .flatten()
            .unwrap_or(Value::Null)
    };
    Ok((receiver, [argument(1), argument(2)]))
}

fn checked_index(value: Value, end: usize) -> Result<usize, StringFault> {
    usize::try_from(integer(value))
        .ok()
        .filter(|&index| index < end)
        .ok_or(StringFault::Guest(ClassId::ArrayIndexOutOfBoundsException))
}

fn initial_values(frame: &IntFrame) -> (i32, i32) {
    let capacity = frame.locals.get(1).copied().flatten().map_or(10, integer);
    let increment = frame.locals.get(2).copied().flatten().map_or(0, integer);
    (capacity, increment)
}

pub(super) fn allocation_need(
    instruction: Op,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> Option<gc::AllocationNeed> {
    let array = |capacity: usize| {
        gc::AllocationNeed::Array(capacity.saturating_mul(ArrayKind::Reference.element_bytes()))
    };
    match instruction {
        Op::VectorInit => Some(match usize::try_from(initial_values(frame).0) {
            Ok(capacity) => array(capacity),
            Err(_) => gc::AllocationNeed::Object,
        }),
        Op::Vector(call) => {
            let capacity = arguments(frame)
                .ok()
                .and_then(|(receiver, args)| call.capacity(state(objects, receiver).ok()?, &args));
            Some(capacity.map_or(gc::AllocationNeed::Object, array))
        }
        _ => None,
    }
}

impl IntMachine {
    fn vector_fields(&mut self, receiver: ObjectId) -> &mut [Value] {
        heap_object_mut(&mut self.objects, receiver)
            .and_then(ObjectRecord::instance_fields_mut)
            .expect("Vector receiver checked")
    }

    pub(super) fn initialize_vector(&mut self, current: usize) -> Result<(), StringFault> {
        let frame = &self.frames[current];
        let (receiver, _) = arguments(frame)?;
        let (capacity, increment) = initial_values(frame);
        let capacity = usize::try_from(capacity)
            .map_err(|_| StringFault::Guest(ClassId::IllegalArgumentException))?;
        let data = self.allocate_array(ClassId::ObjectArray, capacity)?;
        self.vector_fields(receiver)[..3].copy_from_slice(&[
            Value::Object(data),
            Value::Int(0),
            Value::Int(increment),
        ]);
        Ok(())
    }

    fn vector_elements(&mut self, data: ObjectId) -> &mut [ObjectId] {
        match &mut heap_object_mut(&mut self.objects, data)
            .expect("Vector data checked")
            .body
        {
            ObjectBody::ReferenceArray(values) => values,
            _ => unreachable!("Vector data is an Object[]"),
        }
    }

    pub(super) fn call_vector(
        &mut self,
        current: usize,
        call: Call,
    ) -> Result<Option<Value>, StringFault> {
        let (receiver, args) = arguments(&self.frames[current])?;
        match call {
            Call::Elements => return enumeration::create(self, receiver).map(Some),
            Call::HasMoreElements | Call::NextElement => {
                return enumeration::read(self, receiver, call).map(Some);
            }
            _ => {}
        }
        let mut state = state(&self.objects, receiver)?;
        let index = match call {
            Call::At | Call::Remove => checked_index(args[0], state.len)?,
            Call::Insert => checked_index(args[1], state.len + 1)?,
            Call::Put => checked_index(args[1], state.len)?,
            Call::Add => state.len,
            Call::First if state.len != 0 => 0,
            Call::Last if state.len != 0 => state.len - 1,
            Call::First | Call::Last => {
                return Err(StringFault::Guest(ClassId::NoSuchElementException))
            }
            _ => 0,
        };
        let new_size = if call == Call::SetSize {
            usize::try_from(integer(args[0]))
                .map_err(|_| StringFault::Guest(ClassId::ArrayIndexOutOfBoundsException))?
        } else {
            state.len
        };
        if let Some(capacity) = call.capacity(state, &args) {
            let data = self.allocate_array(ClassId::ObjectArray, capacity)?;
            self.copy_array(
                Value::Object(state.data),
                0,
                Value::Object(data),
                0,
                state.len as i32,
            )
            .map_err(StringFault::Guest)?;
            self.vector_fields(receiver)[DATA] = Value::Object(data);
            state.data = data;
            state.capacity = capacity;
        }
        let value = match call {
            Call::Size => Some(Value::Int(state.len as i32)),
            Call::Capacity => Some(Value::Int(state.capacity as i32)),
            Call::IsEmpty => Some(Value::Int(i32::from(state.len == 0))),
            Call::At | Call::First | Call::Last => {
                let id = self.vector_elements(state.data)[index];
                Some(if id.0 == 0 {
                    Value::Null
                } else {
                    Value::Object(id)
                })
            }
            Call::Add | Call::Insert | Call::Put => {
                let array = heap_object(&self.objects, state.data).expect("Vector data checked");
                let component = self
                    .program
                    .class_environment
                    .reference_component(array.class)
                    .expect("Vector data is an Object[]");
                if !runtime_value_assignable(
                    args[0],
                    ValueType::Reference(component),
                    &self.program.class_environment,
                    &self.objects,
                ) {
                    return Err(StringFault::Guest(ClassId::ArrayStoreException));
                }
                let id = match args[0] {
                    Value::Object(id) => id,
                    Value::Null => ObjectId(0),
                    _ => unreachable!("verified Vector argument"),
                };
                let elements = self.vector_elements(state.data);
                if call != Call::Put {
                    elements.copy_within(index..state.len, index + 1);
                }
                elements[index] = id;
                if call != Call::Put {
                    self.vector_fields(receiver)[COUNT] = Value::Int(state.len as i32 + 1);
                }
                None
            }
            Call::Remove => {
                let elements = self.vector_elements(state.data);
                elements.copy_within(index + 1..state.len, index);
                elements[state.len - 1] = ObjectId(0);
                self.vector_fields(receiver)[COUNT] = Value::Int(state.len as i32 - 1);
                None
            }
            Call::Clear | Call::SetSize => {
                let limit = if call == Call::Clear { 0 } else { new_size };
                let changed = limit.min(state.len)..limit.max(state.len);
                self.vector_elements(state.data)[changed].fill(ObjectId(0));
                self.vector_fields(receiver)[COUNT] = Value::Int(limit as i32);
                None
            }
            Call::CopyInto => {
                self.copy_array(Value::Object(state.data), 0, args[0], 0, state.len as i32)
                    .map_err(StringFault::Guest)?;
                None
            }
            Call::Ensure | Call::Trim => None,
            Call::Elements | Call::HasMoreElements | Call::NextElement => {
                unreachable!("enumeration calls handled before Vector storage")
            }
        };
        Ok(value)
    }
}
