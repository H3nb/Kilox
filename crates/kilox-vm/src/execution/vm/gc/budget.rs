// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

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
        || incomplete.clone().any(|object| {
            engine
                .program
                .class_environment
                .is_bundle_class(object.class)
        });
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

pub(super) fn frame_roots_object(frames: &[IntFrame], id: ObjectId) -> bool {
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
        Op::ProfileCall(ProfileCall::HttpCall(call)) => {
            http_connection::allocation_need(machine, frame, call)
        }
        Op::GetStatic(field) => {
            http_connection::static_string(&program.fields[field], &program.class_environment)
                .map(|text| AllocationNeed::String(text.len() * 2))
        }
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
                            .and_then(|method| {
                                http_connection::native_call(method, &program.class_environment)
                            })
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
        Op::ProfileCall(ProfileCall::MidletAppProperty(_)) => {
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
        Op::ProfileCall(ProfileCall::MidletPlatformRequest(_)) | Op::LinkageError => {
            Some(AllocationNeed::Object)
        }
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
        Op::StringCall(_) | Op::StringInit(_) => Some(super::super::strings::allocation_need(
            program, frame, objects,
        )),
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
        Op::ProfileCall(ProfileCall::Media(call)) => {
            Some(media::allocation_need(call, frame, services, machine))
        }
        Op::ClassCall(call) => Some(class_reflection::allocation_need(machine, frame, call)),
        Op::ProfileCall(ProfileCall::RmsCall(rms_binding::RmsCall::GetRecord)) => {
            rms::record_read_allocation(
                frame,
                objects,
                machine.profile.arena(),
                services.and_then(SessionServiceHandler::rms_records),
            )
        }
        Op::ProfileCall(ProfileCall::RmsCall(_)) => Some(AllocationNeed::Object),
        Op::ProfileCall(ProfileCall::GameCanvasInit) => {
            let (width, height) = machine.profile.ui()?.screen.dimensions();
            Some(AllocationNeed::Image(width as usize * height as usize * 4))
        }
        Op::ProfileCall(ProfileCall::GameCanvas(_)) => Some(AllocationNeed::Object),
        Op::ProfileCall(ProfileCall::Form(_)) => Some(AllocationNeed::Object),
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
        Op::ProfileCall(ProfileCall::Lcdui(call)) => {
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
                return Some(lcdui::copy_image_allocation(
                    args,
                    objects,
                    machine.profile.arena(),
                ));
            }
            if call == LcduiCall::CreateImageRegion {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::region_image_allocation(
                    args,
                    objects,
                    machine.profile.arena(),
                    program.class_environment.midp_id(MidpClass::Image),
                ));
            }
            if call == LcduiCall::Ui(super::super::ui::UiCall::GetKeyName) {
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
            if program.class_environment.is_bundle_class(class) {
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
        Op::JavaThread(_) | Op::ProfileCall(ProfileCall::MidletNotify(_, _)) => {
            Some(AllocationNeed::Object)
        }
        _ => None,
    }
}

pub(super) fn string_under_pressure(engine: &IntMachine, requested: usize) -> bool {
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
        AllocationNeed::Audio(bytes) => media::audio_under_pressure_for_players(
            &engine.objects,
            engine.profile.arena(),
            engine.profile.player_objects(),
            bytes,
        ),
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
