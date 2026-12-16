// SPDX-License-Identifier: GPL-3.0-only
//! Core CLDC 1.0/1.1 virtual machine engine: verifier, bytecode preparation,
//! heap/GC, dual-path interpreter, cooperative thread scheduler, monitors,
//! and runtime inspection.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

pub use super::cldc::{
    boxed_integral, byte_input, byte_io, double_text, java_thread, math, package_input, reader,
    standard_streams, strings, system, writer, IoCall, MathCall, StringCall, StringConstructor,
    StringFault, SystemCall, ThreadCall, ThreadConstructor,
};
use super::natives;
use super::{
    DEFAULT_HEAP_OBJECT_RECORDS, EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
    LARGE_MIDLET_HEAP_OBJECT_RECORDS,
};
use super::{MAX_RUN_STEPS, MAX_VIRTUAL_NANOS};
use crate::archive::{ArchiveError, PackageArchive};
use crate::class_library::string::JavaString;
use crate::classfile::{
    is_supported_version, parse_class, ClassFile, Code, Constant, Member, ParseError,
};

// Keep module paths stable while grouping the source files by responsibility.
#[path = "vm/interp/array_access.rs"]
mod array_access;
#[path = "vm/load/bundle.rs"]
mod bundle;
#[path = "vm/interp/bytecode.rs"]
mod bytecode;
#[path = "vm/load/callback_resolution.rs"]
mod callback_resolution;
#[path = "vm/interp/checked_exception.rs"]
pub mod checked_exception;
#[path = "vm/load/class_env.rs"]
mod class_env;
#[path = "vm/runtime/class_init.rs"]
pub mod class_init;
#[path = "vm/interp/class_reflection.rs"]
pub mod class_reflection;
#[path = "vm/load/class_refs.rs"]
mod class_refs;
#[path = "vm/load/classlib.rs"]
mod classlib;
#[path = "vm/debug/diagnostics.rs"]
pub mod diagnostics;
#[path = "vm/runtime/gc.rs"]
pub mod gc;
#[path = "vm/runtime/heap.rs"]
pub mod heap;
#[path = "vm/runtime/heap_limits.rs"]
mod heap_limits;
#[path = "vm/interp/hot_calls.rs"]
mod hot_calls;
#[path = "vm/interp/hot_helpers.rs"]
mod hot_helpers;
#[path = "vm/interp/hot_static.rs"]
mod hot_static;
#[path = "vm/debug/inspect.rs"]
mod inspect;
#[path = "vm/interp/interpreter.rs"]
mod interpreter;
#[path = "vm/load/lazy_link.rs"]
pub mod lazy_link;
#[path = "vm/load/member_names.rs"]
mod member_names;
#[path = "vm/runtime/monitors.rs"]
mod monitors;
#[path = "vm/interp/multi_array.rs"]
mod multi_array;
#[path = "vm/interp/native_fault.rs"]
mod native_fault;
#[path = "vm/interp/object_methods.rs"]
pub mod object_methods;
#[path = "vm/runtime/out_of_memory.rs"]
pub mod out_of_memory;
#[path = "vm/load/prepare.rs"]
mod prepare;
#[path = "vm/runtime/profile.rs"]
mod profile;
#[path = "vm/interp/profile_call.rs"]
mod profile_call;
#[path = "vm/debug/program_inspection.rs"]
mod program_inspection;
#[path = "vm/interp/reference.rs"]
pub mod reference;
#[path = "vm/interp/reg_ir.rs"]
pub mod reg_ir;
#[path = "vm/interp/reg_loop.rs"]
mod reg_loop;
#[path = "vm/runtime/scheduler.rs"]
mod scheduler;
#[path = "vm/load/stack_map.rs"]
pub mod stack_map;
#[path = "vm/runtime/state.rs"]
mod state;
#[path = "vm/interp/switch.rs"]
mod switch;
#[path = "vm/runtime/thread_scheduler.rs"]
mod thread_scheduler;
#[path = "vm/debug/trace.rs"]
pub mod trace;
#[path = "vm/runtime/types.rs"]
mod types;
#[path = "vm/load/verify.rs"]
mod verify;

