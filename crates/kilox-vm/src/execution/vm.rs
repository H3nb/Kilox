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

mod array_access;
mod bundle;
mod bytecode;
mod callback_resolution;
pub mod checked_exception;
mod class_env;
pub mod class_init;
pub mod class_reflection;
mod class_refs;
mod classlib;
pub mod diagnostics;
pub mod gc;
pub mod heap;
mod heap_limits;
mod hot_helpers;
mod hot_loop;
pub mod hot_ops;
mod inspect;
mod interpreter;
pub mod lazy_link;
mod member_names;
mod monitors;
mod multi_array;
mod native_fault;
pub mod object_methods;
pub mod out_of_memory;
mod prepare;
mod profile;
mod profile_call;
mod program_inspection;
pub mod reference;
mod scheduler;
pub mod stack_map;
mod state;
mod switch;
mod thread_scheduler;
pub mod trace;
mod types;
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
    ExecutionError, HostObjectHandle, IntFrame, IntMachine, ObjectId, SchedulerActivationError,
    SchedulerFailure, SchedulerHostPrecondition, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, SchedulerThreadState, Step, ThrowableTraceFrame, Value,
};
pub use trace::{TraceCategory, TraceEvent, TraceMask, DEFAULT_TRACE_CAPACITY};
pub use types::{
    CallbackArgument, CallbackEntry, HostBindingError, HostEventError, HostIdentity,
    HostIdentityError, HostIdentityProvider, HostOperation, HostPreconditionFailure, HostRequest,
    HostTerminalOutcome, HostToken, MidletNotification, OwnedCallbackArgument, PackageProgramError,
    PrepareError, PrepareErrorKind, ReferenceProgramError, RmsMutation, RmsServiceError,
    SessionCallOutcome, SessionService, SessionServiceHandler,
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
pub use bytecode::{Comparison, Op};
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
    ProfileEventPump, ProfileSnapshotPrepare, ProfileSnapshotSection, SnapshotStageContext,
    StagedProfileSnapshot, VmProfile,
};
pub use profile_call::{
    ProfileCallId, ProfileCallSignature, ProfileCallSpec, ProfileMethodConstraint,
};
pub use program_inspection::program_references_class as vm_program_references_class;
pub use state::{
    distinct_objects_mut, heap_object, heap_object_mut, object_index, profile_handle,
    GraphicsTarget, HostBindingState, MachineOutcome, MonitorRecord, ObjectBody, ObjectRecord,
    SchedulerBlock, SchedulerContext, SchedulerInstructionContext,
};
pub use types::{next_host_object_scope, BundleMode};
pub use verify::{bootstrap_super_constructor, ensure_runtime_exception_constructor};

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
        class_reflection, gc, heap, hot_ops, stack_map, MAX_ARRAY_PAYLOAD_BYTES, MAX_FIELDS,
        MAX_OBJECTS,
    };
    pub use crate::archive::PackageArchive;
    pub use crate::classfile::{parse_class, ClassFile, Code, Constant};
    pub use crate::execution::cldc::math;
}
