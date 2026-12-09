// SPDX-License-Identifier: GPL-3.0-only
//! Collection at VM-owned instruction boundaries; no host handles are roots.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::execution) enum AllocationNeed {
    Object,
    ObjectFields(usize),
    Array(usize),
    ArrayBatch {
        objects: usize,
        bytes: usize,
    },
    String(usize),
    ArrayStringBatch {
        objects: usize,
        array_bytes: usize,
        string_bytes: usize,
    },
    Audio(usize),
    Image(usize),
    ImageBatch {
        objects: usize,
        bytes: usize,
    },
}

pub(in crate::execution) fn incomplete_cleanup(
    engine: &mut IntMachine,
    contexts: &[SchedulerContext],
) -> bool {
    // A failed construction can leave an unreachable allocation. The complete
    // root plan distinguishes it from objects still being constructed in any
    // context. Preserve pressure-only collection for older bootstrap paths.
    if engine.incomplete_scan_from == engine.next_object_id {
        // An exception can dirty the cache even when no construction is tracked.
        engine.incomplete_clean = true;
        return false;
    }
    let start = engine
        .objects
        .partition_point(|record| record.id.0 < engine.incomplete_scan_from);
    let mut incomplete = engine.objects[start..]
        .iter()
        .filter(|object| !object.construction_complete);
    let Some(first) = incomplete.next() else {
        engine.incomplete_scan_from = engine.next_object_id;
        engine.incomplete_clean = true;
        return false;
    };
    engine.incomplete_scan_from = first.id.0;
    let incomplete = std::iter::once(first).chain(incomplete);
    let eager = engine.incomplete_cleanup_always
        || incomplete
            .clone()
            .any(|object| matches!(object.class, ClassId::User(_)));
    // An incomplete record still referenced directly by a frame cannot be
    // orphaned. Avoid traversing the entire heap to rediscover that root.
    let needs_cleanup = eager
        && incomplete
            .filter(|object| !frame_roots_object(&engine.frames, object.id))
            .any(|object| {
                !contexts
                    .iter()
                    .any(|context| frame_roots_object(&context.frames, object.id))
            });
    engine.incomplete_clean = !needs_cleanup;
    needs_cleanup
}

fn frame_roots_object(frames: &[IntFrame], id: ObjectId) -> bool {
    frames.iter().rev().any(|frame| {
        frame.invocation_receiver == Some(id)
            || frame
                .locals
                .iter()
                .flatten()
                .chain(&frame.stack)
                .any(|value| matches!(*value, Value::Object(object) | Value::UninitializedObject(object) if object == id))
    })
}

