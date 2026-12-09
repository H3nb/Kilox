// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(pub(in crate::execution) u64);

impl ObjectId {
    /// Stable machine-local logical ID for explicit trace and fixture output.
    pub fn logical_id(self) -> u64 {
        self.0
    }
}

/// A non-rooting reference that is valid only for the VM timeline that
/// produced it. Its logical ID remains stable for guest state and trace output.
/// Raw guest IDs cannot be supplied where this handle is required.
/// A detached fork starts a new scope. Existing handles stay valid only for the
/// original machine, subject to normal object lifetime.
///
/// ```compile_fail
/// use kilox::{execution::ObjectId, session::HeadlessSession};
///
/// fn activate_raw_id(session: &mut HeadlessSession, id: ObjectId) {
///     let _ = session.activate_callback(0, id, b"tick", None);
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HostObjectHandle {
    pub(in crate::execution) object_id: ObjectId,
    pub(in crate::execution) scope: u64,
}

impl std::fmt::Debug for HostObjectHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("HostObjectHandle")
            .field(&self.object_id.logical_id())
            .finish()
    }
}

impl HostObjectHandle {
    /// Stable guest logical ID for logs and trace output.
    pub fn logical_id(self) -> u64 {
        self.object_id.logical_id()
    }

    pub(in crate::execution) fn new(object_id: ObjectId, scope: u64) -> Self {
        Self { object_id, scope }
    }
}

/// Inspection value owned by one `IntMachine`; object IDs are meaningful only
/// in the machine that produced them. References cannot be injected into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Int(i32),
    /// Signed Java `long`; one logical value occupying two operand-stack or
    /// local words in the bounded typed reference engine.
    Long(i64),
    /// IEEE 754 binary32 bits, occupying one guest stack word or local.
    Float(u32),
    /// IEEE 754 binary64 bits, occupying two guest words.
    Double(u64),
    Null,
    Object(ObjectId),
    UninitializedObject(ObjectId),
}

impl Value {
    pub(in crate::execution) fn is_wide(self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }
}

// Rust's niche optimization packs `Option<Value>` into the same 16 bytes as `Value`.
const _: () = assert!(std::mem::size_of::<Option<Value>>() == std::mem::size_of::<Value>());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntFrame {
    pub(in crate::execution) method: usize,
    pub(in crate::execution) position: usize,
    pub(in crate::execution) call_site_pc: Option<usize>,
    pub(in crate::execution) invocation_receiver: Option<ObjectId>,
    pub(in crate::execution) constructor_super_initialized: bool,
    pub(in crate::execution) stack: Vec<Value>,
    pub(in crate::execution) locals: Vec<Option<Value>>,
}

impl IntFrame {
    pub(in crate::execution) fn new_with_scratch(
        method: usize,
        program: &MethodProgram,
        receiver: Option<Value>,
        arguments: &[Value],
        call_site_pc: Option<usize>,
        scratch: Option<(Vec<Value>, Vec<Option<Value>>)>,
    ) -> Self {
        let invocation_receiver = receiver.map(|receiver| match receiver {
            Value::Object(id) | Value::UninitializedObject(id) => id,
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {
                unreachable!("validated instance receiver")
            }
        });
        let constructor_super_initialized = program.constructor && program.owner == ClassId::Object;
        let (mut stack, mut locals) = scratch.unwrap_or_default();
        stack.clear();
        locals.clear();
        locals.resize(program.max_locals, None);
        let mut next = 0;
        if let Some(receiver) = receiver {
            locals[0] = Some(receiver);
            next = 1;
        }
        for (parameter, value) in program.parameters.iter().zip(arguments.iter().copied()) {
            locals[next] = Some(value);
            if parameter.local_slots() == 2 {
                locals[next + 1] = None;
            }
            next += parameter.local_slots();
        }
        Self {
            method,
            position: 0,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized,
            stack,
            locals,
        }
    }

    pub(in crate::execution) fn new(
        method: usize,
        program: &MethodProgram,
        receiver: Option<Value>,
        arguments: &[Value],
        call_site_pc: Option<usize>,
    ) -> Self {
        Self::new_with_scratch(method, program, receiver, arguments, call_site_pc, None)
    }

    pub fn method_id(&self) -> usize {
        self.method
    }

