// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectId(pub(super) u64);

impl ObjectId {
    /// Stable machine-local logical ID for explicit trace and fixture output.
    pub fn logical_id(self) -> u64 {
        self.0
    }
}

/// A non-rooting reference that is valid only for the VM timeline that
/// produced it. Its logical ID remains stable for guest state and trace output.
/// Raw guest IDs cannot be supplied where this handle is required.
/// Successful restores and forks start a new scope; failed restores preserve
/// handles from the existing scope.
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
    pub(super) object_id: ObjectId,
    pub(super) scope: u64,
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

    pub(super) fn new(object_id: ObjectId, scope: u64) -> Self {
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
    pub(super) fn is_wide(self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }
}

// Rust's niche optimization packs `Option<Value>` into the same 16 bytes as `Value`.
const _: () = assert!(std::mem::size_of::<Option<Value>>() == std::mem::size_of::<Value>());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntFrame {
    pub(super) method: usize,
    pub(super) position: usize,
    pub(super) call_site_pc: Option<usize>,
    pub(super) invocation_receiver: Option<ObjectId>,
    pub(super) constructor_super_initialized: bool,
    pub(super) stack: Vec<Value>,
    pub(super) locals: Vec<Option<Value>>,
}

impl IntFrame {
    pub(super) fn new_with_scratch(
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

    pub(super) fn new(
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

pub(super) fn invalidate_runtime_local_word(locals: &mut [Option<Value>], index: usize) {
    if index > 0 && locals[index - 1].is_some_and(Value::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(Value::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

pub(super) fn store_runtime_local(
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

pub(super) fn default_value(value_type: ValueType) -> Value {
    match value_type {
        ValueType::Int => Value::Int(0),
        ValueType::Long => Value::Long(0),
        ValueType::Float => Value::Float(0),
        ValueType::Double => Value::Double(0),
        ValueType::Reference(_) => Value::Null,
    }
}

pub(super) fn runtime_value_assignable(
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
pub(super) enum MachineOutcome {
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
    pub(super) method_id: usize,
    pub(super) pc: usize,
}

impl ThrowableTraceFrame {
    pub fn method_id(&self) -> usize {
        self.method_id
    }

    pub fn pc(&self) -> usize {
        self.pc
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ObjectRecord {
    pub(super) id: ObjectId,
    pub(super) class: ClassId,
    // No constructor remains active, and initialized guest references are usable.
    pub(super) construction_complete: bool,
    pub(super) throwable_trace: Option<Box<[ThrowableTraceFrame]>>,
    pub(super) body: ObjectBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GraphicsTarget {
    Image(ObjectId),
    Screen { canvas: ObjectId, lease: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ObjectBody {
    Instance(Vec<Value>),
    PackageInput(package_input::State),
    IntArray(Box<[i32]>),
    ByteArray(Box<[i8]>),
    BooleanArray(Box<[bool]>),
    CharArray(Box<[u16]>),
    ShortArray(Box<[i16]>),
    LongArray(Box<[i64]>),
    FloatArray(Box<[u32]>),
    DoubleArray(Box<[u64]>),
    // Zero is the reserved null ObjectId; all live guest identities are nonzero.
    ReferenceArray(Box<[ObjectId]>),
    String {
        value: JavaString,
        interned: bool,
    },
    StringBuffer(string_buffer::State),
    Image(RasterImage),
    Display {
        midlet: ObjectId,
    },
    Form(form::FormState),
    StringItem(form::ItemState),
    TextField(form::TextFieldState),
    ChoiceGroup(choice::ChoiceGroupState),
    List(list::State),
    Player(media::Player),
    Alert(alert::AlertState),
    RecordStore {
        name: String,
        opens: u32,
    },
    RecordEnumeration(rms_enumeration::State),
    Graphics {
        target: GraphicsTarget,
        state: GraphicsState,
        font: Option<ObjectId>,
    },
    Font(font::FontSpec),
}

pub(super) fn user_instance_field_slots(objects: &[ObjectRecord]) -> Option<usize> {
    objects.iter().try_fold(0usize, |total, object| {
        if matches!(object.class, ClassId::User(_)) {
            total.checked_add(object.instance_fields()?.len())
        } else {
            Some(total)
        }
    })
}

pub(super) fn distinct_objects_mut(
    objects: &mut [ObjectRecord],
    first: usize,
    second: usize,
) -> (&mut ObjectRecord, &mut ObjectRecord) {
    assert_ne!(first, second, "distinct validated heap object kinds");
    if first < second {
        let (before, after) = objects.split_at_mut(second);
        (&mut before[first], &mut after[0])
    } else {
        let (before, after) = objects.split_at_mut(first);
        (&mut after[0], &mut before[second])
    }
}

pub(super) fn object_index(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<usize> {
    objects.find_index(id)
}

pub(super) fn heap_object(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<&ObjectRecord> {
    objects.as_records().get(objects.find_index(id)?)
}

pub(super) fn heap_object_mut(
    objects: &mut (impl super::heap::ObjectLookupMut + ?Sized),
    id: ObjectId,
) -> Option<&mut ObjectRecord> {
    let index = objects.find_index(id)?;
    objects.as_records_mut().get_mut(index)
}

impl ObjectRecord {
    pub(super) fn string_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::String { value, .. } => value.as_units().len() * 2,
            _ => 0,
        }
    }

    pub(super) fn string_buffer_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::StringBuffer(state) => state.capacity * 2,
            _ => 0,
        }
    }

    pub(super) fn image_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::Image(image) => image.surface().pixels().len() * 4,
            _ => 0,
        }
    }

    pub(super) fn instance_fields(&self) -> Option<&[Value]> {
        match &self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&form.fields),
            ObjectBody::List(list) => Some(&list.fields),
            ObjectBody::Alert(alert) => Some(&alert.fields),
            ObjectBody::StringItem(item)
            | ObjectBody::TextField(form::TextFieldState { item, .. })
            | ObjectBody::ChoiceGroup(choice::ChoiceGroupState { item, .. }) => Some(&item.fields),
            _ => None,
        }
    }

    pub(super) fn instance_fields_mut(&mut self) -> Option<&mut [Value]> {
        match &mut self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&mut form.fields),
            ObjectBody::List(list) => Some(&mut list.fields),
            ObjectBody::Alert(alert) => Some(&mut alert.fields),
            ObjectBody::StringItem(item)
            | ObjectBody::TextField(form::TextFieldState { item, .. })
            | ObjectBody::ChoiceGroup(choice::ChoiceGroupState { item, .. }) => {
                Some(&mut item.fields)
            }
            _ => None,
        }
    }

    pub(super) fn array_bytes(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::RecordEnumeration(state) => rms_enumeration::heap_bytes(state),
            _ => Some(self.fixed_array_bytes()),
        }
    }

    pub(super) fn fixed_array_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::StringBuffer(_)
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::List(_)
            | ObjectBody::Player(_)
            | ObjectBody::StringItem(_)
            | ObjectBody::TextField(_)
            | ObjectBody::ChoiceGroup(_)
            | ObjectBody::Alert(_)
            | ObjectBody::RecordStore { .. }
            | ObjectBody::RecordEnumeration(_) => 0,
            ObjectBody::IntArray(values) => values.len() * 4,
            ObjectBody::ByteArray(values) => values.len(),
            ObjectBody::BooleanArray(values) => values.len(),
            ObjectBody::CharArray(values) => values.len() * 2,
            ObjectBody::ShortArray(values) => values.len() * 2,
            ObjectBody::LongArray(values) => values.len() * 8,
            ObjectBody::FloatArray(values) => values.len() * 4,
            ObjectBody::DoubleArray(values) => values.len() * 8,
            ObjectBody::ReferenceArray(values) => values.len() * 8,
        }
    }

    pub(super) fn array_len(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::StringBuffer(_)
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::List(_)
            | ObjectBody::Player(_)
            | ObjectBody::StringItem(_)
            | ObjectBody::TextField(_)
            | ObjectBody::ChoiceGroup(_)
            | ObjectBody::Alert(_)
            | ObjectBody::RecordStore { .. } => None,
            ObjectBody::IntArray(values) => Some(values.len()),
            ObjectBody::ByteArray(values) => Some(values.len()),
            ObjectBody::BooleanArray(values) => Some(values.len()),
            ObjectBody::CharArray(values) => Some(values.len()),
            ObjectBody::ShortArray(values) => Some(values.len()),
            ObjectBody::LongArray(values) => Some(values.len()),
            ObjectBody::FloatArray(values) => Some(values.len()),
            ObjectBody::DoubleArray(values) => Some(values.len()),
            ObjectBody::ReferenceArray(values) => Some(values.len()),
            ObjectBody::RecordEnumeration(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MonitorRecord {
    pub(super) owner_thread: Option<u64>,
    pub(super) reentry_count: u32,
    pub(super) entry_queue: VecDeque<u64>,
}

pub(super) const ACC_SYNCHRONIZED: u16 = 0x0020;

pub(super) fn is_synchronized_instance(method: &MethodProgram) -> bool {
    (matches!(method.owner, ClassId::User(_)) || string_buffer::uses_implicit_monitor(method))
        && !method.is_static
        && method.access_flags & ACC_SYNCHRONIZED != 0
}

pub(super) fn resolve_instance_target(
    program: &IntProgram,
    site: &CallSiteProgram,
    receiver_class: ClassId,
) -> Option<usize> {
    site.target_for(receiver_class)
        .filter(|target| program.methods.get(*target).is_some())
}

pub(super) struct SchedulerInstructionContext<'a, 'services> {
    pub(super) thread_id: u64,
    pub(super) current_thread: Option<ObjectId>,
    pub(super) contexts: &'a [SchedulerContext],
    /// True only for claims that remain explicit after subtracting active
    /// synchronized-method frames for this context.
    pub(super) owns_monitor: bool,
    pub(super) monitors: &'a mut [Option<MonitorRecord>],
    pub(super) active_monitors: &'a mut Vec<usize>,
    pub(super) next_timer_sequence: &'a mut u64,
    pub(super) session_services: Option<&'services mut dyn SessionServiceHandler>,
}

impl<'context, 'services> SchedulerInstructionContext<'context, 'services> {
    pub(super) fn reborrowed_session_services<'borrow>(
        &'borrow mut self,
    ) -> Option<&'borrow mut (dyn SessionServiceHandler + 'borrow)>
    where
        'services: 'borrow,
    {
        match self.session_services.as_mut() {
            Some(services) => Some(&mut **services),
            None => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PendingHostCall {
    pub(super) operation: HostOperation,
    pub(super) argument: i32,
    pub(super) sequence: u64,
    pub(super) caller_method: usize,
    pub(super) call_site_pc: usize,
    pub(super) continuation_pc: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HostBindingState {
    Unbound,
    Bound {
        owner: HostIdentity,
        activation: HostIdentity,
    },
    Retired,
}

impl HostBindingState {
    pub(super) fn request(self, pending: PendingHostCall) -> Option<HostRequest> {
        let Self::Bound { owner, activation } = self else {
            return None;
        };
        Some(HostRequest {
            token: HostToken {
                owner,
                activation,
                sequence: pending.sequence,
            },
            operation: pending.operation,
            argument: pending.argument,
        })
    }

    pub(super) fn for_restore(
        self,
        has_pending: bool,
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<Self, CheckpointError> {
        match self {
            Self::Bound {
                owner,
                activation: old,
            } => {
                let provider = provider.ok_or(CheckpointError::IdentityReservationRequired)?;
                let activation = provider
                    .reserve_activation(owner)
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                if activation == old {
                    return Err(CheckpointError::IdentityCollision);
                }
                Ok(Self::Bound { owner, activation })
            }
            Self::Unbound if has_pending => {
                let provider = provider.ok_or(CheckpointError::IdentityReservationRequired)?;
                let owner = provider
                    .reserve_owner()
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                let activation = provider
                    .reserve_activation(owner)
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                Ok(Self::Bound { owner, activation })
            }
            Self::Unbound => Ok(Self::Unbound),
            Self::Retired => Err(CheckpointError::TargetRetired),
        }
    }
}

/// A bounded guest machine and its current host-callback authority.
///
/// This type intentionally does not implement [`Clone`]. An explicit detached
/// logical fork is available through [`IntMachine::fork_detached`].
///
/// ```compile_fail
/// use kilox::execution::IntMachine;
///
/// fn requires_clone<T: Clone>() {}
/// requires_clone::<IntMachine>();
/// ```
pub(super) const CALL_SITE_MAY_HTTP: u8 = 1 << 0;
pub(super) const CALL_SITE_MAY_BYTE_IO: u8 = 1 << 1;

#[derive(Debug)]
pub struct IntMachine {
    pub(super) program: IntProgram,
    pub(super) hot_methods: std::sync::Arc<[hot_ops::HotMethod]>,
    pub(super) uses_media: bool,
    pub(super) uses_byte_io: bool,
    pub(super) incomplete_cleanup_always: bool,
    pub(super) call_site_flags: Vec<u8>,
    pub(super) frames: Vec<IntFrame>,
    pub(super) frame_scratch: Vec<(Vec<Value>, Vec<Option<Value>>)>,
    pub(super) has_synchronized_instance_methods: bool,
    pub(super) exited_sync_receivers: Vec<ObjectId>,
    pub(super) objects: super::heap::ObjectHeap,
    pub(super) string_bytes: usize,
    pub(super) string_buffer_bytes: usize,
    pub(super) image_bytes: usize,
    pub(super) fixed_array_bytes: usize,
    pub(super) record_enumeration_count: usize,
    pub(super) player_objects: Vec<ObjectId>,
    pub(super) literal_string_ids: Vec<Option<ObjectId>>,
    pub(super) user_instance_field_slots_total: Option<(usize, usize)>,
    pub(super) heap_limits: MidletHeapLimits,
    pub(super) out_of_memory: Option<ObjectId>,
    pub(super) next_object_id: u64,
    // Lower bound on the ID of any incomplete construction. IDs only become
    // incomplete when allocated, and compaction preserves their order.
    pub(super) incomplete_scan_from: u64,
    // True after collection planning proved no incomplete objects are orphaned,
    // cleared whenever VM state drops references or allocates outside `Op::AllocateObject`.
    pub(super) incomplete_clean: bool,
    pub(super) static_fields: Vec<Value>,
    pub(super) class_initialization: class_init::States,
    pub(super) user_class_initialized: Vec<bool>,
    pub(super) has_pending_class_init: bool,
    pub(super) has_erroneous_class_init: bool,
    pub(super) outcome: MachineOutcome,
    pub(super) pending_host_call: Option<PendingHostCall>,
    pub(super) next_request_sequence: u64,
    pub(super) host_binding: HostBindingState,
    pub(super) ui: Option<ui::UiState>,
    pub(super) host_object_scope: u64,
    pub(super) m3g_runtime: Option<natives::m3g::M3gRuntime>,
    pub(super) renderer_3d: Option<natives::Renderer3dSlot>,
}

impl PartialEq for IntMachine {
    fn eq(&self, other: &Self) -> bool {
        self.program == other.program
            && self.frames == other.frames
            && self.objects == other.objects
            && self.heap_limits == other.heap_limits
            && self.next_object_id == other.next_object_id
            && self.static_fields == other.static_fields
            && self.class_initialization == other.class_initialization
            && self.outcome == other.outcome
            && self.pending_host_call == other.pending_host_call
            && self.next_request_sequence == other.next_request_sequence
            && self.host_binding == other.host_binding
            && self.ui == other.ui
    }
}

impl Eq for IntMachine {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Completed a collection safepoint without executing or advancing an instruction.
    GarbageCollected {
        objects: usize,
    },
    Advanced {
        next_pc: usize,
    },
    /// Internal scheduler result: monitorenter remains at its original PC.
    MonitorBlocked(ObjectId),
    ClassInitializationBlocked(u16),
    TimerBlocked {
        deadline: u64,
        sequence: u64,
    },
    HostRequested(HostRequest),
    AwaitingHost,
    HostPrecondition(HostPreconditionFailure),
    HostTerminated(HostTerminalOutcome),
    AlreadyHostTerminated(HostTerminalOutcome),
    Returned(i32),
    AlreadyReturned(i32),
    Failed(ExecutionError),
    AlreadyFailed(ExecutionError),
    Uncaught(ObjectId),
    AlreadyUncaught(ObjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerTerminalOutcome {
    Returned(i32),
    ReturnedVoid,
    Uncaught(ObjectId),
    HostTerminated(HostTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerThreadState {
    Ready,
    Running,
    /// Waiting in this object's entry queue; the context will retry monitorenter.
    BlockedOnMonitor(ObjectId),
    /// Waiting for a Canvas serviceRepaints call to complete.
    WaitingForRepaints(ObjectId),
    WaitingForClassInitialization(u16),
    WaitingForTimer {
        deadline: u64,
    },
    WaitingForHost,
    Terminated(SchedulerTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerFailure {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: ExecutionError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerHostPrecondition {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: HostPreconditionFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerStep {
    /// Global collection leaves guest PCs, virtual time and the selected quantum unchanged.
    GarbageCollected {
        objects: usize,
    },
    Advanced {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Returned {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        value: i32,
    },
    ReturnedVoid {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Uncaught {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: HostObjectHandle,
    },
    /// Contended monitorenter blocked this context without consuming its operand or PC.
    MonitorBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: ObjectId,
    },
    ClassInitializationBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        class_index: u16,
    },
    TimerBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        deadline: u64,
    },
    HostRequested {
        thread_id: u64,
        request: HostRequest,
    },
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
    ExecutionFailed(SchedulerFailure),
    AlreadyFailed(SchedulerFailure),
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerRunStop {
    BudgetExhausted,
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
    ExecutionFailed(SchedulerFailure),
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerActivationError {
    InvalidRoot,
    InvalidReceiver,
    UnpreparedCallback,
    InvalidArgument,
    RootStillActive,
    ExecutionFailed,
    FrameLimit,
    IdExhausted,
    AllocationFailed,
    Paused,
    ContextLimit,
    InvalidContext,
    ContextStillActive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SchedulerContext {
    pub(super) id: u64,
    pub(super) root_method: usize,
    pub(super) guest_thread: Option<ObjectId>,
    pub(super) implicit_thread: Option<ObjectId>,
    pub(super) frames: Vec<IntFrame>,
    pub(super) blocked: Option<SchedulerBlock>,
    pub(super) terminal: Option<SchedulerTerminalOutcome>,
    pub(super) pending_sync_entry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SchedulerBlock {
    Monitor(ObjectId),
    ObjectWait {
        object: ObjectId,
        saved_reentry: u32,
        deadline: Option<u64>,
        sequence: u64,
    },
    ObjectWaitReacquire {
        object: ObjectId,
        saved_reentry: u32,
    },
    ThreadJoin {
        thread: ObjectId,
        deadline: Option<u64>,
        sequence: u64,
    },
    ServiceRepaints(ObjectId),
    ClassInitialization(u16),
    Timer {
        deadline: u64,
        sequence: u64,
    },
    Host(PendingHostCall),
}

/// Deterministic equal-priority scheduler for a single shared program and heap.
#[derive(Debug)]
pub struct SchedulerMachine {
    pub(super) engine: IntMachine,
    pub(super) contexts: Vec<SchedulerContext>,
    pub(super) monitors: Vec<Option<MonitorRecord>>,
    pub(super) active_monitors: Vec<usize>,
    pub(super) has_class_init_waiters: bool,
    pub(super) ready: VecDeque<u64>,
    pub(super) selected: Option<u64>,
    pub(super) quantum: u8,
    pub(super) remaining_quantum: u8,
    pub(super) priority_skips: BTreeMap<u64, u16>,
    pub(super) next_thread_id: u64,
    pub(super) next_timer_sequence: u64,
    pub(super) ui_foreground_override: Option<bool>,
    pub(super) failure: Option<SchedulerFailure>,
}

impl PartialEq for SchedulerMachine {
    fn eq(&self, other: &Self) -> bool {
        self.engine == other.engine
            && self.contexts == other.contexts
            && self.monitors == other.monitors
            && self.ready == other.ready
            && self.selected == other.selected
            && self.remaining_quantum == other.remaining_quantum
            && self.next_thread_id == other.next_thread_id
            && self.next_timer_sequence == other.next_timer_sequence
            && self.ui_foreground_override == other.ui_foreground_override
            && self.failure == other.failure
    }
}

impl Eq for SchedulerMachine {}

impl IntMachine {
    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3. Replaces any previously installed backend.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.renderer_3d = Some(natives::Renderer3dSlot::new(renderer));
    }
}

impl SchedulerMachine {
    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.engine.set_renderer_3d(renderer);
    }

    /// Transfers an installed host 3D backend across a checkpoint restore and
    /// discards any stale backend caches.
    pub fn preserve_renderer_3d_from(&mut self, previous: &mut Self) {
        if let Some(mut renderer) = previous.engine.renderer_3d.take() {
            renderer.invalidate_caches();
            self.engine.renderer_3d = Some(renderer);
        }
    }
}

pub(super) fn reference_identity(value: Value) -> Option<ObjectId> {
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

pub(super) fn promote_reference(stack: &mut [Value], id: ObjectId) {
    for value in stack {
        if *value == Value::UninitializedObject(id) {
            *value = Value::Object(id);
        }
    }
}

pub(super) fn promote_frame_reference(frame: &mut IntFrame, id: ObjectId) {
    promote_reference(&mut frame.stack, id);
    for local in frame.locals.iter_mut().flatten() {
        if *local == Value::UninitializedObject(id) {
            *local = Value::Object(id);
        }
    }
}
