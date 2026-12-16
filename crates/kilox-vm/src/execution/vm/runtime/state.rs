// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[path = "state/object.rs"]
mod object;
#[path = "state/scheduler.rs"]
mod scheduler;
#[path = "state/thread_stack.rs"]
mod thread_stack;
#[path = "state/value.rs"]
mod value;

pub use object::{
    decode_double_field, decode_field_kind, decode_field_value, decode_float_field,
    decode_int_field, decode_long_field, decode_ref_field, decode_ref_value, distinct_objects_mut,
    encode_double_field, encode_field_value, encode_float_field, encode_int_field,
    encode_long_field, encode_ref_field, encode_ref_value, heap_object, heap_object_mut,
    object_index, profile_handle, resolve_instance_target, user_instance_field_slots,
    uses_implicit_monitor, FieldStorageKind, GraphicsTarget, MonitorRecord, ObjectBody,
    ObjectRecord,
};
pub use scheduler::{
    ExecutionStats, SchedulerActivationError, SchedulerFailure, SchedulerHostPrecondition,
    SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
    SchedulerThreadState,
};
pub use scheduler::{SchedulerBlock, SchedulerContext, SchedulerInstructionContext};
pub use thread_stack::{
    decode_slot_value, encode_slot_value, invalidate_local_word, live_stack_len,
    push_explicit_frame_into, write_field_slot, SlotTag, ThreadStack, MAX_THREAD_STACK_SLOTS,
};
pub use value::{default_value, reference_identity, runtime_value_assignable, MachineOutcome};
pub use value::{ExecutionError, HostObjectHandle, IntFrame, ObjectId, ThrowableTraceFrame, Value};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingHostCall {
    pub operation: HostOperation,
    pub argument: i32,
    pub sequence: u64,
    pub caller_method: usize,
    pub call_site_pc: usize,
    pub continuation_pc: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostBindingState {
    Unbound,
    Bound {
        owner: HostIdentity,
        activation: HostIdentity,
    },
    Retired,
}

impl HostBindingState {
    pub fn request(self, pending: PendingHostCall) -> Option<HostRequest> {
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
}

pub const CALL_SITE_MAY_PROFILE: u8 = 1 << 0;
pub const CALL_SITE_MAY_BYTE_IO: u8 = 1 << 1;

/// Derived 1-entry monomorphic inline cache for polymorphic virtual/interface
/// call sites. Excluded from `PartialEq`, snapshots, and `layout_digest()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct CallSiteIc {
    receiver: Option<ClassId>,
    target: u32,
}

impl CallSiteIc {
    pub const EMPTY: Self = Self {
        receiver: None,
        target: 0,
    };

    #[inline(always)]
    pub fn lookup(self, receiver_class: ClassId) -> Option<usize> {
        (self.receiver == Some(receiver_class)).then_some(self.target as usize)
    }

    #[inline(always)]
    pub fn update(&mut self, receiver_class: ClassId, target: usize) {
        if let Ok(target) = u32::try_from(target) {
            self.receiver = Some(receiver_class);
            self.target = target;
        }
    }
}

/// A bounded guest machine and its current host-callback authority.
///
/// Ownership can move to another thread.
///
/// ```
/// use kilox_vm::execution::IntMachine;
///
/// fn requires_send<T: Send>() {}
/// requires_send::<IntMachine>();
/// ```
///
/// This type intentionally does not implement [`Clone`]. An explicit detached
/// logical fork is available through [`IntMachine::fork_detached`].
///
/// ```compile_fail,E0277
/// use kilox_vm::execution::IntMachine;
///
/// fn requires_clone<T: Clone>() {}
/// requires_clone::<IntMachine>();
/// ```
#[derive(Debug)]
pub struct IntMachine {
    pub program: IntProgram,
    pub hot_methods: std::sync::Arc<[std::sync::OnceLock<reg_ir::CompiledMethod>]>,
    pub call_site_ic: Vec<CallSiteIc>,
    pub gc_scratch: gc::GcScratch,
    pub uses_byte_io: bool,
    pub incomplete_cleanup_always: bool,
    pub call_site_flags: Vec<u8>,
    pub frames: Vec<IntFrame>,
    pub thread_stack: ThreadStack,
    pub has_synchronized_methods: bool,
    pub exited_method_monitors: Vec<ObjectId>,
    pub objects: super::heap::ObjectHeap,
    pub string_bytes: usize,
    pub image_bytes: usize,
    pub fixed_array_bytes: usize,
    pub literal_string_ids: Vec<Option<ObjectId>>,
    pub user_instance_field_slots_total: Option<(usize, usize)>,
    pub heap_limits: MidletHeapLimits,
    pub out_of_memory: Option<ObjectId>,
    pub next_object_id: u64,
    // Lower bound on the ID of any incomplete construction. IDs only become
    // incomplete when allocated, and compaction preserves their order.
    pub incomplete_scan_from: u64,
    // True after collection planning proved no incomplete objects are orphaned,
    // cleared whenever VM state drops references or allocates outside `Op::AllocateObject`.
    pub incomplete_clean: bool,
    pub static_fields: Vec<Value>,
    pub class_initialization: class_init::States,
    pub user_class_initialized: Vec<bool>,
    pub has_pending_class_init: bool,
    pub has_erroneous_class_init: bool,
    pub outcome: MachineOutcome,
    pub pending_host_call: Option<PendingHostCall>,
    pub next_request_sequence: u64,
    pub host_binding: HostBindingState,
    pub host_object_scope: u64,
    pub gc_collections: u64,
    pub gc_reclaimed_objects: u64,
    pub trace: Option<trace::DiagnosticTrace>,
    pub profile: Box<dyn VmProfile>,
}

impl PartialEq for IntMachine {
    fn eq(&self, other: &Self) -> bool {
        let live_len = live_stack_len(&self.frames);
        self.program == other.program
            && self.frames == other.frames
            && self.thread_stack.active_eq(&other.thread_stack, live_len)
            && self.objects == other.objects
            && self.heap_limits == other.heap_limits
            && self.next_object_id == other.next_object_id
            && self.static_fields == other.static_fields
            && self.class_initialization == other.class_initialization
            && self.outcome == other.outcome
            && self.pending_host_call == other.pending_host_call
            && self.next_request_sequence == other.next_request_sequence
            && self.host_binding == other.host_binding
            && self.profile.state_eq(other.profile.as_ref())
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

impl SchedulerMachine {
    pub fn foreground_override(&self) -> Option<bool> {
        self.engine.profile.foreground_override()
    }

    pub fn set_foreground_override(&mut self, value: Option<bool>) {
        self.engine.profile.set_foreground_override(value);
    }

    /// Installs the host-provided rendering backend for the active profile.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.engine.profile.set_renderer_3d(renderer);
    }
}
