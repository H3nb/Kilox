// SPDX-License-Identifier: GPL-3.0-only
//! Core Java ME bytecode verification, heap/GC, dual-path interpreter,
//! cooperative scheduler, and subsystem native bindings.
//! Grounded in JVMS Second Edition §§3.6, 3.6.5, 3.9, 3.10, 4.7.3, 4.9.2, 4.9.4,
//! 5.5 and chapter 6.

#[doc(hidden)]
pub mod cldc;
#[doc(hidden)]
pub mod natives;
#[doc(hidden)]
pub mod profile_native;
#[doc(hidden)]
pub mod snapshot;
#[doc(hidden)]
pub mod vm;

#[cfg(test)]
#[path = "../tests/unit/interpreter_parity.rs"]
mod interpreter_parity;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_hot.rs"]
mod interpreter_parity_hot;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_s6a.rs"]
mod interpreter_parity_s6a;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_s6b.rs"]
mod interpreter_parity_s6b;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_s6c.rs"]
mod interpreter_parity_s6c;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_s6d.rs"]
mod interpreter_parity_s6d;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity_static_leaf.rs"]
mod interpreter_parity_static_leaf;
#[cfg(test)]
#[path = "../tests/unit/execution.rs"]
mod tests;

pub use snapshot::{
    read_activation_error, read_object_id, read_scheduler_failure_unchecked,
    write_activation_error, write_object_id, write_scheduler_failure, StagedSchedulerSnapshot,
};
pub use vm::{
    last_prepare_error_detail, last_runtime_error_detail, supported_standard_classes,
    ApplicationNotification, CallbackArgument, CallbackEntry, ClasslibBundle, ExecutionError,
    ExecutionStats, HeapObjectDetail, HeapObjectKind, HeapObjectSummary, HostBindingError,
    HostEventError, HostIdentity, HostIdentityError, HostIdentityProvider, HostObjectHandle,
    HostOperation, HostPreconditionFailure, HostRequest, HostTerminalOutcome, HostToken,
    InspectError, InspectedField, InspectedValue, IntFrame, IntMachine, IntProgram,
    MidletHeapLimits, MidletHeapProfile, ObjectId, OwnedCallbackArgument, PackageProgramError,
    PrepareError, PrepareErrorKind, PrimitiveScanHit, PrimitiveScanQuery, PrimitiveValue,
    ReferenceProgramError, SchedulerActivationError, SchedulerFailure, SchedulerHostPrecondition,
    SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
    SchedulerThreadState, SessionCallOutcome, SessionService, SessionServiceHandler, SlotTag,
    StaticFieldEntry, Step, ThreadStack, ThrowableTraceFrame, TraceCategory, TraceEvent, TraceMask,
    Value, WatchAddress, DEFAULT_TRACE_CAPACITY,
};

// Host policy: one run call cannot monopolize the caller indefinitely.
pub const MAX_RUN_STEPS: usize = 65_536;
pub const DEFAULT_HEAP_OBJECT_RECORDS: usize = 64;
pub const EXPANDED_MIDLET_HEAP_OBJECT_RECORDS: usize = 256;
pub const LARGE_MIDLET_HEAP_OBJECT_RECORDS: usize = 32_768;
pub const LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS: usize = 262_144;
pub const MAX_VIRTUAL_NANOS: u64 = i64::MAX as u64;
pub const MIDLET_SCHEDULER_QUANTUM: u8 = 255;

#[doc(hidden)]
pub use vm::ProfileFactory;