pub(in crate::execution) fn allocation_need(
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
    let program = &machine.program;
    let objects = &machine.objects;
    let instruction = program
        .methods
        .get(frame.method)?
        .instructions
        .get(frame.position)?;
    if machine.has_erroneous_class_init
        && class_init::will_throw_error(machine, frame, instruction.op)
    {
        return Some(AllocationNeed::Object);
    }
    match instruction.op {
        Op::Call(target)
            if program.methods[target].is_static
                && uses_implicit_monitor(&program.methods[target]) =>
        {
            class_reflection::find_class_mirror(
                &program.class_environment,
                objects,
                program.methods[target].owner,
            )
            .is_none()
            .then_some(AllocationNeed::Object)
        }
        Op::HttpCall(call) => http_connection::allocation_need(machine, frame, call),
        Op::GetStatic(field) => http_connection::static_string(&program.fields[field])
            .map(|text| AllocationNeed::String(text.len() * 2)),
        Op::CallInstance(site_id) => {
            let flags = machine.call_site_flags.get(site_id).copied().unwrap_or(0);
            if flags != 0 {
                if let Some(site) = program.call_sites.get(site_id) {
                    if flags & CALL_SITE_MAY_HTTP != 0 {
                        let Some(start) = frame.stack.len().checked_sub(site.parameters.len() + 1)
                        else {
                            return Some(AllocationNeed::Object);
                        };
                        let target = match frame.stack.get(start) {
                            Some(Value::Object(id)) => heap_object(objects, *id)
                                .and_then(|object| site.target_for(object.class)),
                            _ => None,
                        };
                        if let Some(call) = target
                            .and_then(|target| program.methods.get(target))
                            .and_then(http_connection::native_call)
                        {
                            return http_connection::allocation_need(machine, frame, call);
                        }
                    }
                    if flags & CALL_SITE_MAY_BYTE_IO != 0 {
                        return Some(byte_io::allocation_need(program, frame, objects));
                    }
                }
            }
            Some(AllocationNeed::Object)
        }
        Op::ByteIo(_) if machine.uses_byte_io => {
            Some(byte_io::allocation_need(program, frame, objects))
        }
        Op::ByteIo(IoCall::Input(_)) => Some(AllocationNeed::Object),
        Op::MidletAppProperty(_) => {
            let start = frame.stack.len().checked_sub(2)?;
            let receiver = frame.stack[start];
            let key = frame.stack[start + 1];
            if receiver == Value::Null || key == Value::Null {
                return Some(AllocationNeed::Object);
            }
            let Ok(key) = machine.string_value(key) else {
                return Some(AllocationNeed::Object);
            };
            services
                .and_then(|services| services.app_property(key.as_units()))
                .map(|value| AllocationNeed::String(value.encode_utf16().count() * 2))
        }
        Op::MidletPlatformRequest(_) | Op::LinkageError => Some(AllocationNeed::Object),
        Op::ThrowableTraceFrame => checked_exception::trace_frame_allocation_need(machine, frame),
        Op::StringLiteral(index) => {
            if machine
                .literal_string_ids
                .get(index)
                .and_then(|cached| *cached)
                .is_some_and(|id| {
                    heap_object(objects, id).is_some_and(|object| {
                        matches!(object.body, ObjectBody::String { interned: true, .. })
                    })
                })
            {
                None
            } else {
                Some(AllocationNeed::String(
                    program.string_literals.get(index)?.as_units().len() * 2,
                ))
            }
        }
        Op::StringInit(StringConstructor::Buffer) => None,
        Op::StringCall(_) | Op::StringInit(_) => {
            Some(super::strings::allocation_need(program, frame, objects))
        }
        Op::DoubleText(DoubleTextCall::ParseDouble) => Some(AllocationNeed::Object),
        Op::DoubleText(DoubleTextCall::ToString) => {
            // Covers a shortest binary64 spelling, including its sign and exponent.
            Some(AllocationNeed::String(32 * 2))
        }
        Op::NativeCall(id) => natives::gc_budget::allocation_need(id, machine, frame, services),
        Op::FloatText(_) => Some(AllocationNeed::String(32 * 2)),
        Op::SystemCall(SystemCall::GetProperty) => {
            system::property_allocation_need(machine, *frame.stack.last()?, services)
        }
        Op::BoxedIntegral(call) => {
            if call.result() == ValueType::Reference(ClassId::String) {
                Some(AllocationNeed::String(65 * 2))
            } else if call.can_throw(ClassId::NumberFormatException)
                || call.can_throw(ClassId::NullPointerException)
            {
                Some(AllocationNeed::Object)
            } else {
                None
            }
        }
        Op::Media(call) => Some(media::allocation_need(call, frame, services, machine)),
        Op::ClassCall(call) => Some(class_reflection::allocation_need(machine, frame, call)),
        Op::RmsCall(rms_binding::RmsCall::GetRecord) => rms::record_read_allocation(
            frame,
            objects,
            services.and_then(SessionServiceHandler::rms_records),
        ),
        Op::RmsCall(_) => Some(AllocationNeed::Object),
        Op::GameCanvasInit => {
            let (width, height) = machine.ui.as_ref()?.screen.dimensions();
            Some(AllocationNeed::Image(width as usize * height as usize * 4))
        }
        Op::GameCanvas(_) => Some(AllocationNeed::Object),
        Op::Form(_) => Some(AllocationNeed::Object),
        Op::NewMultiArray { class, dimensions } => {
            let start = frame.stack.len().checked_sub(usize::from(dimensions))?;
            match multi_array::plan(
                &program.class_environment,
                class,
                &frame.stack[start..],
                machine.heap_limits,
            )
            .ok()?
            {
                Some((objects, bytes)) => Some(AllocationNeed::ArrayBatch { objects, bytes }),
                None => Some(AllocationNeed::Object),
            }
        }
        Op::NewArray(_) | Op::NewTypedArray(_) => {
            let kind = if let Op::NewArray(kind) = instruction.op {
                kind
            } else {
                ArrayKind::Reference
            };
            let Some(Value::Int(length)) = frame.stack.last() else {
                return None;
            };
            if *length <= 0 {
                return Some(AllocationNeed::Object);
            }
            Some(AllocationNeed::Array(
                (*length as usize).saturating_mul(kind.element_bytes()),
            ))
        }
        Op::Lcdui(call) => {
            if let LcduiCall::StreamImage(stream_call) = call {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return image_stream::allocation_need(stream_call, args, objects);
            }
            if call == LcduiCall::CreateEncodedImage {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::encoded_image_allocation(args, objects));
            }
            if call == LcduiCall::CreateNamedImage {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                let caller = program.methods.get(frame.method)?.owner;
                return Some(lcdui::named_image_allocation(
                    machine, caller, args, services,
                ));
            }
            if call == LcduiCall::CreateImageCopy {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::copy_image_allocation(args, objects));
            }
            if call == LcduiCall::CreateImageRegion {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::region_image_allocation(args, objects));
            }
            if call == LcduiCall::Ui(super::ui::UiCall::GetKeyName) {
                return Some(AllocationNeed::String(32));
            }
            if matches!(call, LcduiCall::CreateImage | LcduiCall::CreateRgbImage) {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                let first = usize::from(call == LcduiCall::CreateRgbImage);
                if let (Value::Int(width), Value::Int(height)) = (args[first], args[first + 1]) {
                    if width > 0 && height > 0 {
                        return Some(AllocationNeed::Image(
                            (width as usize)
                                .saturating_mul(height as usize)
                                .saturating_mul(4),
                        ));
                    }
                }
            }
            Some(AllocationNeed::Object)
        }
        Op::AllocateObject(class) => {
            if matches!(class, ClassId::User(_)) {
                Some(AllocationNeed::ObjectFields(
                    program
                        .class_environment
                        .class(class)?
                        .instance_layout
                        .len(),
                ))
            } else {
                Some(AllocationNeed::Object)
            }
        }
        Op::New(_)
        | Op::Divide
        | Op::Remainder
        | Op::DivideLong
        | Op::RemainderLong
        | Op::ArrayLength
        | Op::ArrayLoad(_)
        | Op::ArrayStore(_)
        | Op::ArrayCopy
        | Op::Call(_)
        | Op::GetField(_, _)
        | Op::PutField(_, _)
        | Op::MonitorEnter
        | Op::MonitorExit
        | Op::Throw
        | Op::CheckCast(_) => Some(AllocationNeed::Object),
        Op::JavaThread(java_thread::ThreadCall::GetName) => Some(AllocationNeed::String(12)),
        Op::JavaThread(_) | Op::MidletNotify(_, _) => Some(AllocationNeed::Object),
        _ => None,
    }
}

