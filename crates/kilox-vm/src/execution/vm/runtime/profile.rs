// SPDX-License-Identifier: GPL-3.0-only
//! Profile state and its VM-facing lifecycle.

use std::any::{Any, TypeId};
use std::fmt::{self, Debug};

use super::{ClassEnvironment, ClassId, IntProgram, ObjectBody, ObjectId};

use super::gc::AllocationNeed;
use super::heap::ObjectHeap;
use super::{
    ExecutionError, HeapObjectKind, Instruction, IntFrame, IntMachine, ProfileCallId,
    SchedulerInstructionContext, SessionServiceHandler, Step, ThreadStack,
};

pub type MarkRoot<'a> = dyn FnMut(ObjectId) -> Result<(), ExecutionError> + 'a;

pub type ProfileCallDispatcher = fn(
    ProfileCallId,
    &mut IntMachine,
    usize,
    &Instruction,
    usize,
    bool,
    Option<&mut SchedulerInstructionContext<'_, '_>>,
) -> Step;

use super::{MidletHeapLimits, ObjectRecord, SchedulerMachine};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

#[derive(Clone, Copy)]
pub enum ProfileSnapshotSection {
    Heap,
    Runtime,
}

pub struct SnapshotEncodeContext<'a> {
    pub section: ProfileSnapshotSection,
    pub records: &'a [ObjectRecord],
    pub program: &'a IntProgram,
}

pub struct SnapshotStageContext<'a> {
    pub section: ProfileSnapshotSection,
    pub records: &'a [ObjectRecord],
    pub program: &'a IntProgram,
    pub limits: MidletHeapLimits,
}

#[derive(Default)]
pub struct StagedProfileSnapshot {
    pub state: Option<Box<dyn Any + Send>>,
    pub image_bytes: usize,
    pub instance_field_slots: usize,
}

pub type ProfileSnapshotPrepare = fn(&mut SchedulerMachine) -> Result<(), SnapshotError>;

pub type ProfileEventPump = fn(
    &mut SchedulerMachine,
    &mut dyn SessionServiceHandler,
    u64,
    bool,
) -> Result<(), ExecutionError>;

/// The machine owns one profile for its entire lifetime.
pub trait VmProfile: Send + Any + Debug {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn set_renderer_3d(&mut self, _renderer: Box<dyn kilox_host::Renderer3d + Send>) {}

    fn uses_media_flag(&self) -> bool {
        false
    }

    fn foreground_override(&self) -> Option<bool> {
        None
    }

    fn set_foreground_override(&mut self, _value: Option<bool>) {}

    fn initialize_instance(
        &mut self,
        _id: ObjectId,
        _class: ClassId,
        fields: Box<[u64]>,
        _environment: &ClassEnvironment,
    ) -> ObjectBody {
        ObjectBody::Instance(fields)
    }

    fn trace_global_roots(&self, _mark: &mut MarkRoot<'_>) -> Result<(), ExecutionError> {
        Ok(())
    }

    fn trace_object_roots(
        &self,
        _id: ObjectId,
        _handle: Option<(u16, u32)>,
        _mark: &mut MarkRoot<'_>,
    ) -> Result<(), ExecutionError> {
        Ok(())
    }

    fn is_active_root_handle(&self, _tag: u16, _slot: u32) -> bool {
        false
    }

    fn reclaim_handle(&mut self, _tag: u16, _slot: u32) {}

    fn on_gc_complete(&mut self, _is_live: &mut dyn FnMut(ObjectId) -> bool) {}

    fn handle_memory_bytes(&self, _tag: u16, _slot: u32) -> usize {
        0
    }

    fn handle_instance_fields(&self, _tag: u16, _slot: u32) -> Option<&[u64]> {
        None
    }

    fn handle_instance_fields_mut(&mut self, _tag: u16, _slot: u32) -> Option<&mut [u64]> {
        None
    }

    fn describe_handle(&self, _tag: u16, _slot: u32) -> Option<(HeapObjectKind, String)> {
        None
    }

    fn audio_memory(&self, _objects: &ObjectHeap) -> (usize, usize) {
        (0, 0)
    }

    fn audio_under_pressure(&self, _objects: &ObjectHeap, _requested: usize) -> bool {
        false
    }