    pub fn invocation_receiver(&self) -> Option<ObjectId> {
        self.invocation_receiver
    }

    /// Immutable receiver identity for this instance activation, even if guest
    /// code overwrites local slot zero after entry.
    pub fn operand_stack(&self) -> &[Value] {
        &self.stack
    }
    pub fn locals(&self) -> &[Option<Value>] {
        &self.locals
    }
}

pub(in crate::execution) fn invalidate_runtime_local_word(
    locals: &mut [Option<Value>],
    index: usize,
) {
    if index > 0 && locals[index - 1].is_some_and(Value::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(Value::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

pub(in crate::execution) fn store_runtime_local(
    locals: &mut [Option<Value>],
    index: usize,
    value: Value,
    width: usize,
) {
    invalidate_runtime_local_word(locals, index);
    if width == 2 {
        invalidate_runtime_local_word(locals, index + 1);
        locals[index] = Some(value);
        locals[index + 1] = None;
    } else {
        locals[index] = Some(value);
    }
}

pub(in crate::execution) fn default_value(value_type: ValueType) -> Value {
    match value_type {
        ValueType::Int => Value::Int(0),
        ValueType::Long => Value::Long(0),
        ValueType::Float => Value::Float(0),
        ValueType::Double => Value::Double(0),
        ValueType::Reference(_) => Value::Null,
    }
}

pub(in crate::execution) fn runtime_value_assignable(
    value: Value,
    target: ValueType,
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
) -> bool {
    match (value, target) {
        (Value::Int(_), ValueType::Int)
        | (Value::Long(_), ValueType::Long)
        | (Value::Float(_), ValueType::Float)
        | (Value::Double(_), ValueType::Double) => true,
        (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(expected)) => heap_object(objects, id)
            .is_some_and(|object| environment.is_assignable(object.class, expected)),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionError {
    CallDepthExceeded,
    ObjectLimitExceeded,
    UserInstanceFieldLimitExceeded,
    ObjectIdExhausted,
    InvalidHeapState,
    ArrayLimitExceeded,
    StringLimitExceeded,
    AllocationFailed,
    Renderer3d(kilox_host::RenderError3d),
    ImageLimitExceeded,
    GraphicsStateLimitExceeded,
    InvalidConstructorState,
    MonitorReentryLimitExceeded,
    MonitorQueueLimitExceeded,
    InvalidMonitorState,
    UnsupportedMonitorTermination,
    SchedulerContextRequired,
    SchedulerContextLimit,
    SchedulerContextIdExhausted,
    UnsupportedClassOperation,
    SessionServiceUnavailable,
    SessionServiceRejected,
}

impl From<kilox_host::RenderError3d> for ExecutionError {
    fn from(error: kilox_host::RenderError3d) -> Self {
        Self::Renderer3d(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum MachineOutcome {
    Running,
    AwaitingHost,
    Returned(i32),
    Failed(ExecutionError),
    Uncaught(ObjectId),
    HostTerminated(HostTerminalOutcome),
}

/// A Throwable creation-time frame. `method_id` indexes the immutable method
/// table owned by the same prepared program; `pc` is a guest bytecode PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrowableTraceFrame {
    pub(in crate::execution) method_id: usize,
    pub(in crate::execution) pc: usize,
}

impl ThrowableTraceFrame {
    pub fn method_id(&self) -> usize {
        self.method_id
    }

    pub fn pc(&self) -> usize {
        self.pc
    }
}

pub(in crate::execution) fn reference_identity(value: Value) -> Option<ObjectId> {
    match value {
        Value::Null => None,
        Value::Object(id) => Some(id),
        Value::UninitializedObject(_)
        | Value::Int(_)
        | Value::Long(_)
        | Value::Float(_)
        | Value::Double(_) => {
            unreachable!("verified reference comparison operands")
        }
    }
}

pub(in crate::execution) fn promote_reference(stack: &mut [Value], id: ObjectId) {
    for value in stack {
        if *value == Value::UninitializedObject(id) {
            *value = Value::Object(id);
        }
    }
}

pub(in crate::execution) fn promote_frame_reference(frame: &mut IntFrame, id: ObjectId) {
    promote_reference(&mut frame.stack, id);
    for local in frame.locals.iter_mut().flatten() {
        if *local == Value::UninitializedObject(id) {
            *local = Value::Object(id);
        }
    }
}