fn string_under_pressure(engine: &IntMachine, requested: usize) -> bool {
    engine.string_budget(requested).is_err()
}

pub(in crate::execution) fn array_under_pressure(engine: &IntMachine, requested: usize) -> bool {
    array_bytes(engine)
        .and_then(|used| used.checked_add(requested))
        .is_none_or(|total| total > engine.heap_limits.array_bytes)
}

pub(in crate::execution) fn array_bytes(engine: &IntMachine) -> Option<usize> {
    Some(engine.fixed_array_bytes)
}

pub(in crate::execution) fn under_pressure(engine: &IntMachine, need: AllocationNeed) -> bool {
    let object_count = match need {
        AllocationNeed::ImageBatch { objects, .. } | AllocationNeed::ArrayBatch { objects, .. } => {
            objects
        }
        AllocationNeed::ArrayStringBatch { objects, .. } => objects,
        _ => 1,
    };
    if engine.objects.len().saturating_add(object_count) > engine.heap_limits.object_records {
        return true;
    }
    match need {
        AllocationNeed::Object => false,
        AllocationNeed::ObjectFields(requested) => engine
            .heap_limits
            .instance_field_slots
            .is_some_and(|limit| {
                engine
                    .tracked_user_instance_field_slots()
                    .and_then(|used| used.checked_add(requested))
                    .is_none_or(|total| total > limit)
            }),
        AllocationNeed::Audio(bytes) => {
            media::audio_under_pressure_for_players(&engine.objects, &engine.player_objects, bytes)
        }
        AllocationNeed::String(requested) => string_under_pressure(engine, requested),
        AllocationNeed::ArrayStringBatch {
            array_bytes,
            string_bytes,
            ..
        } => {
            array_under_pressure(engine, array_bytes) || string_under_pressure(engine, string_bytes)
        }
        AllocationNeed::Array(requested) => array_under_pressure(engine, requested),
        AllocationNeed::ArrayBatch { bytes, .. } => array_under_pressure(engine, bytes),
        AllocationNeed::Image(requested)
        | AllocationNeed::ImageBatch {
            bytes: requested, ..
        } => engine
            .image_bytes
            .checked_add(requested)
            .is_none_or(|total| total > engine.heap_limits.image_bytes),
    }
}

