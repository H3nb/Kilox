// SPDX-License-Identifier: GPL-3.0-only
//! Collection at VM-owned instruction boundaries; no host handles are roots.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum AllocationNeed {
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
    StringBuffer(usize),
    Image(usize),
    ImageBatch {
        objects: usize,
        bytes: usize,
    },
}

pub(super) fn incomplete_cleanup(engine: &mut IntMachine, contexts: &[SchedulerContext]) -> bool {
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

pub(super) fn allocation_need(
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
        Op::ByteIo(_) | Op::ByteIoInit(_) if machine.uses_byte_io => {
            Some(byte_io::allocation_need(program, frame, objects))
        }
        Op::ByteIo(IoCall::Input(_)) | Op::ByteInputInit(_) => Some(AllocationNeed::Object),
        Op::DataInputDecode(data_input::Decode::ModifiedUtf) => {
            let bytes = match frame.stack.last() {
                Some(Value::Object(id)) => {
                    machine.byte_array(*id).map_or(0, |array| array.len() * 2)
                }
                _ => 0,
            };
            Some(AllocationNeed::String(bytes))
        }
        Op::DataOutputEncode(data_output::Encode::ModifiedUtf) => {
            Some(data_output::allocation_need(machine, frame))
        }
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
        Op::MidletPlatformRequest(_) => Some(AllocationNeed::Object),
        Op::PrintEncode(kind) => Some(print_stream::allocation_need(
            machine,
            kind,
            *frame.stack.last()?,
        )),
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
        Op::StringCall(_) | Op::StringInit(_) => {
            Some(super::strings::allocation_need(program, frame, objects))
        }
        Op::StringBuffer(_) | Op::StringBufferInit(_) => {
            super::string_buffer::allocation_need(program, frame, objects)
        }
        Op::DoubleText(DoubleTextCall::ParseDouble) => Some(AllocationNeed::Object),
        Op::DoubleText(DoubleTextCall::ToString) => {
            // Covers a shortest binary64 spelling, including its sign and exponent.
            Some(AllocationNeed::String(32 * 2))
        }
        Op::NativeCall(natives::NativeId::M3gZlibInflate) => {
            let expected = match frame.locals.get(3).copied().flatten() {
                Some(Value::Int(length)) => usize::try_from(length).ok(),
                _ => None,
            };
            Some(expected.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        Op::NativeCall(natives::NativeId::NokiaCreateImage) => {
            match (
                frame.locals.first().copied().flatten(),
                frame.locals.get(1).copied().flatten(),
            ) {
                (Some(Value::Int(width)), Some(Value::Int(height))) if width > 0 && height > 0 => {
                    Some(AllocationNeed::Image(
                        (width as usize)
                            .saturating_mul(height as usize)
                            .saturating_mul(4),
                    ))
                }
                _ => Some(AllocationNeed::Object),
            }
        }
        Op::NativeCall(natives::NativeId::MascotLoadFigure) => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => match heap_object(objects, id).map(|obj| &obj.body) {
                    Some(ObjectBody::ByteArray(data)) => {
                        kilox_3d::mascot::Mbac::parse(data).map(|model| {
                            model
                                .decoded_words()
                                .saturating_mul(ArrayKind::Int.element_bytes())
                        })
                    }
                    _ => None,
                },
                _ => None,
            };
            Some(bytes.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        Op::NativeCall(natives::NativeId::MascotLoadActionTable) => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => match heap_object(objects, id).map(|obj| &obj.body) {
                    Some(ObjectBody::ByteArray(data)) => {
                        kilox_3d::mascot::Mtra::parse(data).map(|table| {
                            table
                                .decoded_words()
                                .saturating_mul(ArrayKind::Int.element_bytes())
                        })
                    }
                    _ => None,
                },
                _ => None,
            };
            Some(bytes.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        Op::NativeCall(natives::NativeId::MediaToneSetSequence) => {
            Some(AllocationNeed::Audio(16_000 * 8 * 2))
        }
        Op::NativeCall(natives::NativeId::NokiaSoundCreateFreq) => {
            let ms = match frame.locals.get(1).copied().flatten() {
                Some(Value::Long(duration)) if duration > 0 => duration.min(4_000) as usize,
                _ => 0,
            };
            let samples = ((ms * 16_000) / 1_000).max(usize::from(ms > 0));
            Some(AllocationNeed::Audio(samples.saturating_mul(2)))
        }
        Op::NativeCall(natives::NativeId::NokiaSoundCreateData) => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => machine
                    .byte_array(id)
                    .map_or(0, |data| data.len().saturating_mul(4)),
                _ => 0,
            };
            Some(AllocationNeed::Audio(bytes))
        }
        Op::NativeCall(
            natives::NativeId::RuntimeFreeMemory | natives::NativeId::RuntimeTotalMemory,
        ) => None,
        Op::NativeCall(_) => Some(AllocationNeed::Object),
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
        Op::TimerCall(_) => Some(AllocationNeed::Object),
        Op::Media(call) => Some(media::allocation_need(call, frame, services, machine)),
        Op::ClassCall(call) => Some(class_reflection::allocation_need(machine, frame, call)),
        Op::RmsCall(rms_binding::RmsCall::GetRecord) => rms::record_read_allocation(
            frame,
            objects,
            services.and_then(SessionServiceHandler::rms_records),
        ),
        Op::RmsEnumeration(call) => rms_enumeration::allocation_need(
            call,
            frame,
            objects,
            services.and_then(|services| services.rms_records()),
        ),
        Op::RmsCall(_) => Some(AllocationNeed::Object),
        Op::GameCanvasInit => {
            let (width, height) = machine.ui.as_ref()?.screen.dimensions();
            Some(AllocationNeed::Image(width as usize * height as usize * 4))
        }
        Op::GameCanvas(_) => Some(AllocationNeed::Object),
        Op::Form(call) => Some(form::allocation_need(call, frame, objects)),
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
            let kind = match instruction.op {
                Op::NewArray(kind) => kind,
                Op::NewTypedArray(_) => ArrayKind::Reference,
                _ => unreachable!("array allocation"),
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

pub(super) fn array_under_pressure(engine: &IntMachine, requested: usize) -> bool {
    array_bytes(engine)
        .and_then(|used| used.checked_add(requested))
        .is_none_or(|total| total > engine.heap_limits.array_bytes)
}

pub(super) fn array_bytes(engine: &IntMachine) -> Option<usize> {
    // Java arrays have fixed lengths. RMS enumeration buffers share the budget
    // but can change during an enumeration.
    if engine.record_enumeration_count == 0 {
        Some(engine.fixed_array_bytes)
    } else {
        engine
            .objects
            .iter()
            .try_fold(engine.fixed_array_bytes, |used, object| {
                match &object.body {
                    ObjectBody::RecordEnumeration(state) => {
                        used.checked_add(rms_enumeration::heap_bytes(state)?)
                    }
                    _ => Some(used),
                }
            })
    }
}

pub(super) fn under_pressure(engine: &IntMachine, need: AllocationNeed) -> bool {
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
        AllocationNeed::StringBuffer(requested) => engine
            .string_buffer_bytes
            .checked_add(requested)
            .is_none_or(|total| total > super::string_buffer::MAX_BUFFER_BYTES),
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

pub(super) struct CollectionPlan {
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
                    for id in form
                        .items
                        .iter()
                        .copied()
                        .chain(form.title)
                        .chain(form.listener)
                        .chain(form.commands.iter().copied())
                        .chain(form.command_listener)
                    {
                        self.object(id)?;
                    }
                }
                ObjectBody::StringItem(item)
                | ObjectBody::TextField(form::TextFieldState { item, .. }) => {
                    for id in [item.label, item.text, item.owner].into_iter().flatten() {
                        self.object(id)?;
                    }
                }
                ObjectBody::Alert(alert) => {
                    for id in [
                        alert.title,
                        alert.text,
                        alert.image,
                        alert.image_snapshot,
                        alert.alert_type,
                        alert.listener,
                    ]
                    .into_iter()
                    .flatten()
                    .chain(alert.commands.iter().copied())
                    {
                        self.object(id)?;
                    }
                }
                ObjectBody::List(state) => {
                    for id in state
                        .title
                        .into_iter()
                        .chain(state.listener)
                        .chain(state.select)
                        .chain(state.commands.iter().copied())
                    {
                        self.object(id)?;
                    }
                    for element in &state.choices.elements {
                        for id in std::iter::once(element.text)
                            .chain(element.source)
                            .chain(element.snapshot)
                        {
                            self.object(id)?;
                        }
                    }
                }
                ObjectBody::ChoiceGroup(group) => {
                    for id in [group.item.label, group.item.owner].into_iter().flatten() {
                        self.object(id)?;
                    }
                    for element in &group.choices.elements {
                        for id in [Some(element.text), element.source, element.snapshot]
                            .into_iter()
                            .flatten()
                        {
                            self.object(id)?;
                        }
                    }
                }
                ObjectBody::Player(player) => {
                    for id in media::player_references(player) {
                        self.object(id)?;
                    }
                }
                ObjectBody::RecordEnumeration(state) => {
                    for id in rms_enumeration::references(state) {
                        self.object(id)?;
                    }
                }
                ObjectBody::Instance(_)
                | ObjectBody::PackageInput(_)
                | ObjectBody::String { .. }
                | ObjectBody::StringBuffer(_)
                | ObjectBody::IntArray(_)
                | ObjectBody::ByteArray(_)
                | ObjectBody::BooleanArray(_)
                | ObjectBody::CharArray(_)
                | ObjectBody::ShortArray(_)
                | ObjectBody::LongArray(_)
                | ObjectBody::FloatArray(_)
                | ObjectBody::DoubleArray(_)
                | ObjectBody::RecordStore { .. }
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
    pub(super) fn plan_collection(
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
        for task in timer::pending_tasks(&self.program, &self.objects) {
            marker.object(task)?;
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

    pub(super) fn apply_collection(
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
            let Some(referent) = self
                .objects
                .get_mut(object_index)
                .and_then(ObjectRecord::instance_fields_mut)
                .and_then(|fields| fields.get_mut(referent_slot))
            else {
                unreachable!("weak referent was validated while planning collection")
            };
            *referent = Value::Null;
        }
        let mut index = 0;
        self.objects.retain(|object| {
            let keep = plan.marked[index];
            index += 1;
            if !keep {
                self.string_bytes -= object.string_bytes();
                self.string_buffer_bytes -= object.string_buffer_bytes();
                self.image_bytes -= object.image_bytes();
                self.fixed_array_bytes -= object.fixed_array_bytes();
                self.record_enumeration_count -=
                    usize::from(matches!(object.body, ObjectBody::RecordEnumeration(_)));
            }
            keep
        });
        if let Some(renderer) = &mut self.renderer_3d {
            renderer.retain_textures(&mut |owner| {
                heap_object(&self.objects, ObjectId(owner)).is_some()
            });
        }
        if !self.player_objects.is_empty() {
            self.player_objects
                .retain(|&id| heap_object(&self.objects, id).is_some());
        }
        // Canvas and pure-Java Screen registry entries are weak; current/pending/active selections are roots.
        if let Some(ui) = &mut self.ui {
            ui.canvases
                .retain(|canvas| heap_object(&self.objects, canvas.id).is_some());
            ui.screens
                .retain(|screen| heap_object(&self.objects, screen.id).is_some());
        }
        self.user_instance_field_slots_total = None;
        self.incomplete_clean = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::archive::PackageArchive;
    use crate::surface::Surface;

    const MONITOR_PROOF: &[u8] =
        include_bytes!("../../../../tests/fixtures/compiled/MonitorProof.class");
    const MONITOR_ROOTS: &[(&[u8], &[u8])] = &[
        (b"owner", b"()I"),
        (b"contender", b"()I"),
        (b"busy", b"()I"),
    ];

    fn machine() -> IntMachine {
        IntMachine::new(
            IntProgram::prepare_class_bundle_from_jar(
                include_bytes!("../../../../tests/fixtures/gc-proof-45_3.jar"),
                b"GcProof",
                b"makeGarbage",
                b"()I",
            )
            .unwrap(),
        )
    }

    #[test]
    fn empty_incomplete_frontier_clears_the_dirty_collection_flag() {
        let mut engine = machine();
        engine.incomplete_clean = false;

        assert_eq!(engine.incomplete_scan_from, engine.next_object_id);
        assert!(!incomplete_cleanup(&mut engine, &[]));
        assert!(engine.incomplete_clean);
    }

    #[test]
    fn http_registration_preserves_byte_array_output_growth_preflight() {
        let mut program = IntProgram::prepare_class_bundle_from_jar(
            include_bytes!("../../../../tests/fixtures/byte-array-output-45_3.jar"),
            b"ByteArrayOutputProof",
            b"pressureAndRetainedAliases",
            b"()I",
        )
        .unwrap();
        http_connection::register_classes(&mut program.class_environment);
        assert!(http_connection::uses(&program));
        assert!(byte_io::uses(&program));
        let mut machine = IntMachine::new(program);

        for _ in 0..2_000 {
            let frame = machine.frames.last().unwrap();
            let instruction = &machine.program.methods[frame.method].instructions[frame.position];
            if let Op::CallInstance(site_id) = &instruction.op {
                let site = &machine.program.call_sites[*site_id];
                if site.name == b"write" && site.descriptor == b"(I)V" {
                    let start = frame.stack.len() - site.parameters.len() - 1;
                    let Some(Value::Object(receiver)) = frame.stack.get(start) else {
                        panic!("write receiver");
                    };
                    let object = heap_object(&machine.objects, *receiver).unwrap();
                    let targets_byte_io = site
                        .target_for(object.class)
                        .and_then(|target| machine.program.methods.get(target))
                        .and_then(byte_io::native_call)
                        .is_some();
                    let count = machine
                        .instance_field_for_class(
                            *receiver,
                            b"java/io/ByteArrayOutputStream",
                            b"count",
                            b"I",
                        )
                        .unwrap();
                    let buffer = machine
                        .instance_field_for_class(
                            *receiver,
                            b"java/io/ByteArrayOutputStream",
                            b"buf",
                            b"[B",
                        )
                        .unwrap();
                    if targets_byte_io
                        && count == Value::Int(1)
                        && matches!(buffer, Value::Object(id) if machine.byte_array(id).is_some_and(|bytes| bytes.len() == 1))
                    {
                        let actual = allocation_need(&machine, frame, None);
                        let byte_io =
                            byte_io::allocation_need(&machine.program, frame, &machine.objects);
                        let describe = |need: Option<&AllocationNeed>| match need {
                            None => "None".to_owned(),
                            Some(AllocationNeed::Object) => "Object".to_owned(),
                            Some(AllocationNeed::Array(bytes)) => format!("Array({bytes})"),
                            Some(_) => "Other".to_owned(),
                        };
                        assert!(
                            matches!(actual, Some(AllocationNeed::Array(2))),
                            "gc={}, byte_io={}, callsite={:?}",
                            describe(actual.as_ref()),
                            describe(Some(&byte_io)),
                            site
                        );
                        return;
                    }
                }
            }
            assert!(matches!(
                machine.step(),
                Step::Advanced { .. } | Step::GarbageCollected { .. }
            ));
        }
        panic!("ByteArrayOutputStream growth site was not reached");
    }

    #[test]
    fn http_call_preflight_covers_component_and_response_strings() {
        let archive = PackageArchive::open(include_bytes!(
            "../../../../tests/fixtures/midp-http-get-45_3.jar"
        ))
        .unwrap();
        let entries = [
            (
                b"HttpGetProof".as_slice(),
                b"readBody".as_slice(),
                b"()I".as_slice(),
            ),
            (b"HttpGetProof", b"observer", b"()I"),
        ];
        let program =
            IntProgram::prepare_session_bundle_from_archive(&archive, &entries, &[]).unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        let mut checked_component = false;

        for _ in 0..2_000 {
            let frame = machine.contexts[0].frames.last().unwrap();
            let instruction =
                &machine.engine.program.methods[frame.method].instructions[frame.position];
            if let Op::CallInstance(site_id) = &instruction.op {
                let site = &machine.engine.program.call_sites[*site_id];
                if site.name == b"getHost" {
                    let need = allocation_need(&machine.engine, frame, None);
                    assert!(
                        matches!(need, Some(AllocationNeed::String(bytes)) if bytes >= 2 * "example.test".len())
                    );
                    checked_component = true;
                }
                if site.name == b"getResponseCode" {
                    assert!(checked_component, "URL component preflight was not reached");
                    let need = allocation_need(&machine.engine, frame, None).unwrap();
                    assert!(matches!(
                        need,
                        AllocationNeed::ArrayStringBatch {
                            objects: 2,
                            array_bytes: http_connection::MAX_RESPONSE_BYTES,
                            string_bytes,
                        } if string_bytes > 0
                    ));

                    let used_string_bytes = machine.engine.objects.iter().fold(0, |sum, object| {
                        sum + match &object.body {
                            ObjectBody::String { value, .. } => value.as_units().len() * 2,
                            _ => 0,
                        }
                    });
                    let full_string_budget = JavaString::from_owned_units(vec![
                        b'a' as u16;
                        (strings::MAX_STRING_BYTES - used_string_bytes)
                            / 2
                    ])
                    .unwrap();
                    machine
                        .engine
                        .allocate_string(full_string_budget, false)
                        .unwrap();
                    assert!(under_pressure(&machine.engine, need));
                    return;
                }
            }
            match machine.step() {
                SchedulerStep::Advanced { .. } | SchedulerStep::GarbageCollected { .. } => {}
                SchedulerStep::Returned { .. } => {}
                step => panic!("unexpected HTTP preflight setup step: {step:?}"),
            }
        }
        panic!("HTTP response preflight site was not reached");
    }

    #[cfg(feature = "legacy-checkpoint")]
    fn collected_machine() -> IntMachine {
        let mut vm = machine();
        let mut collected = false;
        for _ in 0..2_000 {
            if collected && vm.checkpoint().is_ok() {
                return vm;
            }
            match vm.step() {
                Step::GarbageCollected { .. } => collected = true,
                Step::Advanced { .. } => {}
                step => panic!("unexpected collection setup: {step:?}"),
            }
        }
        panic!("no complete post-collection object");
    }

    #[cfg(feature = "legacy-checkpoint")]
    fn heap_offsets(vm: &IntMachine, image: &[u8]) -> (usize, Vec<usize>) {
        let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
        reader.explicit_ids = true;
        verify_program_identity(
            &mut reader,
            vm.program.checkpoint_identity.as_ref().unwrap(),
        )
        .unwrap();
        assert_eq!(reader.u8().unwrap(), 0);
        reader.u64().unwrap();
        for _ in 0..reader.u16().unwrap() {
            decode_value(&mut reader, false).unwrap();
        }
        let count = reader.u16().unwrap();
        let counter = CHECKPOINT_HEADER_LEN + reader.offset;
        reader.u64().unwrap();
        let mut records = Vec::new();
        let mut budget = HeapDecodeBudget::default();
        for index in 0..count {
            records.push(CHECKPOINT_HEADER_LEN + reader.offset);
            decode_object_record(
                &mut reader,
                index + 1,
                &vm.program.class_environment,
                HeapFeatures::of(&vm.program),
                &mut budget,
            )
            .unwrap();
        }
        (counter, records)
    }

    #[cfg(feature = "legacy-checkpoint")]
    fn rechecksum(image: &mut [u8]) {
        let checksum = crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]);
        image[16..20].copy_from_slice(&checksum.to_be_bytes());
    }

    fn append_monitor_object(machine: &mut SchedulerMachine, class: ClassId) -> ObjectId {
        let fields = machine
            .engine
            .program
            .fields
            .iter()
            .filter(|field| !field.is_static)
            .map(|field| default_value(field.value_type))
            .collect();
        let id = machine.engine.available_object_id().unwrap();
        machine.engine.objects.push(ObjectRecord {
            id,
            class,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(fields),
        });
        machine.engine.consume_object_id(id);
        id
    }

    fn reach_queued_monitor(machine: &mut SchedulerMachine) -> ObjectId {
        for _ in 0..10_000 {
            if let Some(Value::Object(lock)) =
                machine.engine.static_field(b"lock", b"LMonitorProof;")
            {
                let handle = machine.engine.host_handle(lock);
                if machine.monitor_owner(handle).is_some()
                    && machine.monitor_reentry_count(handle) == Some(2)
                    && machine.monitor_entry_order(handle).as_deref() == Some(&[2][..])
                {
                    return lock;
                }
            }
            match machine.step() {
                SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::MonitorBlocked { .. } => {}
                step => panic!("unexpected monitor fixture transition: {step:?}"),
            }
        }
        panic!("monitor fixture did not reach owner plus queued contender");
    }

    #[cfg(feature = "legacy-checkpoint")]
    fn shift_value_id(value: &mut Value) {
        match value {
            Value::Object(id) | Value::UninitializedObject(id) => id.0 += 1,
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {}
        }
    }

    #[cfg(feature = "legacy-checkpoint")]
    fn shift_scheduler_heap_ids(machine: &mut SchedulerMachine) {
        for object in &mut machine.engine.objects {
            object.id.0 += 1;
            if let Some(fields) = object.instance_fields_mut() {
                for value in fields {
                    shift_value_id(value);
                }
            }
            match &mut object.body {
                ObjectBody::ReferenceArray(values) => {
                    for id in values.iter_mut().filter(|id| id.0 != 0) {
                        id.0 += 1;
                    }
                }
                ObjectBody::Display { midlet } => midlet.0 += 1,
                ObjectBody::Form(form) => {
                    for id in form
                        .items
                        .iter_mut()
                        .chain(form.title.iter_mut())
                        .chain(form.listener.iter_mut())
                        .chain(form.commands.iter_mut())
                        .chain(form.command_listener.iter_mut())
                    {
                        id.0 += 1;
                    }
                }
                ObjectBody::StringItem(item)
                | ObjectBody::TextField(form::TextFieldState { item, .. }) => {
                    for id in [&mut item.label, &mut item.text, &mut item.owner]
                        .into_iter()
                        .flatten()
                    {
                        id.0 += 1;
                    }
                }
                ObjectBody::Graphics { target, font, .. } => {
                    match target {
                        GraphicsTarget::Image(image) => image.0 += 1,
                        GraphicsTarget::Screen { canvas, .. } => canvas.0 += 1,
                    }
                    if let Some(font) = font {
                        font.0 += 1;
                    }
                }
                ObjectBody::Alert(alert) => {
                    for id in [
                        &mut alert.title,
                        &mut alert.text,
                        &mut alert.image,
                        &mut alert.image_snapshot,
                        &mut alert.alert_type,
                        &mut alert.listener,
                    ]
                    .into_iter()
                    .flatten()
                    .chain(alert.commands.iter_mut())
                    {
                        id.0 += 1;
                    }
                }
                ObjectBody::List(state) => {
                    for id in [&mut state.title, &mut state.listener, &mut state.select]
                        .into_iter()
                        .flatten()
                        .chain(state.commands.iter_mut())
                    {
                        id.0 += 1;
                    }
                    for element in &mut state.choices.elements {
                        element.text.0 += 1;
                        for id in [&mut element.source, &mut element.snapshot]
                            .into_iter()
                            .flatten()
                        {
                            id.0 += 1;
                        }
                    }
                }
                ObjectBody::ChoiceGroup(group) => {
                    for id in [&mut group.item.label, &mut group.item.owner]
                        .into_iter()
                        .flatten()
                    {
                        id.0 += 1;
                    }
                    for element in &mut group.choices.elements {
                        element.text.0 += 1;
                        for id in [&mut element.source, &mut element.snapshot]
                            .into_iter()
                            .flatten()
                        {
                            id.0 += 1;
                        }
                    }
                }
                ObjectBody::Player(player) => {
                    if let Some(id) = &mut player.source {
                        id.0 += 1;
                    }
                }
                ObjectBody::RecordEnumeration(state) => {
                    rms_enumeration::shift_heap_ids(state);
                }
                ObjectBody::Instance(_)
                | ObjectBody::PackageInput(_)
                | ObjectBody::String { .. }
                | ObjectBody::StringBuffer(_)
                | ObjectBody::IntArray(_)
                | ObjectBody::ByteArray(_)
                | ObjectBody::BooleanArray(_)
                | ObjectBody::CharArray(_)
                | ObjectBody::ShortArray(_)
                | ObjectBody::LongArray(_)
                | ObjectBody::FloatArray(_)
                | ObjectBody::DoubleArray(_)
                | ObjectBody::RecordStore { .. }
                | ObjectBody::Font(_)
                | ObjectBody::Image(_) => {}
            }
        }
        for value in &mut machine.engine.static_fields {
            shift_value_id(value);
        }
        for frame in &mut machine.engine.frames {
            for value in frame.locals.iter_mut().flatten().chain(&mut frame.stack) {
                shift_value_id(value);
            }
            if let Some(id) = &mut frame.invocation_receiver {
                id.0 += 1;
            }
        }
        for context in &mut machine.contexts {
            for frame in &mut context.frames {
                for value in frame.locals.iter_mut().flatten().chain(&mut frame.stack) {
                    shift_value_id(value);
                }
                if let Some(id) = &mut frame.invocation_receiver {
                    id.0 += 1;
                }
            }
            if let Some(SchedulerBlock::Monitor(id)) = &mut context.blocked {
                id.0 += 1;
            }
            if let Some(SchedulerTerminalOutcome::Uncaught(id)) = &mut context.terminal {
                id.0 += 1;
            }
        }
        assert!(machine.engine.ui.is_none());
        machine.engine.next_object_id += 1;
    }

    #[cfg(feature = "legacy-checkpoint")]
    #[test]
    fn malformed_explicit_heap_ids_and_counter_are_rejected_before_restore_mutation() {
        let mut source = collected_machine();
        // Keep a second complete record so duplicate and descending IDs are meaningful.
        while source.objects.len() < 2 || source.checkpoint().is_err() {
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        let image = source.checkpoint().unwrap();
        let (counter, records) = heap_offsets(&source, &image);
        let mut target = machine();
        let before = target.checkpoint().unwrap();
        let scope = target.host_object_scope;
        for (offset, value) in [
            (counter, 0),
            (counter, source.objects.last().unwrap().id.0),
            (records[0], 0),
            (records[1], source.objects[0].id.0),
            (records[1], source.objects[0].id.0 - 1),
            (records[1], source.next_object_id),
        ] {
            let mut invalid = image.clone();
            invalid[offset..offset + 8].copy_from_slice(&value.to_be_bytes());
            rechecksum(&mut invalid);
            assert_eq!(
                target.restore_checkpoint(&invalid),
                Err(CheckpointError::InvalidObjectGraph)
            );
            assert_eq!(target.checkpoint().unwrap(), before);
            assert_eq!(target.host_object_scope, scope);
        }
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target, source);
    }

    #[cfg(feature = "legacy-checkpoint")]
    #[test]
    fn allocation_counter_survives_large_ids_and_exhaustion_without_reuse() {
        let mut vm = collected_machine();
        vm.next_object_id = 70_000;
        for _ in 0..100 {
            assert!(matches!(vm.step(), Step::Advanced { .. }));
            if vm.objects.last().unwrap().id.0 == 70_000 && vm.checkpoint().is_ok() {
                break;
            }
        }
        assert_eq!(vm.objects.last().unwrap().id.0, 70_000);
        let image = vm.checkpoint().unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        assert_eq!(restored, vm);

        vm.next_object_id = u64::MAX;
        let image = vm.checkpoint().unwrap();
        restored.restore_checkpoint(&image).unwrap();
        for _ in 0..100 {
            let frames = restored.frames.clone();
            let objects = restored.objects.clone();
            match restored.step() {
                Step::Advanced { .. } => {}
                Step::Failed(ExecutionError::ObjectIdExhausted) => {
                    assert_eq!(restored.frames, frames);
                    assert_eq!(restored.objects, objects);
                    assert_eq!(restored.next_object_id, u64::MAX);
                    return;
                }
                step => panic!("unexpected exhausted-counter stop: {step:?}"),
            }
        }
        panic!("allocation counter wrapped or was reused");
    }

    #[test]
    fn suspended_context_root_and_monitor_slots_survive_compaction() {
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, MONITOR_ROOTS).unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        let monitor_class = machine
            .engine
            .program
            .class_environment
            .id_for_name(b"MonitorProof")
            .unwrap();
        let dead_prefix = append_monitor_object(&mut machine, monitor_class);
        assert_eq!(dead_prefix, ObjectId(1));
        let dead_handle = machine.engine.host_handle(dead_prefix);

        let lock = reach_queued_monitor(&mut machine);
        assert_eq!(lock, ObjectId(2));
        let lock_handle = machine.engine.host_handle(lock);
        let owner_method = machine
            .engine
            .program
            .methods
            .iter()
            .position(|method| {
                method.name == b"nested" && method.descriptor == b"(LMonitorProof;)I"
            })
            .unwrap();
        let frame_root = append_monitor_object(&mut machine, monitor_class);
        let method = &machine.engine.program.methods[owner_method];
        assert!(method.is_static);
        assert_eq!(method.parameters, [ValueType::Reference(monitor_class)]);
        let mut locals = vec![None; method.max_locals];
        locals[0] = Some(Value::Object(frame_root));
        let context_id = machine.next_thread_id;
        machine.next_thread_id += 1;
        machine.next_timer_sequence = 2;
        machine.contexts.push(SchedulerContext {
            id: context_id,
            root_method: owner_method,
            guest_thread: None,
            implicit_thread: None,
            frames: vec![IntFrame {
                method: owner_method,
                position: 0,
                call_site_pc: None,
                invocation_receiver: None,
                constructor_super_initialized: false,
                stack: Vec::new(),
                locals,
            }],
            blocked: Some(SchedulerBlock::Timer {
                deadline: 10,
                sequence: 1,
            }),
            terminal: None,
            pending_sync_entry: false,
        });

        // Remove alternate references so the active monitor state itself keeps
        // the held and queued object alive; the timer context roots frame_root.
        for value in &mut machine.engine.static_fields {
            if *value == Value::Object(lock) {
                *value = Value::Null;
            }
        }
        for context in &mut machine.contexts {
            for frame in &mut context.frames {
                for value in frame.locals.iter_mut().flatten().chain(&mut frame.stack) {
                    if *value == Value::Object(lock) {
                        *value = Value::Null;
                    }
                }
                if frame.invocation_receiver == Some(lock) {
                    frame.invocation_receiver = None;
                }
            }
            if context.blocked == Some(SchedulerBlock::Monitor(lock)) {
                context.blocked = None;
            }
        }
        while machine.engine.objects.len() < MAX_OBJECTS {
            append_monitor_object(&mut machine, monitor_class);
        }
        assert_eq!(machine.engine.objects.len(), MAX_OBJECTS);
        assert!(machine.monitors[1].is_some(), "ID 1 precedes the lock slot");

        let selected = machine.selected_thread_id();
        let quantum = machine.remaining_quantum();
        let plan = machine
            .engine
            .plan_collection(&machine.contexts, &machine.monitors)
            .unwrap();
        assert_eq!(plan.reclaimed, MAX_OBJECTS - 2);
        machine.engine.apply_collection(
            plan,
            &mut machine.monitors,
            Some(&mut machine.active_monitors),
        );

        assert_eq!(
            machine
                .engine
                .objects
                .iter()
                .map(|object| object.id.0)
                .collect::<Vec<_>>(),
            [lock.0, frame_root.0]
        );
        assert_eq!(machine.engine.next_object_id, 65);
        assert_eq!(machine.object_class_name(dead_handle), None);
        assert!(machine.object_class_name(lock_handle).is_some());
        assert_eq!(machine.monitor_owner(lock_handle), Some(1));
        assert_eq!(machine.monitor_reentry_count(lock_handle), Some(2));
        assert_eq!(
            machine.monitor_entry_order(lock_handle).as_deref(),
            Some(&[2][..])
        );
        assert_eq!(machine.monitors[0].as_ref().unwrap().owner_thread, Some(1));
        assert!(machine.monitors[1].is_none());
        assert_eq!(
            machine.context(context_id).unwrap().frames[0].locals[0],
            Some(Value::Object(frame_root))
        );
        assert_eq!(
            machine.thread_state(context_id),
            Some(SchedulerThreadState::WaitingForTimer { deadline: 10 })
        );
        assert_eq!(machine.selected_thread_id(), selected);
        assert_eq!(machine.remaining_quantum(), quantum);
    }

    #[cfg(feature = "legacy-checkpoint")]
    #[test]
    fn collected_monitor_graph_restores_large_ids_and_continues_the_queue() {
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, MONITOR_ROOTS).unwrap();
        let mut source = SchedulerMachine::new(program.clone()).unwrap();
        let class = source
            .engine
            .program
            .class_environment
            .id_for_name(b"MonitorProof")
            .unwrap();
        append_monitor_object(&mut source, class);
        source.engine.next_object_id = 70_000;
        let lock = reach_queued_monitor(&mut source);
        assert_eq!(lock, ObjectId(70_000));
        let plan = source
            .engine
            .plan_collection(&source.contexts, &source.monitors)
            .unwrap();
        assert_eq!(plan.reclaimed, 1);
        source.engine.apply_collection(
            plan,
            &mut source.monitors,
            Some(&mut source.active_monitors),
        );
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[8..12], &[0, 11, 0, 25]);
        let mut restored = SchedulerMachine::new(program).unwrap();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        assert_eq!(source.run(10_000), SchedulerRunStop::Complete);
        assert_eq!(restored.run(10_000), SchedulerRunStop::Complete);
        assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
    }

    #[cfg(feature = "legacy-checkpoint")]
    #[test]
    fn explicit_id_profile_does_not_admit_termination_without_a_host_call() {
        let program = IntProgram::prepare_scheduler_bundle_from_jar(
            include_bytes!("../../../../tests/fixtures/gc-proof-45_3.jar"),
            &[
                (b"GcProof", b"makeGarbage", b"()I"),
                (b"GcProof", b"retainAll", b"()I"),
            ],
        )
        .unwrap();
        let mut vm = SchedulerMachine::new(program).unwrap();
        vm.engine.next_object_id = 2;
        vm.engine.next_request_sequence = 2;
        vm.contexts[0].frames.clear();
        vm.contexts[0].terminal = Some(SchedulerTerminalOutcome::HostTerminated(
            HostTerminalOutcome::Cancelled,
        ));
        vm.selected = Some(2);
        vm.ready.clear();
        assert_eq!(vm.checkpoint(), Err(CheckpointError::InvalidEncoding));
    }

    #[test]
    fn owned_graphics_and_display_edges_mark_their_heap_targets() {
        let midlet = ObjectId(1);
        let display = ObjectId(2);
        let image_id = ObjectId(3);
        let image_graphics = ObjectId(4);
        let canvas = ObjectId(5);
        let screen_graphics = ObjectId(6);
        let garbage = ObjectId(7);
        let image = RasterImage::new_mutable(1, 1).unwrap();
        let image_state = GraphicsState::new(image.surface());
        let screen = Surface::new(1, 1, 0xff00_0000).unwrap();
        let screen_state = GraphicsState::new(&screen);
        let objects = vec![
            ObjectRecord {
                id: midlet,
                class: ClassId::Midlet,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(Vec::new()),
            },
            ObjectRecord {
                id: display,
                class: ClassId::Display,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Display { midlet },
            },
            ObjectRecord {
                id: image_id,
                class: ClassId::Image,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Image(image),
            },
            ObjectRecord {
                id: image_graphics,
                class: ClassId::Graphics,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Graphics {
                    target: GraphicsTarget::Image(image_id),
                    state: image_state,
                    font: None,
                },
            },
            ObjectRecord {
                id: canvas,
                class: ClassId::Canvas,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(Vec::new()),
            },
            ObjectRecord {
                id: screen_graphics,
                class: ClassId::Graphics,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Graphics {
                    target: GraphicsTarget::Screen { canvas, lease: 1 },
                    state: screen_state,
                    font: None,
                },
            },
            ObjectRecord {
                id: garbage,
                class: ClassId::Object,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(Vec::new()),
            },
        ];
        let objects = super::heap::ObjectHeap::from_vec(objects);
        let environment = ClassEnvironment::test_environment();
        let mut marker = Marker::new(&objects, &environment, None).unwrap();
        marker.object(display).unwrap();
        marker.object(image_graphics).unwrap();
        marker.object(screen_graphics).unwrap();
        let plan = marker.finish(None).unwrap();
        assert_eq!(plan.marked, [true, true, true, true, true, true, false]);
        assert_eq!(plan.reclaimed, 1);
    }

    #[test]
    fn canvas_commands_and_listener_are_heap_edges() {
        let objects = [ClassId::Canvas, ClassId::Command, ClassId::User(0)]
            .into_iter()
            .enumerate()
            .map(|(index, class)| ObjectRecord {
                id: ObjectId(index as u64 + 1),
                class,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(Vec::new()),
            })
            .collect::<Vec<_>>();
        let mut ui = ui::UiState::new(Surface::new(1, 1, 0xff00_0000).unwrap());
        let mut canvas = ui::CanvasState::new(ObjectId(1));
        canvas.commands.push(ObjectId(2));
        canvas.listener = Some(ObjectId(3));
        ui.canvases.push(canvas);

        let objects = super::heap::ObjectHeap::from_vec(objects);
        let environment = ClassEnvironment::test_environment();
        let mut marker = Marker::new(&objects, &environment, None).unwrap();
        marker.object(ObjectId(1)).unwrap();
        assert_eq!(marker.finish(Some(&ui)).unwrap().reclaimed, 0);
        assert_eq!(
            Marker::new(&objects, &environment, None)
                .unwrap()
                .finish(Some(&ui))
                .unwrap()
                .reclaimed,
            3
        );
    }

    #[cfg(feature = "legacy-checkpoint")]
    #[test]
    fn constructor_checkpoint_requires_the_launch_object_at_id_one() {
        let archive = PackageArchive::open(include_bytes!(
            "../../../../tests/fixtures/gc-session-45_3.jar"
        ))
        .unwrap();
        let program = IntProgram::prepare_constructor_bundle_from_archive(
            &archive,
            b"GcSessionProof",
            &[CallbackEntry {
                receiver_class: b"GcSessionProof",
                name: b"tick",
                descriptor: b"(I)V",
            }],
        )
        .unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        assert_eq!(machine.run(500), SchedulerRunStop::Complete);
        assert!(machine.checkpoint().is_ok());
        assert_eq!(machine.launch_receiver().unwrap().logical_id(), 1);

        // Preserve a sorted, internally consistent explicit-ID graph while
        // removing only the reserved launch identity.
        shift_scheduler_heap_ids(&mut machine);
        assert_eq!(
            machine.engine.objects[0].class,
            machine.engine.program.launch_constructor().unwrap().owner
        );
        assert_ne!(machine.engine.objects[0].id, ObjectId(1));
        assert!(machine.launch_receiver().is_none());
        assert_eq!(
            machine.checkpoint(),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }
}
