// SPDX-License-Identifier: GPL-3.0-only
//! Core CLDC 1.0/1.1 virtual machine engine: verifier, bytecode preparation,
//! heap/GC, dual-path interpreter, cooperative thread scheduler, monitors,
//! and runtime inspection.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::archive::{ArchiveError, PackageArchive};
use crate::class_library::string::JavaString;
use crate::classfile::{
    is_supported_version, parse_class, ClassFile, Code, Constant, Member, ParseError,
};
#[cfg(test)]
use crate::graphics::image::RasterImage;

use super::cldc::{
    boxed_integral, byte_input, byte_io, double_text, java_thread, math, package_input, reader,
    standard_streams, strings, system, writer, IoCall, MathCall, StringCall, StringConstructor,
    StringFault, SystemCall, ThreadCall, ThreadConstructor,
};
#[cfg(test)]
use super::midp_net_rms::http_connection;
use super::midp_net_rms::{RmsMutation, RmsServiceError};
#[cfg(test)]
use super::midp_profile::test_profile;
pub(in crate::execution) use super::midp_profile::MidpClass;
#[cfg(test)]
use super::midp_ui::{command, form_binding, ui};
use super::natives;
#[cfg(test)]
use super::natives::NativeId;
#[cfg(test)]
use super::{
    DEFAULT_HEAP_OBJECT_RECORDS, EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
    LARGE_MIDLET_HEAP_OBJECT_RECORDS,
};
use super::{MAX_RUN_STEPS, MAX_VIRTUAL_NANOS};

mod array_access;
mod bundle;
mod bytecode;
mod callback_resolution;
pub(super) mod checked_exception;
mod class_env;
pub(super) mod class_init;
pub(super) mod class_reflection;
mod class_refs;
mod classlib;
#[cfg(test)]
mod compat_tests;
pub(super) mod diagnostics;
pub(super) mod gc;
pub(super) mod heap;
mod heap_limits;
mod hot_helpers;
mod hot_loop;
pub(super) mod hot_ops;
mod inspect;
mod interpreter;
mod lazy_link;
mod member_names;
mod monitors;
mod multi_array;
mod native_fault;
pub(super) mod object_methods;
pub(super) mod out_of_memory;
mod prepare;
mod profile;
mod profile_call;
#[path = "midp_profile/linker.rs"]
pub(super) mod profile_linker;
mod program_inspection;
mod reference;
mod scheduler;
pub(super) mod stack_map;
mod state;
mod switch;
mod thread_scheduler;
pub(super) mod trace;
mod types;
mod verify;

use bundle::*;
use bytecode::*;
use callback_resolution::prepared_callback;
use class_env::*;
use class_reflection::ClassCall;
#[cfg(test)]
use heap_limits::test_heap_limits;
use interpreter::*;
pub(super) use member_names::method_name_kind;
use member_names::*;
use prepare::*;
use program_inspection::uses_strings;
use state::*;
use switch::SwitchProgram;
use types::*;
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
    PrepareError, PrepareErrorKind, ReferenceProgramError, SessionCallOutcome, SessionService,
    SessionServiceHandler,
};

