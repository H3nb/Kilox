// SPDX-License-Identifier: GPL-3.0-only
//! Operations shared by native bindings supplied by a classlib profile.

pub mod lcd;
pub mod m3g_pass;

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap_object_mut, ExecutionError, IntMachine, ObjectBody, ObjectId, Value,
};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

pub use crate::profile::render_target::Info as RenderTarget;
pub(crate) use crate::profile::vm::gc::AllocationNeed;
pub(crate) use crate::profile::vm::ArrayKind;
use crate::profile::vm::{heap_object, IntFrame, TraceCategory};
pub(crate) use crate::profile::vm::{ClassId, NativeFault};
use kilox_host::Point;
pub use kilox_vm::execution::profile_native::{NativeId, RendererFactory};

pub fn local(machine: &IntMachine, frame: usize, slot: usize) -> Option<Value> {
    machine
        .frames
        .get(frame)?
        .locals
        .get(slot)
        .copied()
        .flatten()
}

pub fn named_class(machine: &IntMachine, name: &[u8]) -> Option<ClassId> {
    machine.program.class_environment.id_for_name(name)
}

fn string_fault(fault: StringFault) -> NativeFault {
    match fault {
        StringFault::Guest(class) => NativeFault::Guest(class),
        StringFault::Host(reason) => NativeFault::Host(reason),
    }
}

pub fn string_units(machine: &IntMachine, value: Value) -> Result<&[u16], NativeFault> {
    machine
        .string_value(value)
        .map(JavaString::as_units)
        .map_err(string_fault)
}

pub fn byte_array_mut(machine: &mut IntMachine, id: ObjectId) -> Option<&mut [i8]> {
    match &mut heap_object_mut(&mut machine.objects, id)?.body {
        ObjectBody::ByteArray(bytes) => Some(bytes),
        _ => None,
    }
}

pub fn alloc_modified_utf8(machine: &mut IntMachine, text: &[u8]) -> Result<Value, NativeFault> {
    let java = JavaString::from_modified_utf8(text).map_err(|err| string_fault(err.into()))?;
    machine
        .allocate_string(java, false)
        .map(Value::Object)
        .map_err(string_fault)
}

