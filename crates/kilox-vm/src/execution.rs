// SPDX-License-Identifier: GPL-3.0-only
//! Bounded typed execution experiments, not a CLDC verifier or class loader.
//! JVMS Second Edition Â§Â§3.6, 3.6.5, 3.9, 3.10, 4.7.3, 4.9.2, 4.9.4,
//! 5.5 and chapter 6.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

mod alert;
mod boxed_integral;
mod byte_input;
mod byte_io;
mod checked_exception;
mod choice;
mod class_init;
mod class_reflection;
mod command;
mod double_text;
mod font;
mod form;
mod form_binding;
mod form_items;
mod form_render;
mod game_canvas;
mod game_canvas_binding;
mod gc;
mod hot_helpers;
mod hot_loop;
mod hot_ops;
mod http_connection;
mod image_stream;
mod java_thread;
mod lcdui;
mod legacy_charset;
mod list;
mod math;
mod media;
mod multi_array;
mod nokia_touch;
mod object_methods;
mod out_of_memory;
mod package_input;
mod reader;
mod reference;
mod rms;
mod rms_binding;
mod screen_raster;
mod snapshot_media_ui;
mod snapshot_objects;
mod snapshot_vm;
mod stack_map;
mod standard_streams;
mod strings;
mod switch;
mod system;
mod text_field_value;
mod thread_scheduler;
mod ui;
mod writer;
use crate::class_library::string::JavaString;
use crate::graphics::{image::RasterImage, GraphicsState};
use byte_io::{IoCall, IoFault};
pub use choice::ChoiceGroupKind;
use class_reflection::ClassCall;
use command::{CommandCall, CommandConstructor};
use game_canvas_binding::GameCanvasCall;
use java_thread::{ThreadCall, ThreadConstructor};
use lcdui::{is_lcdui_object_class, LcduiCall, LcduiFault};
use math::MathCall;
pub use media::{
    LiveMidiEvent, PlayingAac, PlayingAudio, PlayingLiveMidi, PlayingMidi, PlayingMp3,
};
pub use rms::{RmsMutation, RmsServiceError};
use rms_binding::RmsCall;
pub use snapshot_vm::{
    read_activation_error, read_object_id, read_scheduler_failure_unchecked,
    write_activation_error, write_object_id, write_scheduler_failure, StagedSchedulerSnapshot,
};
use strings::{StringCall, StringConstructor, StringFault};
use switch::SwitchProgram;
use system::SystemCall;
pub use ui::{
    DisplayChoiceElement, DisplayChoiceGroup, DisplayCommand, DisplayList, DisplayListKind,
    DisplayTextField,
};

use crate::archive::{ArchiveError, PackageArchive};
use crate::classfile::{
    is_supported_version, parse_class, ClassFile, Code, Constant, Member, ParseError,
};

mod array_access;
mod bundle;
mod bytecode;
mod callback_resolution;
mod class_env;
mod classlib;
mod diagnostics;
mod heap;
mod heap_limits;
mod inspect;
mod interpreter;
#[cfg(test)]
#[path = "../tests/unit/interpreter_parity.rs"]
mod interpreter_parity;
mod monitors;
mod natives;
mod prepare;
mod program_inspection;
mod scheduler;
mod state;
#[cfg(test)]
#[path = "../tests/unit/execution.rs"]
mod tests;
mod trace;
mod types;
mod verify;

use bundle::*;
use bytecode::*;
use callback_resolution::prepared_callback;
use class_env::*;
use interpreter::*;
use prepare::*;
use program_inspection::{program_references_class, uses_strings};
use state::*;
use types::*;
use verify::*;

pub use class_env::IntProgram;
pub use classlib::ClasslibBundle;
pub use diagnostics::{last_prepare_error_detail, last_runtime_error_detail};
#[cfg(test)]
use heap_limits::test_heap_limits;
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
    HostTerminalOutcome, HostToken, PackageProgramError, PrepareError, PrepareErrorKind,
    ReferenceProgramError,
};
pub use types::{
    MidletNotification, OwnedCallbackArgument, SessionCallOutcome, SessionService,
    SessionServiceHandler,
};

const MAX_CLASS_INPUT_BYTES: usize = 512 * 1024;
const MAX_CODE: usize = 4096;
const MAX_MIDLET_CODE: usize = 65_535;
const MAX_STACK: usize = 64;
const MAX_MIDLET_STACK: usize = 256;
const MAX_LEGACY_LOCALS: usize = 64;
const MAX_TYPED_LOCALS: usize = 512;
// JVMS §4.3.3 counts category-2 parameters twice and includes the receiver.
const MAX_PARAMETER_SLOTS: usize = 255;
// Host policy: one run call cannot monopolize the caller indefinitely.
pub const MAX_RUN_STEPS: usize = 65_536;
const MAX_FRAMES: usize = 512;
const MAX_METHODS: usize = 64;
#[cfg(test)]
const MAX_OBJECTS: usize = DEFAULT_HEAP_OBJECT_RECORDS;
pub const DEFAULT_HEAP_OBJECT_RECORDS: usize = 64;
pub const EXPANDED_MIDLET_HEAP_OBJECT_RECORDS: usize = 256;
pub const LARGE_MIDLET_HEAP_OBJECT_RECORDS: usize = 32_768;
pub const LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS: usize = 262_144;
const MAX_ARRAY_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const SYSTEM_CLASS_NAME: &[u8] = b"java/lang/System";
const SYSTEM_ARRAYCOPY_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;ILjava/lang/Object;II)V";
const MAX_THREADS: usize = 64;
const MAX_CALLBACK_ENTRIES: usize = 64;
const MAX_CLASSES: usize = 64;
const MAX_FIELDS: usize = 64;
const MAX_EXCEPTION_HANDLERS: usize = 32;
// Preserve the previous worst-case per-pass verifier scan budget while
// allowing short MIDlet methods to use larger exception tables.
const MAX_MIDLET_HANDLER_CHECKS: usize = MAX_MIDLET_CODE * 256;
const DOUBLE_CLASS_NAME: &[u8] = b"java/lang/Double";
const FLOAT_CLASS_NAME: &[u8] = b"java/lang/Float";
const MIDLET_STATE_CHANGE_EXCEPTION: &[u8] =
    b"javax/microedition/midlet/MIDletStateChangeException";
pub const MAX_VIRTUAL_NANOS: u64 = i64::MAX as u64;
const SCHEDULER_QUANTUM: u8 = 32;
pub const MIDLET_SCHEDULER_QUANTUM: u8 = 255;
const PRIORITY_AGING_STRIDE: u16 = 8;