    fn allocation_need(
        &self,
        _id: ProfileCallId,
        _machine: &IntMachine,
        _stack: &ThreadStack,
        _frame: &IntFrame,
        _services: Option<&dyn SessionServiceHandler>,
    ) -> Option<AllocationNeed> {
        None
    }

    /// The dispatcher takes the machine after this borrow ends so the selected profile stays installed.
    fn invoke_call(&self) -> Option<ProfileCallDispatcher> {
        None
    }

    fn prepare_snapshot(&self) -> Option<ProfileSnapshotPrepare> {
        None
    }

    fn encode_snapshot(
        &self,
        enc: &mut Encoder<'_>,
        ctx: &SnapshotEncodeContext<'_>,
    ) -> Result<(), SnapshotError> {
        crate::execution::snapshot::write_empty_profile(enc, ctx.section)
    }

    fn stage_snapshot(
        &self,
        dec: &mut Decoder<'_>,
        ctx: &SnapshotStageContext<'_>,
    ) -> Result<StagedProfileSnapshot, SnapshotError> {
        crate::execution::snapshot::read_empty_profile(dec, ctx)
    }

    fn commit_snapshot(
        &mut self,
        _heap: StagedProfileSnapshot,
        _runtime: StagedProfileSnapshot,
        _objects: &ObjectHeap,
    ) {
    }

    fn pump_events(&self) -> Option<ProfileEventPump> {
        None
    }

    fn pending_repaint_context(&self, _thread: u64) -> Option<ObjectId> {
        None
    }

    fn has_work(&self, _machine: &SchedulerMachine) -> bool {
        false
    }

    fn priority_context(&self, _machine: &SchedulerMachine) -> Option<u64> {
        None
    }

    /// A priority context voluntarily handed control back to the scheduler.
    fn on_priority_yield(&mut self) {}

    fn isolates_stack_overflow(&self, _thread_id: u64) -> bool {
        false
    }

    fn has_active_timers(&self, _objects: &ObjectHeap) -> bool {
        false
    }

    fn event_deadline(&self, _machine: &SchedulerMachine) -> Option<u64> {
        None
    }

    fn has_presentation(&self) -> bool {
        false
    }

    fn is_presenting(&self) -> bool {
        false
    }

    fn constructor_returned(
        &mut self,
        _owner: ClassId,
        _receiver: Option<ObjectId>,
        _env: &ClassEnvironment,
    ) -> Result<(), ExecutionError> {
        Ok(())
    }

    fn fork_detached(&self) -> Box<dyn VmProfile>;
    fn state_eq(&self, other: &dyn VmProfile) -> bool;
}

#[derive(Clone, Copy)]
pub enum ApplicationCallStage {
    Virtual,
    SpecialResolve,
    SpecialTarget,
}

pub trait DeferredBundleMethods {
    fn enqueue_next(
        &mut self,
        queue: &mut super::BundleMethodQueue<'_, '_>,
    ) -> Result<bool, super::PrepareError>;
}