use bundle::*;
use bytecode::*;
use callback_resolution::prepared_callback;
use class_env::*;
pub use class_reflection::ClassCall;
use heap_limits::test_heap_limits;
use interpreter::*;
pub use member_names::method_name_kind;
use member_names::*;
use prepare::*;
use program_inspection::uses_strings;
pub(crate) use state::CallSiteIc;
use state::*;
pub use state::{default_value, user_instance_field_slots, PendingHostCall};
use switch::SwitchProgram;
pub use types::*;
use verify::*;

// Public VM API re-exported through `crate::execution`.
pub use class_env::IntProgram;
pub use classlib::ClasslibBundle;
pub use diagnostics::{last_prepare_error_detail, last_runtime_error_detail};
pub use heap_limits::{MidletHeapLimits, MidletHeapProfile};
pub use inspect::{
    HeapObjectDetail, HeapObjectKind, HeapObjectSummary, InspectError, InspectedField,
    InspectedValue, PrimitiveScanHit, PrimitiveScanQuery, PrimitiveValue, StaticFieldEntry,
    WatchAddress,
};
pub use program_inspection::supported_standard_classes;
pub use state::{
    ExecutionError, ExecutionStats, HostObjectHandle, IntFrame, IntMachine, ObjectId,
    SchedulerActivationError, SchedulerFailure, SchedulerHostPrecondition, SchedulerMachine,
    SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, SlotTag, Step,
    ThreadStack, ThrowableTraceFrame, Value,
};
pub use trace::{TraceCategory, TraceEvent, TraceMask, DEFAULT_TRACE_CAPACITY};
pub use types::{
    ApplicationNotification, CallbackArgument, CallbackEntry, HostBindingError, HostEventError,
    HostIdentity, HostIdentityError, HostIdentityProvider, HostOperation, HostPreconditionFailure,
    HostRequest, HostTerminalOutcome, HostToken, OwnedCallbackArgument, PackageProgramError,
    PrepareError, PrepareErrorKind, ReferenceProgramError, SessionCallOutcome, SessionService,
    SessionServiceHandler,
};

// Internal VM contracts exposed to sibling execution subsystems (`cldc`, `midp_*`, `snapshot`, `natives`).
pub use bundle::{
    build_class_environment, prepare_bundle_program, prepare_bundle_program_with_classlibs,
};
pub use bundle::{
    enqueue_bundle_method, inherit_bootstrap_fields, rebuild_instance_layouts, BundleMethodQueue,
};
pub use bytecode::ArrayKind;
pub use bytecode::ClassId;
#[allow(unused_imports)]
pub use bytecode::{};
pub use bytecode::{Comparison, DeferredTrap, Op};
pub use callback_resolution::prepared_callback as vm_prepared_callback;
pub use class_env::{
    error, is_host_callback_access, parameter_local_slots, reject_protected_guest_call,
    resolve_symbolic_method, select_class_implementation, CallKind, CallSiteProgram,
    ClassEnvironment, ClassInfo, ExceptionHandlerProgram, FieldConstantValue, FieldProgram,
    Instruction, MethodDeclaration, MethodProgram, ReturnType, ValueType,
};
pub use class_refs::references;
pub use interpreter::{double_result, float_result};
pub use native_fault::NativeFault;
pub use prepare::{
    field_reference, method_reference, parse_reference_descriptor_in, referenced_class_name,
};
pub use profile::NoProfile;
pub use profile::ProfileFactory;
pub use profile::{
    ApplicationCallStage, DeferredBundleMethods, MarkRoot, ProfileBootstrap, ProfileCallDispatcher,
    ProfileEventPump, ProfileSnapshotPrepare, ProfileSnapshotSection, SnapshotEncodeContext,
    SnapshotStageContext, StagedProfileSnapshot, VmProfile,
};
pub use profile_call::{
    ProfileCallId, ProfileCallSignature, ProfileCallSpec, ProfileMethodConstraint,
};
pub use program_inspection::program_references_class as vm_program_references_class;
pub use state::{
    decode_double_field, decode_field_kind, decode_field_value, decode_float_field,
    decode_int_field, decode_long_field, decode_ref_field, decode_ref_value, decode_slot_value,
    distinct_objects_mut, encode_double_field, encode_field_value, encode_float_field,
    encode_int_field, encode_long_field, encode_ref_field, encode_ref_value, encode_slot_value,
    heap_object, heap_object_mut, live_stack_len, object_index, profile_handle,
    push_explicit_frame_into, FieldStorageKind, GraphicsTarget, HostBindingState, MachineOutcome,
    MonitorRecord, ObjectBody, ObjectRecord, SchedulerBlock, SchedulerContext,
    SchedulerInstructionContext, MAX_THREAD_STACK_SLOTS,
};
pub use types::{next_host_object_scope, BundleMode};
pub use verify::{bootstrap_super_constructor, ensure_runtime_exception_constructor};

