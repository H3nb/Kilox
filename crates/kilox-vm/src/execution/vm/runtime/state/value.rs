// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(pub u64);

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
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HostObjectHandle {
    pub object_id: ObjectId,
    pub scope: u64,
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

    pub fn new(object_id: ObjectId, scope: u64) -> Self {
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
    pub fn is_wide(self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }
}

// Rust's niche optimization packs `Option<Value>` into the same 16 bytes as `Value`.
const _: () = assert!(std::mem::size_of::<Option<Value>>() == std::mem::size_of::<Value>());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntFrame {
    pub method: usize,
    pub position: usize,
    pub call_site_pc: Option<usize>,
    pub invocation_receiver: Option<ObjectId>,
    pub constructor_super_initialized: bool,
    pub base_slot: usize,
    pub stack_base: usize,
    pub sp: usize,
}

impl IntFrame {
    pub fn method_id(&self) -> usize {
        self.method
    }

    /// Immutable receiver identity for this instance activation, even if guest
    /// code overwrites local slot zero after entry.
    pub fn invocation_receiver(&self) -> Option<ObjectId> {
        self.invocation_receiver
    }

    /// Number of local variable slots allocated to this frame.
    #[inline(always)]
    pub fn local_slots(&self) -> usize {
        self.stack_base.saturating_sub(self.base_slot)
    }

    /// Number of physical operand-stack slots currently live in this frame
    /// (counting `Long`/`Double` as 2 slots).
    #[inline(always)]
    pub fn stack_words(&self) -> usize {
        self.sp.saturating_sub(self.stack_base)
    }
}

pub fn default_value(value_type: ValueType) -> Value {
    match value_type {
        ValueType::Int => Value::Int(0),
        ValueType::Long => Value::Long(0),
        ValueType::Float => Value::Float(0),
        ValueType::Double => Value::Double(0),
        ValueType::Reference(_) => Value::Null,
    }
}

pub fn runtime_value_assignable(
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
    /// The prepared program cannot be started by the single-root interpreter.
    InvalidEntryPoint,
    /// A VM-owned invariant failed after preparation or runtime validation.
    InternalInvariant(&'static str),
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
pub enum MachineOutcome {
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
    pub method_id: usize,
    pub pc: usize,
}

impl ThrowableTraceFrame {
    pub fn method_id(&self) -> usize {
        self.method_id
    }

    pub fn pc(&self) -> usize {
        self.pc
    }
}

pub fn reference_identity(value: Value) -> Option<ObjectId> {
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
