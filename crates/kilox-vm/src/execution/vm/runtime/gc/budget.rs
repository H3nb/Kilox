// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum AllocationNeed {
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

pub fn incomplete_cleanup(engine: &mut IntMachine, contexts: &[SchedulerContext]) -> bool {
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
            .filter(|object| !frame_roots_object(&engine.frames, &engine.thread_stack, object.id))
            .any(|object| {
                !contexts.iter().any(|context| {
                    frame_roots_object(&context.frames, &context.thread_stack, object.id)
                })
            });
    engine.incomplete_clean = !needs_cleanup;
    needs_cleanup
}

pub(super) fn frame_roots_object(frames: &[IntFrame], stack: &ThreadStack, id: ObjectId) -> bool {
    if frames
        .iter()
        .rev()
        .any(|frame| frame.invocation_receiver == Some(id))
    {
        return true;
    }
    let live_len = live_stack_len(frames)
        .min(stack.tags.len())
        .min(stack.vals.len());
    let raw = id.0;
    for i in (0..live_len).rev() {
        if SlotTag::is_object_ref(stack.tags[i]) && stack.vals[i] == raw {
            return true;
        }
    }
    false
}

pub fn allocation_need(
    machine: &IntMachine,
    stack: &ThreadStack,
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
    if machine.has_erroneous_class_init {
        if let Some(class) = class_init::erroneous_class(machine, frame, instruction.op) {
            if program
                .class_environment
                .class(ClassId::Throwable)
                .is_some_and(|info| !info.instance_layout.is_empty())
            {
                if let Some(info) = program.class_environment.class(class) {
                    let string_bytes = String::from_utf8_lossy(&info.name)
                        .encode_utf16()
                        .count()
                        .saturating_mul(2);
                    return Some(AllocationNeed::ArrayStringBatch {
                        objects: 2,
                        array_bytes: 0,
                        string_bytes,
                    });
                }
            }
            return Some(AllocationNeed::Object);
        }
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

        Op::ProfileCall(id) => machine
            .profile
            .allocation_need(id, machine, stack, frame, services),
        Op::LinkageError(idx) => {
            if program
                .class_environment
                .class(ClassId::Throwable)
                .is_some_and(|info| !info.instance_layout.is_empty())
            {
                if let Some(msg) = program.class_environment.linkage_message(idx) {
                    let string_bytes = msg.encode_utf16().count().saturating_mul(2);
                    return Some(AllocationNeed::ArrayStringBatch {
                        objects: 2,
                        array_bytes: 0,
                        string_bytes,
                    });
                }
            }
            Some(AllocationNeed::Object)
        }
        Op::DeferredTrap(_) => Some(AllocationNeed::Object),
        Op::GetStatic(field) => program
            .profile_static_text(&program.fields[field])
            .map(|text| AllocationNeed::String(text.len() * 2)),
        Op::CallInstance(site_id) => {
            let flags = machine.call_site_flags.get(site_id).copied().unwrap_or(0);
            if flags != 0 {
                if let Some(site) = program.call_sites.get(site_id) {
                    if flags & CALL_SITE_MAY_PROFILE != 0 {
                        let arg_slots = parameter_local_slots(&site.parameters, true);
                        let Some(start) = frame
                            .sp
                            .checked_sub(arg_slots)
                            .filter(|&s| s >= frame.stack_base)
                        else {
                            return Some(AllocationNeed::Object);
                        };
                        let target = match stack.read_slot(start) {
                            Some(Value::Object(id)) => heap_object(objects, id)
                                .and_then(|object| site.target_for(object.class)),
                            _ => None,
                        };
                        if let Some(call) = target
                            .and_then(|target| program.methods.get(target))
                            .and_then(|method| program.direct_profile_call(method))
                        {
                            return machine
                                .profile
                                .allocation_need(call, machine, stack, frame, services);
                        }
                    }
                    if flags & CALL_SITE_MAY_BYTE_IO != 0 {
                        return Some(byte_io::allocation_need(program, stack, frame, objects));
                    }
                }
            }
            Some(AllocationNeed::Object)
        }
        Op::ByteIo(_) if machine.uses_byte_io => {
            Some(byte_io::allocation_need(program, stack, frame, objects))
        }
        Op::ByteIo(IoCall::Input(_)) => Some(AllocationNeed::Object),

        Op::ThrowableTraceFrame => {
            checked_exception::trace_frame_allocation_need(machine, stack, frame)
        }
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
            program, stack, frame, objects,
        )),
        Op::DoubleText(DoubleTextCall::ParseDouble) => Some(AllocationNeed::Object),
        Op::DoubleText(DoubleTextCall::ToString) => {
            // Covers a shortest binary64 spelling, including its sign and exponent.
            Some(AllocationNeed::String(32 * 2))
        }
        Op::NativeCall(id) => {
            natives::gc_budget::allocation_need(id, machine, stack, frame, services)
        }
        Op::FloatText(_) => Some(AllocationNeed::String(32 * 2)),
        Op::SystemCall(SystemCall::GetProperty) => {
            system::property_allocation_need(machine, stack.peek_top(frame)?, services)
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

        Op::ClassCall(call) => Some(class_reflection::allocation_need(
            machine, stack, frame, call,
        )),

        Op::NewMultiArray { class, dimensions } => {
            let dims = usize::from(dimensions);
            let mut counts = [Value::Null; 255];
            stack.peek_logical_args_opt(frame, dims, &mut counts)?;
            match multi_array::plan(
                &program.class_environment,
                class,
                &counts[..dims],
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
            let Some(Value::Int(length)) = stack.peek_top(frame) else {
                return None;
            };
            if length <= 0 {
                return Some(AllocationNeed::Object);
            }
            Some(AllocationNeed::Array(
                (length as usize).saturating_mul(kind.element_bytes()),
            ))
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
        Op::JavaThread(java_thread::ThreadCall::ToString) => {
            let receiver = stack.peek_top(frame).unwrap_or(Value::Null);
            Some(AllocationNeed::String(
                java_thread::description_byte_budget(program, &machine.objects, receiver),
            ))
        }
        Op::JavaThread(_) => Some(AllocationNeed::Object),

        _ => None,
    }
}

pub(super) fn string_under_pressure(engine: &IntMachine, requested: usize) -> bool {
    engine.string_budget(requested).is_err()
}

pub fn array_under_pressure(engine: &IntMachine, requested: usize) -> bool {
    array_bytes(engine)
        .and_then(|used| used.checked_add(requested))
        .is_none_or(|total| total > engine.heap_limits.array_bytes)
}

pub fn array_bytes(engine: &IntMachine) -> Option<usize> {
    Some(engine.fixed_array_bytes)
}

pub fn under_pressure(engine: &IntMachine, need: AllocationNeed) -> bool {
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
        AllocationNeed::Audio(bytes) => engine.profile.audio_under_pressure(&engine.objects, bytes),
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