pub(in crate::execution) fn prepare_invariant(pc: usize, message: &'static str) -> PrepareError {
    error(pc, PrepareErrorKind::InternalInvariant(message))
}

const MAX_CLASS_INPUT_BYTES: usize = 512 * 1024;
const MAX_CODE: usize = 4096;
pub(super) const MAX_MIDLET_CODE: usize = 65_535;
const MAX_STACK: usize = 64;
const MAX_MIDLET_STACK: usize = 256;
const MAX_LEGACY_LOCALS: usize = 64;
const MAX_TYPED_LOCALS: usize = 512;
// JVMS §4.3.3 counts category-2 parameters twice and includes the receiver.
const MAX_PARAMETER_SLOTS: usize = 255;
pub const MAX_FRAMES: usize = 512;
const MAX_METHODS: usize = 64;
pub const MAX_OBJECTS: usize = DEFAULT_HEAP_OBJECT_RECORDS;
pub const MAX_ARRAY_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
pub(super) const SYSTEM_CLASS_NAME: &[u8] = b"java/lang/System";
const SYSTEM_ARRAYCOPY_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;ILjava/lang/Object;II)V";
pub const MAX_THREADS: usize = 64;
const MAX_CALLBACK_ENTRIES: usize = 64;
const MAX_CLASSES: usize = 64;
pub const MAX_FIELDS: usize = 64;
const MAX_EXCEPTION_HANDLERS: usize = 32;
// Preserve the previous worst-case per-pass verifier scan budget while
// allowing short MIDlet methods to use larger exception tables.
const MAX_MIDLET_HANDLER_CHECKS: usize = MAX_MIDLET_CODE * 256;
const DOUBLE_CLASS_NAME: &[u8] = b"java/lang/Double";
const FLOAT_CLASS_NAME: &[u8] = b"java/lang/Float";
const SCHEDULER_QUANTUM: u8 = 32;
const PRIORITY_AGING_STRIDE: u16 = 8;

// Unit-test-only re-exports for `tests/unit/{execution,interpreter_parity}.rs`.
#[cfg(test)]
pub mod unit_test_prelude {
    pub use std::collections::VecDeque;

    pub use super::bundle::*;
    pub use super::bytecode::*;
    pub use super::class_env::*;
    pub use super::class_reflection::ClassCall;
    pub use super::member_names::*;
    pub use super::prepare::*;
    pub use super::state::*;
    pub use super::types::*;
    pub use super::verify::{class_id_for_name, class_name, merge_successor_state};
    #[allow(unused_imports)]
    pub use super::{};
    pub use super::{
        class_reflection, gc, heap, reg_ir, stack_map, MAX_ARRAY_PAYLOAD_BYTES, MAX_FIELDS,
        MAX_OBJECTS,
    };
    pub use crate::archive::PackageArchive;
    pub use crate::classfile::{parse_class, ClassFile, Code, Constant};
    pub use crate::execution::cldc::math;
}