pub trait ProfileBootstrap {
    fn graphics_callback_descriptor(&self) -> Option<&'static [u8]> {
        None
    }

    fn default_system_property(
        &self,
        _environment: &ClassEnvironment,
        _services: Option<&dyn SessionServiceHandler>,
        _key: &[u16],
    ) -> Option<&'static [u8]> {
        None
    }

    fn register_bundle_classes(
        &self,
        environment: &mut ClassEnvironment,
        class_files: &[super::ClassFile<'_>],
        allow_session_services: bool,
        application: bool,
    ) -> Result<(), super::PrepareError> {
        use super::*;
        reference::register(environment, class_files);
        byte_io::register_classes(environment);
        byte_input::register_classes(
            environment,
            allow_session_services && class_reflection::resource_referenced(class_files),
        );
        reader::register(environment);
        if writer::referenced(class_files) {
            writer::register(environment);
        }
        checked_exception::register_with_security(environment, class_files, application)?;
        if references(class_files, &[b"java/util/Enumeration"]) {
            environment.enable_enumeration();
        }
        class_reflection::register_classes(environment)?;
        boxed_integral::Kind::Long.register_if_used(environment, class_files, false);
        boxed_integral::Kind::Int.register_if_used(environment, class_files, false);
        boxed_integral::Kind::Byte.register_if_used(environment, class_files, false);
        object_methods::register(environment);
        standard_streams::register(environment, class_files)
    }

    fn permits_platform_subclass(&self, _env: &ClassEnvironment, _parent: ClassId) -> bool {
        true
    }

    fn install_early_bundle_fields(
        &self,
        _environment: &mut ClassEnvironment,
        _fields: &mut Vec<super::FieldProgram>,
    ) -> Result<usize, super::PrepareError> {
        Ok(0)
    }

    fn install_bundle_fields_before_layout(
        &self,
        _class_files: &[super::ClassFile<'_>],
        _environment: &mut ClassEnvironment,
        _fields: &mut Vec<super::FieldProgram>,
    ) -> Result<(), super::PrepareError> {
        Ok(())
    }

    fn install_bundle_fields_after_layout(
        &self,
        _class_files: &[super::ClassFile<'_>],
        _environment: &mut ClassEnvironment,
        _fields: &mut Vec<super::FieldProgram>,
    ) -> Result<(), super::PrepareError> {
        Ok(())
    }

    fn install_bundle_methods(
        &self,
        _environment: &mut ClassEnvironment,
        _methods: &mut Vec<Option<super::MethodProgram>>,
        _root_count: usize,
        _application: bool,
    ) -> Result<(), super::PrepareError> {
        Ok(())
    }

    fn prepare_bundle_callbacks(
        &self,
        _queue: &mut super::BundleMethodQueue<'_, '_>,
        _allow_session_services: bool,
    ) -> Result<Option<Box<dyn DeferredBundleMethods>>, super::PrepareError> {
        Ok(None)
    }

    fn integer_constant(&self, _owner: &[u8], _name: &[u8], _descriptor: &[u8]) -> Option<i32> {
        None
    }

    fn inherited_integer_constant(
        &self,
        env: &ClassEnvironment,
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<i32> {
        let mut stack = vec![owner];
        let mut visited = Vec::new();
        while let Some(class_id) = stack.pop() {
            if visited.contains(&class_id) {
                continue;
            }
            visited.push(class_id);
            let Some(info) = env.class(class_id) else {
                continue;
            };
            if let Some(value) = self.integer_constant(&info.name, name, descriptor) {
                return Some(value);
            }
            // JVMS §5.4.3.2: search direct superinterfaces before superclass.
            if let Some(superclass) = info.superclass {
                stack.push(superclass);
            }
            stack.extend(info.interfaces.iter().copied());
        }
        None
    }

    fn lower_library_call(
        &self,
        _call: (&[u8], &[u8], &[u8]),
        _is_static: bool,
        _services: bool,
        _queue: &mut super::BundleMethodQueue<'_, '_>,
        _pc: usize,
    ) -> Result<Option<super::Op>, super::PrepareError> {
        Ok(None)
    }

    fn unsupported_virtual_member(&self, _call: (&[u8], &[u8], &[u8])) -> Option<&'static str> {
        None
    }

    fn requires_exact_owner(&self, _env: &ClassEnvironment, _class: ClassId) -> bool {
        false
    }

    fn lower_profile_constructor(
        &self,
        _owner: ClassId,
        _name: &[u8],
        _descriptor: &[u8],
        _methods: &mut Vec<Option<super::MethodProgram>>,
        _env: &mut ClassEnvironment,
        _pc: usize,
    ) -> Result<Option<super::Op>, super::PrepareError> {
        Ok(None)
    }

    fn lower_application_call(
        &self,
        _env: &mut ClassEnvironment,
        _declaring: ClassId,
        _receiver: ClassId,
        _signature: (&[u8], &[u8]),
        _stage: ApplicationCallStage,
        _pc: usize,
    ) -> Result<Option<super::Op>, super::PrepareError> {
        Ok(None)
    }

    fn permits_protected_profile_call(
        &self,
        _env: &ClassEnvironment,
        _caller: ClassId,
        _declaring: ClassId,
        _access_flags: u16,
        _name: &[u8],
        _descriptor: &[u8],
    ) -> bool {
        false
    }

    fn has_integer_query(
        &self,
        _env: &ClassEnvironment,
        _declaring: ClassId,
        _name: &[u8],
        _descriptor: &[u8],
    ) -> bool {
        false
    }

    fn includes_builtin_receiver(
        &self,
        _env: &ClassEnvironment,
        _class: &super::ClassInfo,
    ) -> bool {
        false
    }

    fn enqueue_builtin(
        &self,
        _owner: ClassId,
        _index: usize,
        _queue: &mut super::BundleMethodQueue<'_, '_>,
        _pc: usize,
    ) -> Option<Result<usize, super::PrepareError>> {
        None
    }

    fn permits_allocation(&self, _environment: &ClassEnvironment, _class: ClassId) -> bool {
        true
    }

    fn supplemental_classlib_classes(
        &self,
        _classes: &[super::ClassFile<'_>],
        _mode: super::BundleMode,
        _referenced: &dyn Fn(&[u8]) -> bool,
        _enqueue: &mut dyn FnMut(&'static [u8]),
    ) {
    }

    fn companion_class(&self, _name: &[u8]) -> Option<&'static [u8]> {
        None
    }

    fn method_support_class(&self, _name: &[u8], _descriptor: &[u8]) -> Option<&'static [u8]> {
        None
    }

    fn host_callback_descriptor(&self, _descriptor: &[u8]) -> bool {
        false
    }

    fn direct_call(
        &self,
        _method: &super::MethodProgram,
        _env: &ClassEnvironment,
    ) -> Option<ProfileCallId> {
        None
    }

    fn static_text(
        &self,
        _field: &super::FieldProgram,
        _env: &ClassEnvironment,
    ) -> Option<&'static [u8]> {
        None
    }

    fn owns_callback(&self, _method: &super::MethodProgram, _env: &ClassEnvironment) -> bool {
        false
    }

    fn callback_signature(&self, _method: &super::MethodProgram) -> bool {
        false
    }

    fn host_owns_callback(
        &self,
        _env: &ClassEnvironment,
        _class: ClassId,
        _name: &[u8],
        _descriptor: &[u8],
    ) -> bool {
        false
    }

    fn named_exception(&self, _env: &ClassEnvironment, _class: ClassId) -> Option<&'static str> {
        None
    }

    fn register_standard_classes(
        &self,
        _env: &mut ClassEnvironment,
    ) -> Result<(), super::PrepareError> {
        Ok(())
    }

    fn may_allocate_string(&self, _program: &IntProgram) -> bool {
        false
    }

    fn excludes_eager_array(&self, _classes: &[Option<ClassId>], _class: ClassId) -> bool {
        false
    }

    fn late_eager_array(&self, _classes: &[Option<ClassId>], _class: ClassId) -> bool {
        false
    }
}