pub(in crate::execution) struct CollectionPlan {
    marked: Vec<bool>,
    weak_references_to_clear: Vec<(usize, usize)>,
    pub reclaimed: usize,
    pub reclaims_incomplete: bool,
}

struct Marker<'a> {
    objects: &'a super::heap::ObjectHeap,
    environment: &'a ClassEnvironment,
    referent_slot: Option<usize>,
    marked: Vec<bool>,
    pending: Vec<usize>,
}

impl<'a> Marker<'a> {
    fn new(
        objects: &'a super::heap::ObjectHeap,
        environment: &'a ClassEnvironment,
        referent_slot: Option<usize>,
    ) -> Result<Self, ExecutionError> {
        let mut marked = Vec::new();
        marked
            .try_reserve_exact(objects.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        marked.resize(objects.len(), false);
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(objects.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        Ok(Self {
            objects,
            environment,
            referent_slot,
            marked,
            pending,
        })
    }

    fn object(&mut self, id: ObjectId) -> Result<(), ExecutionError> {
        let index = object_index(self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if !self.marked[index] {
            self.marked[index] = true;
            self.pending.push(index);
        }
        Ok(())
    }

    fn value(&mut self, value: Value) -> Result<(), ExecutionError> {
        match value {
            Value::Object(id) | Value::UninitializedObject(id) => self.object(id),
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {
                Ok(())
            }
        }
    }

    fn frames(&mut self, frames: &[IntFrame]) -> Result<(), ExecutionError> {
        for frame in frames {
            if let Some(id) = frame.invocation_receiver {
                self.object(id)?;
            }
            // Even verifier-unusable locals can contain saved references.
            for value in frame.locals.iter().flatten().chain(&frame.stack) {
                self.value(*value)?;
            }
        }
        Ok(())
    }

    fn finish(mut self, ui: Option<&ui::UiState>) -> Result<CollectionPlan, ExecutionError> {
        let objects = self.objects;
        while let Some(index) = self.pending.pop() {
            if let Some(canvas) = ui.and_then(|ui| ui.canvas(objects[index].id)) {
                for id in canvas.commands.iter().copied().chain(canvas.listener) {
                    self.object(id)?;
                }
                if let Some(game) = &canvas.game {
                    self.object(game.buffer)?;
                }
            } else if let Some(screen) = ui.and_then(|ui| ui.screen_state(objects[index].id)) {
                for id in screen.commands.iter().copied().chain(screen.listener) {
                    self.object(id)?;
                }
            }
            if let Some(fields) = objects[index].instance_fields() {
                for (slot, value) in fields.iter().enumerate() {
                    if Some(slot) == self.referent_slot
                        && reference::is_weak_reference(self.environment, objects[index].class)
                    {
                        continue;
                    }
                    self.value(*value)?;
                }
            }
            match &objects[index].body {
                ObjectBody::ReferenceArray(values) => {
                    for id in values.iter().copied().filter(|id| id.0 != 0) {
                        self.object(id)?;
                    }
                }
                ObjectBody::Graphics { target, font, .. } => {
                    match target {
                        GraphicsTarget::Image(image) => self.object(*image)?,
                        GraphicsTarget::Screen { canvas, .. } => self.object(*canvas)?,
                    }
                    if let Some(font) = font {
                        self.object(*font)?;
                    }
                }
                ObjectBody::Display { midlet } => self.object(*midlet)?,
                ObjectBody::Form(form) => {
                    for id in form.object_edges() {
                        self.object(id)?;
                    }
                }
                ObjectBody::Player(player) => {
                    for id in media::player_references(player) {
                        self.object(id)?;
                    }
                }
                ObjectBody::RecordStore { listeners, .. } => {
                    for &id in listeners {
                        self.object(id)?;
                    }
                }
                ObjectBody::Instance(_)
                | ObjectBody::PackageInput(_)
                | ObjectBody::String { .. }
                | ObjectBody::IntArray(_)
                | ObjectBody::ByteArray(_)
                | ObjectBody::BooleanArray(_)
                | ObjectBody::CharArray(_)
                | ObjectBody::ShortArray(_)
                | ObjectBody::LongArray(_)
                | ObjectBody::FloatArray(_)
                | ObjectBody::DoubleArray(_)
                | ObjectBody::Font(_)
                | ObjectBody::Image(_) => {}
            }
        }
        let mut weak_references_to_clear = Vec::new();
        if let Some(referent_slot) = self.referent_slot {
            for (index, object) in objects.iter().enumerate() {
                if !self.marked[index]
                    || !reference::is_weak_reference(self.environment, object.class)
                {
                    continue;
                }
                let value = object
                    .instance_fields()
                    .and_then(|fields| fields.get(referent_slot))
                    .copied()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if let Value::Object(referent) = value {
                    let referent_index =
                        object_index(objects, referent).ok_or(ExecutionError::InvalidHeapState)?;
                    if !self.marked[referent_index] {
                        weak_references_to_clear
                            .try_reserve(1)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        weak_references_to_clear.push((index, referent_slot));
                    }
                } else if value != Value::Null {
                    return Err(ExecutionError::InvalidHeapState);
                }
            }
        }
        let reclaimed = self.marked.iter().filter(|marked| !**marked).count();
        let reclaims_incomplete = objects
            .iter()
            .zip(&self.marked)
            .any(|(object, marked)| !marked && !object.construction_complete);
        Ok(CollectionPlan {
            marked: self.marked,
            weak_references_to_clear,
            reclaimed,
            reclaims_incomplete,
        })
    }
}

impl IntMachine {
    pub(in crate::execution) fn plan_collection(
        &self,
        contexts: &[SchedulerContext],
        monitors: &[Option<MonitorRecord>],
    ) -> Result<CollectionPlan, ExecutionError> {
        let mut marker = Marker::new(
            &self.objects,
            &self.program.class_environment,
            reference::referent_slot(&self.program),
        )?;
        if let Some(id) = self.out_of_memory {
            marker.object(id)?;
        }
        for object in &self.objects {
            if matches!(object.body, ObjectBody::String { interned: true, .. })
                || matches!(object.body, ObjectBody::RecordStore { opens, .. } if opens != 0)
                || media::active_player(object)
            {
                marker.object(object.id)?;
            }
        }
        marker.frames(&self.frames)?;
        for value in &self.static_fields {
            marker.value(*value)?;
        }
        if self.program.launch_constructor().is_some() {
            marker.object(ObjectId(1))?;
        }
        if let MachineOutcome::Uncaught(id) = self.outcome {
            marker.object(id)?;
        }
        for context in contexts {
            marker.frames(&context.frames)?;
            if let Some(id) = context.guest_thread {
                marker.object(id)?;
            }
            if let Some(id) = context.implicit_thread {
                marker.object(id)?;
            }
            if let Some(SchedulerTerminalOutcome::Uncaught(id)) = context.terminal {
                marker.object(id)?;
            }
            match context.blocked {
                Some(SchedulerBlock::Monitor(id))
                | Some(SchedulerBlock::ObjectWait { object: id, .. })
                | Some(SchedulerBlock::ObjectWaitReacquire { object: id, .. })
                | Some(SchedulerBlock::ThreadJoin { thread: id, .. })
                | Some(SchedulerBlock::ServiceRepaints(id)) => marker.object(id)?,
                _ => {}
            }
        }
        for (index, monitor) in monitors.iter().enumerate().take(self.objects.len()) {
            if monitor.as_ref().is_some_and(|monitor| {
                monitor.owner_thread.is_some() || !monitor.entry_queue.is_empty()
            }) {
                marker.object(
                    self.objects
                        .get(index)
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .id,
                )?;
            }
        }
        if let Some(ui) = &self.ui {
            for id in [
                ui.display,
                ui.current,
                ui.pending.flatten(),
                ui.pending_alert_return,
                ui.alert.and_then(|alert| alert.return_to),
            ]
            .into_iter()
            .flatten()
            .chain(ui.serial_runnables.iter().copied())
            {
                marker.object(id)?;
            }
            if let Some(active) = ui.active {
                marker.object(active.displayable)?;
                if let Some(graphics) = active.graphics {
                    marker.object(graphics)?;
                }
                if let Some(delivery) = active.delivery {
                    marker.object(delivery.receiver)?;
                    marker.object(delivery.argument)?;
                }
            }
            for waiter in &ui.service_waiters {
                marker.object(waiter.canvas)?;
            }
            for batch in &ui.service_batches {
                for waiter in &batch.waiters {
                    marker.object(waiter.canvas)?;
                }
                if let Some(parent) = batch.parent {
                    marker.object(parent.displayable)?;
                    if let Some(graphics) = parent.graphics {
                        marker.object(graphics)?;
                    }
                    if let Some(delivery) = parent.delivery {
                        marker.object(delivery.receiver)?;
                        marker.object(delivery.argument)?;
                    }
                }
            }
        }
        marker.finish(self.ui.as_ref())
    }

    pub(in crate::execution) fn apply_collection(
        &mut self,
        plan: CollectionPlan,
        monitors: &mut [Option<MonitorRecord>],
        active_monitors: Option<&mut Vec<usize>>,
    ) {
        debug_assert_eq!(plan.marked.len(), self.objects.len());
        if !monitors.is_empty() {
            let mut destination = 0;
            for (source, marked) in plan.marked.iter().copied().enumerate() {
                if marked {
                    if source != destination {
                        monitors[destination] = monitors[source].take();
                    }
                    destination += 1;
                } else {
                    monitors[source] = None;
                }
            }
            for monitor in &mut monitors[destination..] {
                *monitor = None;
            }
            if let Some(active) = active_monitors {
                active.clear();
                for (i, slot) in monitors.iter().enumerate().take(destination) {
                    if slot.is_some() {
                        active.push(i);
                    }
                }
            }
        }
        for (object_index, referent_slot) in plan.weak_references_to_clear {
            if let Some(referent) = self
                .objects
                .get_mut(object_index)
                .and_then(ObjectRecord::instance_fields_mut)
                .and_then(|fields| fields.get_mut(referent_slot))
            {
                *referent = Value::Null;
            }
        }
        let mut index = 0;
        self.objects.retain(|object| {
            let keep = plan.marked[index];
            index += 1;
            if !keep {
                self.string_bytes -= object.string_bytes();
                self.image_bytes -= object.image_bytes();
                self.fixed_array_bytes -= object.fixed_array_bytes();
            }
            keep
        });
        if let Some(renderer) = &mut self.renderer_3d {
            renderer.retain_textures(&mut |owner| {
                heap_object(&self.objects, ObjectId(owner)).is_some()
            });
            if let Some(screen) = renderer.resident_screen() {
                screen.retain_offscreen(&mut |owner| {
                    heap_object(&self.objects, ObjectId(owner)).is_some()
                });
            }
        }
        if !self.player_objects.is_empty() {
            self.player_objects
                .retain(|&id| heap_object(&self.objects, id).is_some());
        }
        // Canvas, Form, and pure-Java Screen registry entries are weak; current/pending/active selections are roots.
        if let Some(ui) = &mut self.ui {
            ui.retain_live_objects(&self.objects);
        }
        self.user_instance_field_slots_total = None;
        self.incomplete_clean = true;
        self.gc_collections = self.gc_collections.saturating_add(1);
        self.gc_reclaimed_objects = self
            .gc_reclaimed_objects
            .saturating_add(plan.reclaimed as u64);
    }
}

#[cfg(test)]
mod tests;