// Internal VM contracts exposed to sibling execution subsystems (`cldc`, `midp_*`, `snapshot`, `natives`).
pub(super) use super::midp_arena::{
    DisplayProfile, GraphicsProfile, MidpObjectArena, RecordStoreProfile, TAG_DISPLAY, TAG_FONT,
    TAG_FORM, TAG_GRAPHICS, TAG_IMAGE, TAG_PLAYER, TAG_RECORD_STORE,
};
pub(super) use super::midp_profile::calls::MidpCall;
pub(super) use bundle::{
    enqueue_bundle_method, inherit_bootstrap_fields, rebuild_instance_layouts, BundleMethodQueue,
};
#[cfg(test)]
pub(super) use bundle::{prepare_bundle_program, prepare_bundle_program_with_classlibs};
pub use bytecode::ArrayKind;
pub use bytecode::ClassId;
#[allow(unused_imports)]
pub(super) use bytecode::{};
pub(super) use bytecode::{Comparison, Op};
pub(super) use callback_resolution::prepared_callback as vm_prepared_callback;
pub(super) use class_env::{
    error, is_host_callback_access, parameter_local_slots, reject_protected_guest_call,
    resolve_symbolic_method, select_class_implementation, CallKind, CallSiteProgram,
    ClassEnvironment, ClassInfo, ExceptionHandlerProgram, FieldConstantValue, FieldProgram,
    Instruction, MethodDeclaration, MethodProgram, ReturnType, ValueType,
};
pub(in crate::execution) use class_refs::references;
pub(super) use interpreter::{double_result, float_result};
pub use native_fault::NativeFault;
pub(super) use prepare::{
    field_reference, method_reference, parse_reference_descriptor_in, referenced_class_name,
};
#[cfg(test)]
pub(super) use profile::NoProfile;
pub use profile::ProfileFactory;
pub(super) use profile::{
    DeferredBundleMethods, MarkRoot, ProfileBootstrap, ProfileCallDispatcher, ProfileEventPump,
    ProfileSnapshotPrepare, ProfileSnapshotSection, SnapshotStageContext, StagedProfileSnapshot,
    VmProfile,
};
pub(super) use profile_call::{
    ProfileCallId, ProfileCallSignature, ProfileCallSpec, ProfileMethodConstraint,
};
pub(super) use program_inspection::program_references_class as vm_program_references_class;
pub(super) use state::{
    distinct_objects_mut, heap_object, heap_object_mut, object_index, profile_handle,
    GraphicsTarget, HostBindingState, MachineOutcome, MonitorRecord, ObjectBody, ObjectRecord,
    SchedulerBlock, SchedulerContext, SchedulerInstructionContext,
};
pub(super) use types::{next_host_object_scope, BundleMode};
pub(super) use verify::{bootstrap_super_constructor, ensure_runtime_exception_constructor};

const MAX_CLASS_INPUT_BYTES: usize = 512 * 1024;
const MAX_CODE: usize = 4096;
pub(super) const MAX_MIDLET_CODE: usize = 65_535;
const MAX_STACK: usize = 64;
const MAX_MIDLET_STACK: usize = 256;
const MAX_LEGACY_LOCALS: usize = 64;
const MAX_TYPED_LOCALS: usize = 512;
// JVMS §4.3.3 counts category-2 parameters twice and includes the receiver.
const MAX_PARAMETER_SLOTS: usize = 255;
pub(super) const MAX_FRAMES: usize = 512;
const MAX_METHODS: usize = 64;
#[cfg(test)]
pub(super) const MAX_OBJECTS: usize = DEFAULT_HEAP_OBJECT_RECORDS;
pub(super) const MAX_ARRAY_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
pub(super) const SYSTEM_CLASS_NAME: &[u8] = b"java/lang/System";
const SYSTEM_ARRAYCOPY_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;ILjava/lang/Object;II)V";
pub(super) const MAX_THREADS: usize = 64;
const MAX_CALLBACK_ENTRIES: usize = 64;
const MAX_CLASSES: usize = 64;
pub(super) const MAX_FIELDS: usize = 64;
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
pub(super) mod unit_test_prelude {
    pub(in crate::execution) use std::collections::VecDeque;

    pub(in crate::execution) use super::bundle::*;
    pub(in crate::execution) use super::bytecode::*;
    pub(in crate::execution) use super::class_env::*;
    pub(in crate::execution) use super::class_reflection::ClassCall;
    pub(in crate::execution) use super::member_names::*;
    pub(in crate::execution) use super::prepare::*;
    pub(in crate::execution) use super::state::*;
    pub(in crate::execution) use super::types::*;
    pub(in crate::execution) use super::verify::{
        class_id_for_name, class_name, merge_successor_state,
    };
    #[allow(unused_imports)]
    pub(in crate::execution) use super::{};
    pub(in crate::execution) use super::{
        class_reflection, gc, heap, hot_ops, stack_map, MAX_ARRAY_PAYLOAD_BYTES, MAX_FIELDS,
        MAX_OBJECTS,
    };
    pub(in crate::execution) use crate::archive::PackageArchive;
    pub(in crate::execution) use crate::classfile::{parse_class, ClassFile, Code, Constant};
    pub(in crate::execution) use crate::execution::cldc::math;
    pub(in crate::execution) use crate::execution::midp_net_rms::http_connection;
}