/// Prepared programs carry a factory so construction never infers a profile from class indices.
#[derive(Clone, Copy)]
pub struct ProfileFactory {
    name: &'static str,
    native_bindings: Option<crate::execution::profile_native::NativeBindings>,
    create: fn(&IntProgram) -> Box<dyn VmProfile>,
    linker: fn() -> &'static dyn ProfileBootstrap,
}

impl ProfileFactory {
    pub const fn new(
        name: &'static str,
        create: fn(&IntProgram) -> Box<dyn VmProfile>,
        linker: fn() -> &'static dyn ProfileBootstrap,
    ) -> Self {
        Self {
            name,
            native_bindings: None,
            create,
            linker,
        }
    }

    #[doc(hidden)]
    pub const fn with_native_bindings(
        mut self,
        bindings: crate::execution::profile_native::NativeBindings,
    ) -> Self {
        self.native_bindings = Some(bindings);
        self
    }

    pub fn native_bindings(self) -> Option<crate::execution::profile_native::NativeBindings> {
        self.native_bindings
    }

    pub fn bootstrap(self) -> &'static dyn ProfileBootstrap {
        (self.linker)()
    }

    pub fn create(self, program: &IntProgram) -> Box<dyn VmProfile> {
        (self.create)(program)
    }
}

impl Default for ProfileFactory {
    fn default() -> Self {
        Self::new("cldc", |_| Box::new(NoProfile), || &NoProfile)
    }
}

impl Debug for ProfileFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl PartialEq for ProfileFactory {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for ProfileFactory {}

/// Zero-state profile for pure CLDC programs.
#[derive(Debug, Default)]
pub struct NoProfile;

impl VmProfile for NoProfile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self)
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        other.type_id() == TypeId::of::<Self>()
    }
}

impl ProfileBootstrap for NoProfile {}