pub fn alloc_string_array(
    machine: &mut IntMachine,
    items: &[String],
) -> Result<Value, NativeFault> {
    let array_class = machine
        .program
        .class_environment
        .reference_array_of(ClassId::String)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let arr_id = machine.allocate_array(array_class, items.len())?;
    for (idx, item) in items.iter().enumerate() {
        let Value::Object(str_id) = alloc_modified_utf8(machine, item.as_bytes())? else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let Some(record) = heap_object_mut(&mut machine.objects, arr_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let ObjectBody::ReferenceArray(slots) = &mut record.body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if let Some(slot) = slots.get_mut(idx) {
            *slot = str_id;
        }
    }
    Ok(Value::Object(arr_id))
}

#[non_exhaustive]
pub enum ArrayView<'a> {
    Bytes(&'a [i8]),
    Shorts(&'a [i16]),
    Floats(&'a [u32]),
    Ints(&'a [i32]),
    References(&'a [ObjectId]),
}

pub fn array_view(machine: &IntMachine, value: Value) -> Result<ArrayView<'_>, ExecutionError> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let record = heap_object(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &record.body {
        ObjectBody::ByteArray(bytes) => Ok(ArrayView::Bytes(bytes)),
        ObjectBody::ShortArray(values) => Ok(ArrayView::Shorts(values)),
        ObjectBody::FloatArray(values) => Ok(ArrayView::Floats(values)),
        ObjectBody::IntArray(ints) => Ok(ArrayView::Ints(ints)),
        ObjectBody::ReferenceArray(ids) => Ok(ArrayView::References(ids)),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub fn array_limit(machine: &IntMachine, kind: ArrayKind) -> usize {
    kind.element_limit(machine.heap_limits)
}

pub fn install_int_array(
    machine: &mut IntMachine,
    data: Vec<i32>,
) -> Result<ObjectId, ExecutionError> {
    machine.install_int_array(data)
}

pub fn record_trace(machine: &mut IntMachine, frame: Option<usize>, message: String) {
    if let Some(frame) = frame {
        machine.record_trace_at_frame(TraceCategory::Graphics3d, frame, None, message);
    } else {
        machine.record_trace(TraceCategory::Graphics3d, None, message);
    }
}

pub fn graphics_translation(machine: &IntMachine, id: ObjectId) -> Option<Point> {
    Some(machine.profile_graphics(id)?.state.translation())
}

pub fn take_renderer(machine: &mut IntMachine) -> Result<Renderer3dSlot, ExecutionError> {
    let factory = renderer_factory(machine);
    match machine.profile.renderer_slot()?.take() {
        Some(renderer) => Ok(renderer),
        None => Renderer3dSlot::default_software(factory),
    }
}

pub fn set_renderer(
    machine: &mut IntMachine,
    renderer: Renderer3dSlot,
) -> Result<(), ExecutionError> {
    *machine.profile.renderer_slot()? = Some(renderer);
    Ok(())
}

#[cfg(test)]
pub fn collect_with_roots(machine: &mut IntMachine, roots: &[Value]) -> Result<(), ExecutionError> {
    let original = machine.static_fields.len();
    machine
        .static_fields
        .try_reserve(roots.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    machine.static_fields.extend_from_slice(roots);
    let plan = machine.plan_collection(&[], &[]);
    machine.static_fields.truncate(original);
    machine.apply_collection(plan?, &mut [], None);
    Ok(())
}

pub fn install_byte_array(
    machine: &mut IntMachine,
    bytes: Vec<i8>,
) -> Result<ObjectId, ExecutionError> {
    machine.install_byte_array(bytes)
}

pub fn frame_local(frame: &IntFrame, slot: usize) -> Option<Value> {
    frame.locals.get(slot).copied().flatten()
}

pub fn tracing_graphics(machine: &IntMachine) -> bool {
    machine.trace_enabled(TraceCategory::Graphics3d)
}

pub fn frame_locals(machine: &IntMachine, frame: usize) -> Option<&[Option<Value>]> {
    Some(&machine.frames.get(frame)?.locals)
}

pub fn image_pixel_limit(machine: &IntMachine) -> usize {
    machine.heap_limits.image_bytes / 4
}

pub fn int_array_mut(machine: &mut IntMachine, value: Value) -> Result<&mut [i32], ExecutionError> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let record =
        heap_object_mut(&mut machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &mut record.body {
        ObjectBody::IntArray(words) => Ok(words),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub fn byte_array_pair(
    machine: &mut IntMachine,
    source: Value,
    destination: Value,
) -> Result<(&[i8], &mut [i8]), ExecutionError> {
    let [Value::Object(source), Value::Object(destination)] = [source, destination] else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let source = crate::profile::vm::object_index(&machine.objects, source)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let destination = crate::profile::vm::object_index(&machine.objects, destination)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let [source, destination] = machine
        .objects
        .get_disjoint_mut([source, destination])
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    match (&source.body, &mut destination.body) {
        (ObjectBody::ByteArray(data), ObjectBody::ByteArray(output)) => Ok((data, output)),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub fn exchange_renderer(
    machine: &mut IntMachine,
    renderer: Option<Renderer3dSlot>,
) -> Result<Option<Renderer3dSlot>, ExecutionError> {
    Ok(std::mem::replace(
        machine.profile.renderer_slot()?,
        renderer,
    ))
}

pub fn flush_screen_layer(machine: &mut IntMachine) -> Result<(), ExecutionError> {
    if let Some(profile) = machine.profile.midp_mut() {
        if let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(|renderer| renderer.resident_screen())
        {
            profile
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .flush_screen_layer(screen)?;
        }
    }
    Ok(())
}

pub fn mark_screen_rendered(machine: &mut IntMachine) -> Result<(), ExecutionError> {
    machine
        .profile
        .ui_mut()
        .ok_or(ExecutionError::InvalidHeapState)?
        .mark_screen_rendered();
    Ok(())
}

pub fn check_array_allocation(
    machine: &mut IntMachine,
    kind: ArrayKind,
    count: usize,
) -> Result<(), ExecutionError> {
    machine.array_allocation_budget(kind, count)
}

pub fn short_array_mut(
    machine: &mut IntMachine,
    id: ObjectId,
) -> Result<&mut [i16], ExecutionError> {
    let record =
        heap_object_mut(&mut machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &mut record.body {
        ObjectBody::ShortArray(words) => Ok(words),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub fn static_field_slot(
    program: &kilox_vm::execution::IntProgram,
    owner: &[u8],
    name: &[u8],
) -> Option<usize> {
    let owner_id = program.class_environment.id_for_name(owner)?;
    program
        .fields
        .iter()
        .find(|field| field.is_static && field.owner == owner_id && field.name == name)
        .map(|field| field.slot)
}

pub fn native_static(machine: &IntMachine, owner: &[u8], name: &[u8]) -> Option<Value> {
    machine
        .static_fields
        .get(static_field_slot(&machine.program, owner, name)?)
        .copied()
}

pub fn set_native_static(machine: &mut IntMachine, owner: &[u8], name: &[u8], value: Value) {
    if let Some(slot) = static_field_slot(&machine.program, owner, name) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = value;
        }
    }
}

use std::ops::{Deref, DerefMut};

/// Host 3D backend and an optional software renderer for CPU-owned images.
pub struct Renderer3dSlot {
    primary: Box<dyn kilox_host::Renderer3d + Send>,
    immediate_images: Option<Box<dyn kilox_host::Renderer3d + Send>>,
    software: Option<RendererFactory>,
}

impl Renderer3dSlot {
    pub(crate) fn new(
        renderer: Box<dyn kilox_host::Renderer3d + Send>,
        software: Option<RendererFactory>,
    ) -> Self {
        Self {
            primary: renderer,
            immediate_images: None,
            software,
        }
    }

    pub fn default_software(software: Option<RendererFactory>) -> Result<Self, ExecutionError> {
        let factory = software.ok_or(ExecutionError::UnsupportedClassOperation)?;
        Ok(Self::new(factory(), software))
    }

    pub fn for_mascot(
        &mut self,
        target: crate::profile::render_target::Info,
    ) -> &mut dyn kilox_host::Renderer3d {
        if matches!(target.place, crate::profile::render_target::Place::Image(_))
            && self.primary.prefers_cpu_immediate_images()
        {
            if let Some(software) = self.software {
                return &mut **self.immediate_images.get_or_insert_with(software);
            }
        }
        &mut *self.primary
    }

    pub(super) fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.primary.retain_textures(live);
        if let Some(images) = &mut self.immediate_images {
            images.retain_textures(live);
        }
    }

    pub(super) fn invalidate_caches(&mut self) {
        self.primary.invalidate_caches();
        if let Some(images) = &mut self.immediate_images {
            images.invalidate_caches();
        }
    }
}

impl std::fmt::Debug for Renderer3dSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer3dSlot(..)")
    }
}

impl Deref for Renderer3dSlot {
    type Target = dyn kilox_host::Renderer3d + Send;

    fn deref(&self) -> &Self::Target {
        &*self.primary
    }
}

impl DerefMut for Renderer3dSlot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.primary
    }
}

pub(crate) fn renderer_factory(machine: &IntMachine) -> Option<RendererFactory> {
    machine
        .program
        .class_environment
        .profile_factory
        .native_bindings()
        .map(|bindings| bindings.renderer)
}
