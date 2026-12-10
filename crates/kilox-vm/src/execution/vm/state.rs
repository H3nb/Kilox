// SPDX-License-Identifier: GPL-3.0-only

use super::*;

mod object;
mod scheduler;
mod value;

pub(in crate::execution) use object::{
    distinct_objects_mut, heap_object, heap_object_mut, object_index, resolve_instance_target,
    user_instance_field_slots, uses_implicit_monitor, GraphicsTarget, MonitorRecord, ObjectBody,
    ObjectRecord,
};
pub use scheduler::{
    SchedulerActivationError, SchedulerFailure, SchedulerHostPrecondition, SchedulerMachine,
    SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState,
};
pub(in crate::execution) use scheduler::{
    SchedulerBlock, SchedulerContext, SchedulerInstructionContext,
};
#[allow(unused_imports)]
pub(in crate::execution) use value::{
    default_value, invalidate_runtime_local_word, promote_frame_reference, promote_reference,
    reference_identity, runtime_value_assignable, store_runtime_local, MachineOutcome,
};
pub use value::{ExecutionError, HostObjectHandle, IntFrame, ObjectId, ThrowableTraceFrame, Value};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct PendingHostCall {
    pub(in crate::execution) operation: HostOperation,
    pub(in crate::execution) argument: i32,
    pub(in crate::execution) sequence: u64,
    pub(in crate::execution) caller_method: usize,
    pub(in crate::execution) call_site_pc: usize,
    pub(in crate::execution) continuation_pc: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum HostBindingState {
    Unbound,
    Bound {
        owner: HostIdentity,
        activation: HostIdentity,
    },
    Retired,
}

impl HostBindingState {
    pub(in crate::execution) fn request(self, pending: PendingHostCall) -> Option<HostRequest> {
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
pub(in crate::execution) const CALL_SITE_MAY_HTTP: u8 = 1 << 0;
pub(in crate::execution) const CALL_SITE_MAY_BYTE_IO: u8 = 1 << 1;

#[derive(Debug)]
pub struct IntMachine {
    pub(in crate::execution) program: IntProgram,
    pub(in crate::execution) hot_methods: std::sync::Arc<[hot_ops::HotMethod]>,
    pub(in crate::execution) uses_byte_io: bool,
    pub(in crate::execution) incomplete_cleanup_always: bool,
    pub(in crate::execution) call_site_flags: Vec<u8>,
    pub(in crate::execution) frames: Vec<IntFrame>,
    pub(in crate::execution) frame_scratch: Vec<(Vec<Value>, Vec<Option<Value>>)>,
    pub(in crate::execution) has_synchronized_methods: bool,
    pub(in crate::execution) exited_method_monitors: Vec<ObjectId>,
    pub(in crate::execution) objects: super::heap::ObjectHeap,
    pub(in crate::execution) string_bytes: usize,
    pub(in crate::execution) image_bytes: usize,
    pub(in crate::execution) fixed_array_bytes: usize,
    pub(in crate::execution) literal_string_ids: Vec<Option<ObjectId>>,
    pub(in crate::execution) user_instance_field_slots_total: Option<(usize, usize)>,
    pub(in crate::execution) heap_limits: MidletHeapLimits,
    pub(in crate::execution) out_of_memory: Option<ObjectId>,
    pub(in crate::execution) next_object_id: u64,
    // Lower bound on the ID of any incomplete construction. IDs only become
    // incomplete when allocated, and compaction preserves their order.
    pub(in crate::execution) incomplete_scan_from: u64,
    // True after collection planning proved no incomplete objects are orphaned,
    // cleared whenever VM state drops references or allocates outside `Op::AllocateObject`.
    pub(in crate::execution) incomplete_clean: bool,
    pub(in crate::execution) static_fields: Vec<Value>,
    pub(in crate::execution) class_initialization: class_init::States,
    pub(in crate::execution) user_class_initialized: Vec<bool>,
    pub(in crate::execution) has_pending_class_init: bool,
    pub(in crate::execution) has_erroneous_class_init: bool,
    pub(in crate::execution) outcome: MachineOutcome,
    pub(in crate::execution) pending_host_call: Option<PendingHostCall>,
    pub(in crate::execution) next_request_sequence: u64,
    pub(in crate::execution) host_binding: HostBindingState,
    pub(in crate::execution) host_object_scope: u64,
    pub(in crate::execution) gc_collections: u64,
    pub(in crate::execution) gc_reclaimed_objects: u64,
    pub(in crate::execution) trace: Option<trace::DiagnosticTrace>,
    pub(in crate::execution) profile: Box<dyn VmProfile>,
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

impl IntMachine {
    pub(in crate::execution) fn midp_profile(&self) -> Option<&MidpProfileState> {
        self.profile.as_any().downcast_ref()
    }

    /// Returns the MIDP profile state, installing a default one when the
    /// machine currently runs without a profile (pure CLDC preparation).
    pub(in crate::execution) fn midp_profile_mut(&mut self) -> &mut MidpProfileState {
        if self
            .profile
            .as_any()
            .downcast_ref::<MidpProfileState>()
            .is_none()
        {
            self.profile = Box::new(MidpProfileState::default());
        }
        match self.profile.as_any_mut().downcast_mut::<MidpProfileState>() {
            Some(state) => state,
            // Unreachable: a non-MIDP profile was replaced above. Leak a
            // detached default rather than panicking on this total API.
            None => Box::leak(Box::new(MidpProfileState::default())),
        }
    }

    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3. Replaces any previously installed backend.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.midp_profile_mut().renderer_3d = Some(natives::Renderer3dSlot::new(renderer));
    }
}

impl SchedulerMachine {
    pub(in crate::execution) fn foreground_override(&self) -> Option<bool> {
        self.engine
            .midp_profile()
            .and_then(|state| state.ui_foreground_override)
    }

    pub(in crate::execution) fn set_foreground_override(&mut self, value: Option<bool>) {
        self.engine.midp_profile_mut().ui_foreground_override = value;
    }

    /// Installs a host-provided 3D rendering backend shared by M3G, OpenGL ES 1.1,
    /// and Mascot Capsule v3.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.engine.set_renderer_3d(renderer);
    }
}
