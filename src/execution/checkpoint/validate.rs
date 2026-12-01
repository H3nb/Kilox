// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::execution::*;

#[derive(Clone, Copy)]
pub(in crate::execution) enum RequestedFact {
    Frame(usize),
    Caller(usize),
    RmsRefreshCaller(usize),
    PendingHost,
}

pub(in crate::execution) fn checkpoint_method_limit(program: &IntProgram) -> usize {
    program.class_environment.bundle_limits().methods
        + program.class_environment.initializers.len()
        + program.class_environment.reflection_factories.len()
        + 6
        + if ui::uses_ui(program) {
            ui::BASE_METHOD_ALLOWANCE
        } else {
            0
        }
        + if form::uses(program) {
            form_binding::METHOD_ALLOWANCE + if list::uses(program) { 19 } else { 0 }
        } else {
            0
        }
        + if game_canvas_binding::uses(program) {
            game_canvas_binding::METHOD_ALLOWANCE
        } else {
            0
        }
        + if layer_sprite::uses(program) {
            layer_sprite::METHOD_ALLOWANCE
        } else {
            0
        }
        + if command::uses(program) {
            command::METHOD_ALLOWANCE + ui::COMMAND_METHOD_ALLOWANCE
        } else {
            0
        }
        + if byte_io::uses(program) {
            byte_io::METHOD_ALLOWANCE
        } else {
            0
        }
        + program
            .methods
            .iter()
            .filter(|method| {
                byte_input::is_class(method.owner)
                    || method.owner == ClassId::Reader
                    || input_stream_reader::generated(method)
                    || vector::is_class(method.owner)
                    || method.owner == hashtable::CLASS
                    || writer::generated(method)
                    || object_methods::generated(method)
                    || strings::is_object_value_method(method)
                    || reference::generated(method)
                    || rms_enumeration::generated(method)
            })
            .count()
        + if input_stream_reader::uses(program) {
            1
        } else {
            0
        }
        + if writer::uses(program) { 1 } else { 0 }
        + program
            .methods
            .iter()
            .filter(|method| method.owner == ClassId::DataInputStream)
            .count()
        + program
            .methods
            .iter()
            .filter(|method| {
                method.owner == ClassId::DataOutputStream
                    || method.owner == ClassId::PrintStream
                    || timer::is_class(method.owner)
                    || media::generated(method)
                    || image_stream::generated(method)
                    || boxed_integral::Kind::of_class(method.owner).is_some()
            })
            .count()
        + if java_thread::uses(program) {
            java_thread::METHOD_ALLOWANCE
        } else {
            0
        }
        + if uses_strings(program) {
            strings::MAX_CONSTRUCTOR_METHODS
        } else {
            0
        }
        + if uses_explicit_number_format_exception_constructor(program) {
            NUMBER_FORMAT_EXCEPTION_CONSTRUCTOR_METHOD_ALLOWANCE
        } else {
            0
        }
        + if string_buffer::uses(program) {
            string_buffer::METHOD_ALLOWANCE
        } else {
            0
        }
        + program
            .methods
            .iter()
            .filter(|method| {
                checked_exception::is_class(method.owner)
                    || checked_exception::is_generated_method(method)
            })
            .count()
}

pub(in crate::execution) fn validate_checkpoint_state(
    program: &IntProgram,
    identity: &ProgramIdentity,
    state: CheckpointState<'_>,
) -> Result<(), CheckpointError> {
    let CheckpointState {
        static_fields,
        objects,
        frames,
        outcome,
        pending_host_call,
        next_request_sequence,
    } = state;
    let outcome_matches_pending = matches!(
        (outcome, pending_host_call),
        (MachineOutcome::Running, None)
            | (
                MachineOutcome::AwaitingHost,
                Some(PendingHostCall {
                    operation: HostOperation::Echo,
                    ..
                })
            )
    );
    if !outcome_matches_pending
        || next_request_sequence == 0
        || identity.preparation_mode != CHECKPOINT_REFERENCE_PREPARATION_MODE
        || !checkpoint_identity_within_limits(identity)
        || identity.entry_descriptor != b"()I"
        || frames.is_empty()
        || frames.len() > MAX_FRAMES
        || objects.len() > DEFAULT_HEAP_OBJECT_RECORDS
        || program.methods.len() > checkpoint_method_limit(program)
        || program.entry >= program.methods.len()
        || identity.entry_name != program.methods[program.entry].name
        || program
            .class_environment
            .class_name(program.methods[program.entry].owner)
            != Some(identity.entry_class.as_slice())
        || !program.methods[program.entry].is_static
        || identity.entry_descriptor != program.methods[program.entry].descriptor
        || program.methods[program.entry].return_type != ReturnType::Int
    {
        return Err(CheckpointError::UnsupportedState);
    }

    validate_object_graph(program, static_fields, objects, MidletHeapLimits::default())?;
    if java_thread::uses(program)
        && objects.iter().any(|object| {
            java_thread::state(program, objects, object.id)
                .is_some_and(|state| state != java_thread::NEW)
        })
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }

    let mut requested_by_method = Vec::new();
    requested_by_method
        .try_reserve_exact(program.methods.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in &program.methods {
        requested_by_method.push(Vec::<(usize, RequestedFact)>::new());
    }

    for (frame_index, frame) in frames.iter().enumerate() {
        let method = program
            .methods
            .get(frame.method)
            .ok_or(CheckpointError::InvalidFrame)?;
        if !(matches!(method.owner, ClassId::User(_))
            || byte_io::resumable_frame(method)
            || byte_input::resumable_frame(method)
            || method.owner == ClassId::Reader
            || input_stream_reader::resumable_frame(method)
            || writer::resumable_frame(method)
            || object_methods::generated(method)
            || strings::is_object_value_method(method)
            || reference::generated(method)
            || method.owner == ClassId::DataInputStream
            || method.owner == ClassId::DataOutputStream
            || method.owner == ClassId::PrintStream
            || string_buffer::generated(method)
            || vector::generated(method)
            || hashtable::generated(method)
            || random::generated(method)
            || checked_exception::is_generated_method(method)
            || class_reflection::is_factory(method)
            || command::resumable_frame(method)
            || form_binding::resumable_frame(method)
            || game_canvas_binding::resumable_frame(method)
            || layer_sprite::resumable_frame(method)
            || java_thread::resumable_frame(method)
            || rms_enumeration::resumable_frame(method))
            || method.constructor
            || method.native_hook.is_some()
            || frame.constructor_super_initialized
            || frame.position >= method.instructions.len()
            || frame.locals.len() != method.max_locals
            || runtime_stack_words(&frame.stack) > method.max_stack
        {
            return Err(CheckpointError::UnsupportedState);
        }
        if frame_index == 0 {
            if frame.method != program.entry
                || frame.call_site_pc.is_some()
                || frame.invocation_receiver.is_some()
            {
                return Err(CheckpointError::InvalidFrame);
            }
        } else if frame.call_site_pc.is_none() {
            return Err(CheckpointError::InvalidFrame);
        }
        validate_frame_invocation_receiver(frame, method, program, objects)?;
        for value in frame.locals.iter().flatten().copied() {
            validate_heap_reference(value, objects)?;
        }
        for value in frame.stack.iter().copied() {
            validate_heap_reference(value, objects)?;
        }
        let requests = &mut requested_by_method[frame.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((frame.position, RequestedFact::Frame(frame_index)));
    }

    for child_index in 1..frames.len() {
        let parent_index = child_index - 1;
        let parent = &frames[parent_index];
        let child = &frames[child_index];
        if class_init::driver(&program.methods[child.method]) {
            if !class_init::checkpoint_edge(program, parent, child) {
                return Err(CheckpointError::InvalidFrame);
            }
            continue;
        }
        let parent_method = &program.methods[parent.method];
        let call_pc = child.call_site_pc.ok_or(CheckpointError::InvalidFrame)?;
        let call_position = parent_method
            .instructions
            .binary_search_by_key(&call_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        let operation = &parent_method.instructions[call_position].op;
        let rms_refresh = rms_enumeration::checkpoint_refresh_edge(
            operation,
            parent_method,
            child,
            program,
            objects,
        );
        if parent.position != call_position + 1
            || !(rms_refresh
                || checkpoint_call_matches(operation, parent_method.owner, child, program, objects))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let requests = &mut requested_by_method[parent.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((
            call_position,
            if rms_refresh {
                RequestedFact::RmsRefreshCaller(child_index)
            } else {
                RequestedFact::Caller(child_index)
            },
        ));
    }

    if let Some(pending) = pending_host_call {
        if pending.sequence == 0
            || pending.sequence == u64::MAX
            || pending.sequence.checked_add(1) != Some(next_request_sequence)
            || pending.caller_method != frames.last().ok_or(CheckpointError::InvalidFrame)?.method
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let frame_index = frames.len() - 1;
        let frame = &frames[frame_index];
        let method = &program.methods[frame.method];
        let call_position = method
            .instructions
            .binary_search_by_key(&pending.call_site_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        let continuation_pc = method
            .instructions
            .get(frame.position)
            .ok_or(CheckpointError::InvalidFrame)?
            .pc;
        if frame.position != call_position + 1
            || continuation_pc != pending.continuation_pc
            || !matches!(
                method.instructions[call_position].op,
                Op::Call(target)
                    if program.methods[target].native_hook == Some(pending.operation)
                        && program.methods[target].parameters == [ValueType::Int]
                        && program.methods[target].return_type == ReturnType::Int
            )
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let requests = &mut requested_by_method[frame.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((call_position, RequestedFact::PendingHost));
    }

    for (method_id, requests) in requested_by_method.iter().enumerate() {
        if requests.is_empty() {
            continue;
        }
        let method = &program.methods[method_id];
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(requests.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        positions.extend(requests.iter().map(|(position, _)| *position));
        let shapes = method
            .validate_at_positions_with_environment(
                &program.methods,
                &program.fields,
                &positions,
                &program.class_environment,
                &program.call_sites,
            )
            .map_err(|error| {
                if error.kind == PrepareErrorKind::AllocationFailed {
                    CheckpointError::AllocationFailed
                } else {
                    CheckpointError::InvalidFrame
                }
            })?;
        for ((position, request), shape) in requests.iter().zip(shapes.iter()) {
            match *request {
                RequestedFact::Frame(frame_index) => {
                    let frame = &frames[frame_index];
                    validate_frame_against_shape(
                        frame,
                        shape,
                        program,
                        objects,
                        (frame_index + 1 == frames.len() && pending_host_call.is_none())
                            || frames.get(frame_index + 1).is_some_and(|child| {
                                class_init::driver(&program.methods[child.method])
                            }),
                    )?;
                    image_stream::validate_frame(frame, method, objects)?;
                }
                RequestedFact::Caller(child_index) => {
                    let parent_index = child_index - 1;
                    let parent = &frames[parent_index];
                    let instruction = &program.methods[parent.method].instructions[*position];
                    if !checkpoint_call_matches(
                        &instruction.op,
                        program.methods[parent.method].owner,
                        &frames[child_index],
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let callee = &program.methods[frames[child_index].method];
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(callee.parameters.len() + usize::from(!callee.is_static))
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if parent.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in parent.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_value_against_fact(*actual, *expected, program, objects)?;
                    }
                }
                RequestedFact::RmsRefreshCaller(child_index) => {
                    let parent = &frames[child_index - 1];
                    let instruction = &program.methods[parent.method].instructions[*position];
                    if !rms_enumeration::checkpoint_refresh_edge(
                        &instruction.op,
                        &program.methods[parent.method],
                        &frames[child_index],
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let (operand_count, result) = match instruction.op {
                        Op::RmsCall(call) => (
                            call.parameters().len() + usize::from(!call.is_static()),
                            call.result(&program.class_environment)
                                .map(verification_value_type),
                        ),
                        Op::RmsEnumeration(rms_enumeration::Call::ContinueRefresh) => (0, None),
                        _ => return Err(CheckpointError::InvalidFrame),
                    };
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(operand_count)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    let expected_len = prefix_len + usize::from(result.is_some());
                    if parent.stack.len() != expected_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in parent.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_value_against_fact(*actual, *expected, program, objects)?;
                    }
                    if let Some(result) = result {
                        validate_value_against_fact(
                            *parent.stack.last().ok_or(CheckpointError::InvalidFrame)?,
                            result,
                            program,
                            objects,
                        )?;
                    }
                }
                RequestedFact::PendingHost => {
                    let pending = pending_host_call.ok_or(CheckpointError::InvalidFrame)?;
                    let frame = frames.last().ok_or(CheckpointError::InvalidFrame)?;
                    let instruction = &program.methods[frame.method].instructions[*position];
                    let Op::Call(target) = instruction.op else {
                        return Err(CheckpointError::InvalidFrame);
                    };
                    let callee = &program.methods[target];
                    if callee.native_hook != Some(pending.operation) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(callee.parameters.len())
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if frame.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in frame.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_value_against_fact(*actual, *expected, program, objects)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(in crate::execution) enum SchedulerRequestedFact {
    Frame {
        index: usize,
        check_stack: bool,
        pending_result: bool,
    },
    Caller {
        parent: usize,
        child: usize,
    },
    RmsRefreshCaller {
        parent: usize,
        child: usize,
    },
}

pub(in crate::execution) fn validate_scheduler_checkpoint_state(
    program: &IntProgram,
    identity: &ProgramIdentity,
    heap_limits: MidletHeapLimits,
    state: SchedulerCheckpointState<'_>,
) -> Result<(), CheckpointError> {
    let SchedulerCheckpointState {
        ui,
        static_fields,
        objects,
        monitors,
        contexts,
        ready,
        selected,
        remaining_quantum,
        next_thread_id,
        next_timer_sequence,
        next_request_sequence,
    } = state;
    let launch_constructor = program.launch_constructor();
    if identity.preparation_mode != scheduler_preparation_mode(program)
        || !checkpoint_identity_within_limits(identity)
        || launch_constructor.is_none()
            && !(2..=MAX_THREADS).contains(&identity.launch_entries.len())
        || program.entries.len() != identity.launch_entries.len()
        || contexts.len() < program.entries.len()
        || contexts.len() > MAX_THREADS
        || objects.len() > heap_limits.object_records
        || monitors.len() != heap_limits.object_records
        || program.methods.len() > checkpoint_method_limit(program)
        || program.fields.len() > program.class_environment.bundle_limits().fields
        || program
            .methods
            .iter()
            .any(|method| method.native_hook.is_some())
    {
        return Err(CheckpointError::UnsupportedState);
    }
    for (class_name, name, descriptor, method_id) in identity
        .launch_entries
        .iter()
        .zip(program.entries.iter().copied())
        .map(|((class_name, name, descriptor), method)| (class_name, name, descriptor, method))
    {
        let method = program
            .methods
            .get(method_id)
            .ok_or(CheckpointError::ProgramMismatch)?;
        if method.name != *name
            || method.descriptor != *descriptor
            || program.class_environment.class_name(method.owner) != Some(class_name.as_slice())
            || method.is_static == launch_constructor.is_some()
            || method.constructor != launch_constructor.is_some()
        {
            return Err(CheckpointError::ProgramMismatch);
        }
    }

    validate_object_graph(program, static_fields, objects, heap_limits)?;
    ui::validate(ui, program, objects, contexts, next_thread_id)?;
    media::validate_callbacks(objects, contexts, program)?;
    if let Some(constructor) = launch_constructor {
        if heap_object(objects, ObjectId(1)).is_none_or(|object| object.class != constructor.owner)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }

    let mut max_thread_id = 0u64;
    let mut live_count = 0usize;
    let mut blocked_count = 0usize;
    let mut aggregate_frames = 0usize;
    let mut context_ids = BTreeMap::new();
    let mut flat_frames = Vec::<&IntFrame>::new();
    flat_frames
        .try_reserve(MAX_FRAMES)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut frame_offsets = Vec::new();
    frame_offsets
        .try_reserve_exact(contexts.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;

    let fixed_count = program.entries.len() as u64;
    let mut previous_dynamic_id = fixed_count;
    let current_thread_enabled = java_thread::uses_current_thread(program);
    let mut associated_threads = BTreeMap::new();
    let mut live_guest_threads = BTreeMap::new();
    for (launch_index, context) in contexts.iter().enumerate() {
        let fixed_root = program.entries.get(launch_index);
        if context.id == 0
            || context.id <= fixed_count && context.id != (launch_index + 1) as u64
            || context_ids.insert(context.id, ()).is_some()
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        if fixed_root.is_none() {
            if context.id <= previous_dynamic_id {
                return Err(CheckpointError::InvalidEncoding);
            }
            previous_dynamic_id = context.id;
        }
        let root = program
            .methods
            .get(context.root_method)
            .ok_or(CheckpointError::InvalidFrame)?;
        if let Some(id) = context.guest_thread {
            let thread = heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
            if fixed_root.is_some()
                || context.terminal.is_some()
                || context.implicit_thread.is_some()
                || java_thread::state(program, objects, id) != Some(java_thread::ALIVE)
                || associated_threads.insert(id.0, ()).is_some()
                || live_guest_threads.insert(id.0, ()).is_some()
                || java_thread::run_method(program, thread.class) != Some(context.root_method)
                || context
                    .frames
                    .first()
                    .and_then(|frame| frame.invocation_receiver)
                    != Some(id)
                || ui.is_some_and(|ui| ui.active.is_some_and(|active| active.context == context.id))
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
        if let Some(id) = context.implicit_thread {
            let thread = heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
            let expected_state = if context.terminal.is_some() {
                java_thread::TERMINATED
            } else {
                java_thread::ALIVE
            };
            if !current_thread_enabled
                || context.guest_thread.is_some()
                || thread.class != ClassId::Thread
                || java_thread::state(program, objects, id) != Some(expected_state)
                || associated_threads.insert(id.0, ()).is_some()
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            if expected_state == java_thread::ALIVE {
                live_guest_threads.insert(id.0, ());
            }
        }
        if ui::is_listener_callback(root)
            && (fixed_root.is_some()
                || !ui.is_some_and(|ui| {
                    ui.active.is_some_and(|active| {
                        active.context == context.id && active.delivery.is_some()
                    })
                }))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let callback = fixed_root != Some(&context.root_method);
        if callback
            && (context.id <= fixed_count
                || context.guest_thread.is_none()
                    && !is_prepared_callback(root)
                    && !timer::is_worker(root))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        max_thread_id = max_thread_id.max(context.id);
        if root.constructor
            && (context.id != 1 || context.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        if let Some(outcome) = context.terminal {
            if matches!(outcome, SchedulerTerminalOutcome::HostTerminated(_))
                && (next_request_sequence < 2
                    || !uses_session_service(program, SessionService::HostEcho))
            {
                return Err(CheckpointError::InvalidEncoding);
            }
            let void_root = root.constructor || callback;
            if matches!(outcome, SchedulerTerminalOutcome::ReturnedVoid) && !void_root
                || matches!(outcome, SchedulerTerminalOutcome::Returned(_)) && void_root
            {
                return Err(CheckpointError::InvalidFrame);
            }
            if !context.frames.is_empty() || context.blocked.is_some() {
                return Err(CheckpointError::InvalidFrame);
            }
            if let SchedulerTerminalOutcome::Uncaught(object_id) = outcome {
                let object =
                    heap_object(objects, object_id).ok_or(CheckpointError::InvalidObjectGraph)?;
                if !program.class_environment.is_throwable(object.class)
                    || !object.construction_complete
                {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
            }
            frame_offsets.push(flat_frames.len());
            continue;
        }

        if context.frames.is_empty() {
            return Err(CheckpointError::InvalidFrame);
        }
        if context.blocked.is_some() {
            blocked_count += 1;
        }
        live_count += 1;
        aggregate_frames = aggregate_frames
            .checked_add(context.frames.len())
            .filter(|count| *count <= MAX_FRAMES)
            .ok_or(CheckpointError::InputTooLarge)?;
        frame_offsets.push(flat_frames.len());
        let mut implicit_monitor_counts = BTreeMap::<u64, u32>::new();
        for (depth, frame) in context.frames.iter().enumerate() {
            let method = program
                .methods
                .get(frame.method)
                .ok_or(CheckpointError::InvalidFrame)?;
            if !(matches!(method.owner, ClassId::User(_))
                || is_prepared_callback(method)
                || byte_io::resumable_frame(method)
                || byte_input::resumable_frame(method)
                || method.owner == ClassId::Reader
                || input_stream_reader::resumable_frame(method)
                || writer::resumable_frame(method)
                || object_methods::generated(method)
                || strings::is_object_value_method(method)
                || reference::generated(method)
                || method.owner == ClassId::DataInputStream
                || method.owner == ClassId::DataOutputStream
                || method.owner == ClassId::PrintStream
                || string_buffer::generated(method)
                || vector::generated(method)
                || hashtable::generated(method)
                || random::generated(method)
                || checked_exception::is_generated_method(method)
                || class_reflection::is_factory(method)
                || command::resumable_frame(method)
                || form_binding::resumable_frame(method)
                || game_canvas_binding::resumable_frame(method)
                || layer_sprite::resumable_frame(method)
                || java_thread::resumable_frame(method)
                || timer::resumable_frame(method)
                || media::generated(method)
                || image_stream::generated(method)
                || rms_enumeration::resumable_frame(method))
                || method.constructor
                || method.native_hook.is_some()
                || frame.constructor_super_initialized
                || frame.position >= method.instructions.len()
                || frame.locals.len() != method.max_locals
                || runtime_stack_words(&frame.stack) > method.max_stack
            {
                return Err(CheckpointError::UnsupportedState);
            }
            if depth == 0 {
                if frame.method != context.root_method || frame.call_site_pc.is_some() {
                    return Err(CheckpointError::InvalidFrame);
                }
                if callback && context.guest_thread.is_none() && !timer::is_worker(root) {
                    let class = frame
                        .invocation_receiver
                        .and_then(|id| heap_object(objects, id))
                        .map(|object| object.class)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if prepared_callback(program, class, &root.name, &root.descriptor)
                        != Some(frame.method)
                    {
                        return Err(CheckpointError::InvalidFrame);
                    }
                }
            } else if frame.call_site_pc.is_none() {
                return Err(CheckpointError::InvalidFrame);
            }
            validate_frame_invocation_receiver(frame, method, program, objects)?;
            if is_synchronized_instance(method) {
                let receiver = frame
                    .invocation_receiver
                    .ok_or(CheckpointError::InvalidFrame)?;
                let count = implicit_monitor_counts.entry(receiver.0).or_default();
                *count = count.checked_add(1).ok_or(CheckpointError::InvalidFrame)?;
            }
            if string_buffer::wrapper_holds_monitor(method, frame.position)
                || random::wrapper_holds_monitor(method, frame.position)
                || vector::wrapper_holds_monitor(method, frame.position)
                || hashtable::wrapper_holds_monitor(method, frame.position)
            {
                let receiver = frame
                    .invocation_receiver
                    .ok_or(CheckpointError::InvalidFrame)?;
                let monitor = object_index(objects, receiver)
                    .and_then(|index| monitors.get(index))
                    .and_then(Option::as_ref)
                    .ok_or(CheckpointError::InvalidFrame)?;
                if monitor.owner_thread != Some(context.id) || monitor.reentry_count == 0 {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            if let Some(lock_local) = reader::skip_monitor_lock_local(method, frame.position) {
                let Some(Value::Object(lock)) = frame.locals.get(lock_local).copied().flatten()
                else {
                    return Err(CheckpointError::InvalidFrame);
                };
                let monitor = object_index(objects, lock)
                    .and_then(|index| monitors.get(index))
                    .and_then(Option::as_ref)
                    .ok_or(CheckpointError::InvalidFrame)?;
                if monitor.owner_thread != Some(context.id) || monitor.reentry_count == 0 {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            if let Some(lock_local) =
                input_stream_reader::monitor_lock_local(method, frame.position)
            {
                let Some(Value::Object(lock)) = frame.locals.get(lock_local).copied().flatten()
                else {
                    return Err(CheckpointError::InvalidFrame);
                };
                let monitor = object_index(objects, lock)
                    .and_then(|index| monitors.get(index))
                    .and_then(Option::as_ref)
                    .ok_or(CheckpointError::InvalidFrame)?;
                if monitor.owner_thread != Some(context.id) || monitor.reentry_count == 0 {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            for value in frame.locals.iter().flatten().copied() {
                validate_scheduler_reference(value, objects)?;
            }
            for value in frame.stack.iter().copied() {
                validate_scheduler_reference(value, objects)?;
            }
            flat_frames.push(frame);
        }
        for (receiver_id, implicit_count) in implicit_monitor_counts {
            let monitor = object_index(objects, ObjectId(receiver_id))
                .and_then(|index| monitors.get(index))
                .and_then(Option::as_ref)
                .ok_or(CheckpointError::InvalidFrame)?;
            if monitor.owner_thread != Some(context.id) || monitor.reentry_count < implicit_count {
                return Err(CheckpointError::InvalidFrame);
            }
        }
    }

    timer::validate(program, objects, contexts, next_timer_sequence)?;
    if java_thread::uses(program)
        && objects.iter().any(|object| {
            java_thread::state(program, objects, object.id) == Some(java_thread::ALIVE)
                && !live_guest_threads.contains_key(&object.id.0)
        })
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if next_thread_id <= max_thread_id
        || next_timer_sequence == 0
        || next_request_sequence == 0
        || next_timer_sequence != 1
            && !uses_session_service(program, SessionService::DelayNanos)
            && !thread_scheduler::uses_sleep(program)
            && !timer::uses(program)
        || next_request_sequence != 1 && !uses_session_service(program, SessionService::HostEcho)
    {
        return Err(CheckpointError::InvalidEncoding);
    }
    if let Some(selected_id) = selected {
        if remaining_quantum == 0 || remaining_quantum > SCHEDULER_QUANTUM {
            return Err(CheckpointError::InvalidEncoding);
        }
        let selected_context = contexts
            .iter()
            .find(|context| context.id == selected_id)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if selected_context.terminal.is_some() || selected_context.blocked.is_some() {
            return Err(CheckpointError::InvalidEncoding);
        }
    } else if remaining_quantum != 0 {
        return Err(CheckpointError::InvalidEncoding);
    }

    let mut ready_ids = BTreeMap::new();
    for thread_id in ready {
        let context = contexts
            .iter()
            .find(|context| context.id == *thread_id)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if context.terminal.is_some()
            || context.blocked.is_some()
            || Some(*thread_id) == selected
            || ready_ids.insert(*thread_id, ()).is_some()
        {
            return Err(CheckpointError::InvalidEncoding);
        }
    }
    if selected.is_some() && ready.len() + 1 + blocked_count != live_count {
        return Err(CheckpointError::InvalidEncoding);
    }
    if selected.is_none() && (!ready.is_empty() || blocked_count != live_count) {
        return Err(CheckpointError::InvalidEncoding);
    }

    let mut queued_contexts = BTreeMap::new();
    for (object_index, monitor) in monitors.iter().enumerate() {
        let Some(monitor) = monitor else {
            continue;
        };
        let object_id = objects[object_index].id;
        if objects
            .get(object_index)
            .is_none_or(|object| !object.construction_complete)
            || monitor.owner_thread.is_none()
            || monitor.reentry_count == 0
            || monitor.entry_queue.len() > contexts.len()
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let owner = monitor.owner_thread.expect("checked present owner");
        let owner_context = contexts
            .iter()
            .find(|context| context.id == owner)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if owner_context.terminal.is_some() {
            return Err(CheckpointError::InvalidEncoding);
        }
        for thread_id in &monitor.entry_queue {
            if *thread_id == owner || queued_contexts.insert(*thread_id, object_id).is_some() {
                return Err(CheckpointError::InvalidEncoding);
            }
            let context = contexts
                .iter()
                .find(|context| context.id == *thread_id)
                .ok_or(CheckpointError::InvalidEncoding)?;
            if context.terminal.is_some()
                || context.blocked != Some(SchedulerBlock::Monitor(object_id))
            {
                return Err(CheckpointError::InvalidEncoding);
            }
        }
    }
    let mut timer_sequences = BTreeMap::new();
    let mut host_sequences = BTreeMap::new();
    for context in contexts {
        let Some(blocked) = context.blocked else {
            continue;
        };
        let frame = context.frames.last().ok_or(CheckpointError::InvalidFrame)?;
        let method = &program.methods[frame.method];
        match blocked {
            SchedulerBlock::ClassInitialization(_) => {
                // The class-state validator checks the owner and the suspended opcode.
            }
            SchedulerBlock::Monitor(object_id) => {
                if queued_contexts.get(&context.id) != Some(&object_id) {
                    return Err(CheckpointError::InvalidEncoding);
                }
                let waiting_on_entry = match method.instructions[frame.position].op {
                    Op::MonitorEnter => frame.stack.last() == Some(&Value::Object(object_id)),
                    Op::CallInstance(site_id) => {
                        let Some(site) = program.call_sites.get(site_id) else {
                            return Err(CheckpointError::InvalidFrame);
                        };
                        let Some(start) = frame.stack.len().checked_sub(site.parameters.len() + 1)
                        else {
                            return Err(CheckpointError::InvalidFrame);
                        };
                        let receiver_matches =
                            frame.stack.get(start) == Some(&Value::Object(object_id));
                        let target_is_synchronized = heap_object(objects, object_id)
                            .and_then(|object| resolve_instance_target(program, site, object.class))
                            .and_then(|target| program.methods.get(target))
                            .is_some_and(is_synchronized_instance);
                        receiver_matches && target_is_synchronized
                    }
                    _ => false,
                };
                if !waiting_on_entry {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::ServiceRepaints(canvas) => {
                let service_call = frame
                    .position
                    .checked_sub(1)
                    .and_then(|position| method.instructions.get(position))
                    .is_some_and(|instruction| match instruction.op {
                        Op::Lcdui(LcduiCall::Ui(ui::UiCall::ServiceRepaints)) => true,
                        Op::CallInstance(site_id) => {
                            let Some(site) = program.call_sites.get(site_id) else {
                                return false;
                            };
                            site.owner == ClassId::Canvas
                                && site.name == b"serviceRepaints"
                                && site.descriptor == b"()V"
                                && site.targets.iter().any(|(_, target)| {
                                    program.methods.get(*target).is_some_and(|target| {
                                        target.owner == ClassId::Canvas
                                            && target.name == b"serviceRepaints"
                                            && target.descriptor == b"()V"
                                            && target.instructions.len() == 3
                                            && target.instructions[0].op == Op::LoadReference(0)
                                            && target.instructions[1].op
                                                == Op::Lcdui(LcduiCall::Ui(
                                                    ui::UiCall::ServiceRepaints,
                                                ))
                                            && target.instructions[2].op == Op::ReturnVoid
                                    })
                                })
                        }
                        _ => false,
                    });
                if !ui::uses_service_repaints(program)
                    || !service_call
                    || !heap_object(objects, canvas).is_some_and(|object| {
                        program
                            .class_environment
                            .is_assignable(object.class, ClassId::Canvas)
                    })
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::Timer { deadline, sequence } => {
                let timer_poll = timer::is_poll(program, frame);
                if deadline > MAX_VIRTUAL_NANOS
                    || deadline == 0 && !timer_poll
                    || sequence == 0
                    || sequence >= next_timer_sequence
                    || timer_sequences.insert(sequence, ()).is_some()
                {
                    return Err(CheckpointError::InvalidEncoding);
                }
                let session_delay = frame.position > 0
                    && method.instructions[frame.position - 1].op
                        == Op::SessionCall(SessionService::DelayNanos)
                    && frame.stack.last() == Some(&Value::Int(0));
                if !session_delay
                    && !thread_scheduler::is_sleep_continuation(program, frame)
                    && !timer_poll
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::Host(pending) => {
                if pending.operation != HostOperation::Echo
                    || pending.sequence == 0
                    || pending.sequence >= next_request_sequence
                    || host_sequences.insert(pending.sequence, ()).is_some()
                {
                    return Err(CheckpointError::InvalidEncoding);
                }
                if frame.position == 0
                    || frame.method != pending.caller_method
                    || method.instructions[frame.position].pc != pending.continuation_pc
                {
                    return Err(CheckpointError::InvalidFrame);
                }
                let call = &method.instructions[frame.position - 1];
                if call.pc != pending.call_site_pc
                    || call.op != Op::SessionCall(SessionService::HostEcho)
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::ObjectWait { .. }
            | SchedulerBlock::ObjectWaitReacquire { .. }
            | SchedulerBlock::ThreadJoin { .. } => return Err(CheckpointError::UnsupportedState),
        }
    }

    let mut requested_by_method = Vec::new();
    requested_by_method
        .try_reserve_exact(program.methods.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in &program.methods {
        requested_by_method.push(Vec::<(usize, SchedulerRequestedFact)>::new());
    }
    for (context_index, context) in contexts.iter().enumerate() {
        if context.terminal.is_some() {
            continue;
        }
        let offset = frame_offsets[context_index];
        for (depth, frame) in context.frames.iter().enumerate() {
            let flat_index = offset + depth;
            let requests = &mut requested_by_method[frame.method];
            requests
                .try_reserve(1)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            let top = depth + 1 == context.frames.len();
            let pending_result = top && matches!(context.blocked, Some(SchedulerBlock::Host(_)));
            let initializing = context
                .frames
                .get(depth + 1)
                .is_some_and(|child| class_init::driver(&program.methods[child.method]));
            requests.push((
                frame.position - usize::from(pending_result),
                SchedulerRequestedFact::Frame {
                    index: flat_index,
                    check_stack: (top && !pending_result) || initializing,
                    pending_result,
                },
            ));
        }
        for child_depth in 1..context.frames.len() {
            let parent_flat = offset + child_depth - 1;
            let child_flat = offset + child_depth;
            let parent = context.frames.get(child_depth - 1).expect("parent frame");
            let child = context.frames.get(child_depth).expect("child frame");
            if class_init::driver(&program.methods[child.method]) {
                if !class_init::checkpoint_edge(program, parent, child) {
                    return Err(CheckpointError::InvalidFrame);
                }
                continue;
            }
            let parent_method = &program.methods[parent.method];
            let call_pc = child.call_site_pc.ok_or(CheckpointError::InvalidFrame)?;
            let call_position = parent_method
                .instructions
                .binary_search_by_key(&call_pc, |instruction| instruction.pc)
                .map_err(|_| CheckpointError::InvalidFrame)?;
            let operation = &parent_method.instructions[call_position].op;
            let rms_refresh = rms_enumeration::checkpoint_refresh_edge(
                operation,
                parent_method,
                child,
                program,
                objects,
            );
            if parent.position != call_position + 1
                || !(rms_refresh
                    || checkpoint_call_matches(
                        operation,
                        parent_method.owner,
                        child,
                        program,
                        objects,
                    ))
            {
                return Err(CheckpointError::InvalidFrame);
            }
            let requests = &mut requested_by_method[parent.method];
            requests
                .try_reserve(1)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            requests.push((
                call_position,
                if rms_refresh {
                    SchedulerRequestedFact::RmsRefreshCaller {
                        parent: parent_flat,
                        child: child_flat,
                    }
                } else {
                    SchedulerRequestedFact::Caller {
                        parent: parent_flat,
                        child: child_flat,
                    }
                },
            ));
        }
    }

    for (method_id, requests) in requested_by_method.iter().enumerate() {
        if requests.is_empty() {
            continue;
        }
        let method = &program.methods[method_id];
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(requests.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        positions.extend(requests.iter().map(|(position, _)| *position));
        let shapes = method
            .validate_at_positions_with_environment(
                &program.methods,
                &program.fields,
                &positions,
                &program.class_environment,
                &program.call_sites,
            )
            .map_err(|error| {
                if error.kind == PrepareErrorKind::AllocationFailed {
                    CheckpointError::AllocationFailed
                } else {
                    CheckpointError::InvalidFrame
                }
            })?;
        for ((position, request), shape) in requests.iter().zip(shapes.iter()) {
            match *request {
                SchedulerRequestedFact::Frame {
                    index,
                    check_stack,
                    pending_result,
                } => {
                    let frame = flat_frames[index];
                    if frame.position != *position + usize::from(pending_result) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    validate_scheduler_frame_against_shape(
                        frame,
                        shape,
                        program,
                        objects,
                        check_stack,
                    )?;
                    image_stream::validate_frame(frame, method, objects)?;
                    if pending_result {
                        let Some((VerificationValue::Int, prefix)) = shape.stack.split_last()
                        else {
                            return Err(CheckpointError::InvalidFrame);
                        };
                        if frame.stack.len() != prefix.len() {
                            return Err(CheckpointError::InvalidFrame);
                        }
                        for (actual, expected) in frame.stack.iter().zip(prefix) {
                            validate_scheduler_value_against_fact(
                                *actual, *expected, program, objects,
                            )?;
                        }
                    }
                }
                SchedulerRequestedFact::Caller { parent, child } => {
                    let caller = flat_frames[parent];
                    let callee = flat_frames[child];
                    if caller.position != *position + 1 {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let instruction = method
                        .instructions
                        .get(*position)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if !checkpoint_call_matches(
                        &instruction.op,
                        method.owner,
                        callee,
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let callee_method = &program.methods[callee.method];
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(
                            callee_method.parameters.len() + usize::from(!callee_method.is_static),
                        )
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if caller.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in caller.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_scheduler_value_against_fact(
                            *actual, *expected, program, objects,
                        )?;
                    }
                }
                SchedulerRequestedFact::RmsRefreshCaller { parent, child } => {
                    let caller = flat_frames[parent];
                    let callee = flat_frames[child];
                    if caller.position != *position + 1 {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let instruction = method
                        .instructions
                        .get(*position)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if !rms_enumeration::checkpoint_refresh_edge(
                        &instruction.op,
                        method,
                        callee,
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let (operand_count, result) = match &instruction.op {
                        Op::RmsCall(call) => (
                            call.parameters().len() + usize::from(!call.is_static()),
                            call.result(&program.class_environment)
                                .map(verification_value_type),
                        ),
                        Op::RmsEnumeration(rms_enumeration::Call::ContinueRefresh) => (0, None),
                        _ => return Err(CheckpointError::InvalidFrame),
                    };
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(operand_count)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    let expected_len = prefix_len + usize::from(result.is_some());
                    if caller.stack.len() != expected_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in caller.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_scheduler_value_against_fact(
                            *actual, *expected, program, objects,
                        )?;
                    }
                    if let Some(result) = result {
                        validate_scheduler_value_against_fact(
                            *caller.stack.last().ok_or(CheckpointError::InvalidFrame)?,
                            result,
                            program,
                            objects,
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

pub(in crate::execution) fn validate_throwable_trace(
    program: &IntProgram,
    object_class: ClassId,
    trace: &[ThrowableTraceFrame],
) -> Result<(), CheckpointError> {
    if !program.class_environment.is_throwable(object_class)
        || trace.is_empty()
        || trace.len() > MAX_FRAMES
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    for (index, frame) in trace.iter().enumerate() {
        let method = program
            .methods
            .get(frame.method_id)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let instruction = method
            .instructions
            .iter()
            .find(|instruction| instruction.pc == frame.pc)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let builtin_constructor_fault = method.constructor
            && index + 1 == trace.len()
            && matches!(
                (method.owner, instruction.op),
                (ClassId::String, Op::StringInit(_))
                    | (ClassId::StringBuffer, Op::StringBufferInit(_))
                    | (ClassId::Vector, Op::VectorInit)
                    | (ClassId::Hashtable, Op::Hashtable(hashtable::Action::Init))
            );
        let form_fault = index + 1 == trace.len()
            && matches!(instruction.op, Op::Form(call) if call.can_throw(object_class));
        let random_fault = index + 1 == trace.len()
            && instruction.op == Op::RandomBoundCheck
            && object_class == ClassId::IllegalArgumentException;
        if !matches!(method.owner, ClassId::User(_))
            && !builtin_constructor_fault
            && !form_fault
            && !random_fault
            && !byte_io::generated(method)
            && !byte_input::is_class(method.owner)
            && method.owner != ClassId::Reader
            && !input_stream_reader::generated(method)
            && !writer::generated(method)
            && method.owner != ClassId::DataInputStream
            && method.owner != ClassId::DataOutputStream
            && method.owner != ClassId::PrintStream
            && !string_buffer::generated(method)
            && !vector::generated(method)
            && !hashtable::generated(method)
            && !random::generated(method)
            && !game_canvas_binding::generated(method)
            && !layer_sprite::generated(method)
            && !java_thread::generated(method)
            && !timer::resumable_frame(method)
            && !media::generated(method)
            && !image_stream::generated(method)
            && !class_reflection::is_factory(method)
            && !checked_exception::is_generated_method(method)
            && !object_methods::generated(method)
            && !strings::is_object_value_method(method)
            && !rms_enumeration::generated(method)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if let Some(next) = trace.get(index + 1) {
            let initializing = program.methods.get(next.method_id).is_some_and(|callee| {
                class_init::driver(callee)
                    && class_init::trigger_at(program, method, frame.pc, callee.owner, index == 0)
            });
            let links_to_next = initializing
                || match instruction.op {
                    Op::Call(target) => target == next.method_id,
                    Op::ClassCall(ClassCall::NewInstance) => {
                        class_reflection::trace_edge(program, method.owner, next.method_id)
                    }
                    Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|call| {
                        call.targets
                            .iter()
                            .any(|(_, target)| *target == next.method_id)
                    }),
                    _ => false,
                };
            if !links_to_next {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        } else {
            let explicit_construction = match instruction.op {
                Op::Call(target) => program
                    .methods
                    .get(target)
                    .is_some_and(|callee| callee.constructor && callee.owner == object_class),
                _ => false,
            };
            let implicit_null_fault = object_class == ClassId::NullPointerException
                && matches!(
                    instruction.op,
                    Op::Throw
                        | Op::GetField(..)
                        | Op::PutField(..)
                        | Op::CallInstance(_)
                        | Op::MidletNotify(..)
                        | Op::MidletAppProperty(..)
                        | Op::MidletPlatformRequest(..)
                        | Op::MonitorEnter
                        | Op::MonitorExit
                        | Op::ArrayLength
                        | Op::ArrayLoad(_)
                        | Op::ArrayStore(_)
                        | Op::ArrayCopy
                );
            let implicit_monitor_fault = object_class == ClassId::IllegalMonitorStateException
                && instruction.op == Op::MonitorExit;
            let implicit_array_fault = (object_class == ClassId::ArrayIndexOutOfBoundsException
                && matches!(instruction.op, Op::ArrayLoad(_) | Op::ArrayStore(_)))
                || (object_class == ClassId::NegativeArraySizeException
                    && matches!(
                        instruction.op,
                        Op::NewArray(_) | Op::NewTypedArray(_) | Op::NewMultiArray { .. }
                    ))
                || (object_class == ClassId::ArrayStoreException
                    && instruction.op == Op::ArrayStore(ArrayKind::Reference));
            let implicit_cast_fault = object_class == ClassId::ClassCastException
                && matches!(instruction.op, Op::CheckCast(_));
            let implicit_arithmetic_fault = object_class == ClassId::ArithmeticException
                && is_division_or_remainder(instruction.op);
            let implicit_numeric_text_fault = match instruction.op {
                Op::DoubleText(call) => call.can_throw(object_class),
                Op::BoxedIntegral(call) => call.can_throw(object_class),
                Op::SystemCall(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_lcdui_fault = match instruction.op {
                Op::Lcdui(call) => call.can_throw(object_class),
                Op::Call(target) => program
                    .methods
                    .get(target)
                    .and_then(ui::builtin_call)
                    .is_some_and(|call| LcduiCall::Ui(call).can_throw(object_class)),
                Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|site| {
                    site.targets.iter().any(|(_, target)| {
                        ui::builtin_call(&program.methods[*target])
                            .is_some_and(|call| LcduiCall::Ui(call).can_throw(object_class))
                    })
                }),
                _ => false,
            };
            let implicit_string_fault = match instruction.op {
                Op::StringCall(call) => call.can_throw(object_class),
                Op::StringInit(constructor) => constructor.can_throw(object_class),
                _ => false,
            };
            let implicit_string_buffer_fault = match instruction.op {
                Op::StringBuffer(call) => call.can_throw(object_class),
                Op::StringBufferInit(constructor) => constructor.can_throw(object_class),
                Op::Vector(call) => call.can_throw(object_class),
                Op::VectorInit => object_class == ClassId::IllegalArgumentException,
                Op::Hashtable(action) => action.can_throw(object_class),
                _ => false,
            };
            let implicit_command_fault = match instruction.op {
                Op::CommandCall(call) => call.can_throw(object_class),
                Op::CommandInit(constructor) => constructor.can_throw(object_class),
                _ => false,
            };
            let implicit_thread_fault = match instruction.op {
                Op::JavaThread(call) => call.can_throw(object_class),
                Op::ObjectMonitor(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_library_fault = match instruction.op {
                Op::RmsCall(call) => call.can_throw(object_class),
                Op::RmsEnumeration(call) => call.can_throw(object_class),
                Op::ClassCall(call) => call.can_throw(object_class),
                Op::TimerCall(call) => call.can_throw(object_class),
                Op::Media(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_class_init_fault = class_init::uses(program)
                && ((object_class == ClassId::Error
                    && class_init::initializer_fault_site(method, instruction.pc))
                    || (object_class == ClassId::NoClassDefFoundError
                        && (class_init::operation_class(program, instruction.op).is_some_and(
                            |class| program.class_environment.initializers.contains_key(&class),
                        ) || (index == 0
                            && instruction.pc == 0
                            && (method.is_static || method.constructor)
                            && program
                                .class_environment
                                .initializers
                                .contains_key(&method.owner)))));
            let implicit_interface_fault = object_class == ClassId::Error
                && matches!(instruction.op, Op::CallInstance(site)
                    if program.call_sites.get(site).is_some_and(|site| site.kind == CallKind::Interface));
            let implicit_io_fault = match instruction.op {
                Op::ByteIo(call) => call.can_throw(object_class),
                Op::HttpCall(call) => call.can_throw(object_class),
                Op::ByteIoInit(constructor) => constructor.can_throw(object_class),
                Op::ByteInputInit(constructor) => constructor.can_throw(object_class),
                Op::PrintEncode(kind) => kind.can_throw(object_class),
                Op::DataInputDecode(data_input::Decode::ModifiedUtf)
                | Op::DataOutputEncode(data_output::Encode::ModifiedUtf) => matches!(
                    object_class,
                    ClassId::UtfDataFormatException | ClassId::NullPointerException
                ),
                Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|site| {
                    site.targets.iter().any(|(_, target)| {
                        byte_io::native_call(&program.methods[*target])
                            .is_some_and(|call| call.can_throw(object_class))
                            || http_connection::native_call(&program.methods[*target])
                                .is_some_and(|call| call.can_throw(object_class))
                    })
                }),
                _ => false,
            };
            let implicit_platform_request_fault = object_class
                == ClassId::ConnectionNotFoundException
                && matches!(instruction.op, Op::MidletPlatformRequest(..));
            let implicit_game_canvas_fault = match instruction.op {
                Op::GameCanvas(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_layer_sprite_fault = match instruction.op {
                Op::LayerSprite(call) => call.can_throw(object_class),
                Op::LayerSpriteInit(init) => init.can_throw(object_class),
                _ => false,
            };
            let implicit_copy_fault = instruction.op == Op::ArrayCopy
                && matches!(
                    object_class,
                    ClassId::ArrayStoreException | ClassId::IndexOutOfBoundsException
                );
            if !explicit_construction
                && !implicit_null_fault
                && !implicit_monitor_fault
                && !implicit_array_fault
                && !implicit_string_fault
                && !implicit_string_buffer_fault
                && !implicit_io_fault
                && !implicit_interface_fault
                && !implicit_game_canvas_fault
                && !implicit_layer_sprite_fault
                && !form_fault
                && !implicit_copy_fault
                && !implicit_lcdui_fault
                && !implicit_arithmetic_fault
                && !implicit_numeric_text_fault
                && !implicit_cast_fault
                && !implicit_command_fault
                && !implicit_thread_fault
                && !implicit_library_fault
                && !implicit_platform_request_fault
                && !(matches!(instruction.op, Op::RandomBoundCheck | Op::NativeCall(_))
                    && object_class == ClassId::IllegalArgumentException)
                && !implicit_class_init_fault
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
    }
    let root_method = trace[0].method_id;
    let permitted_root = if program.entries.contains(&root_method) {
        true
    } else {
        let scheduler_checkpoint = program
            .checkpoint_identity
            .as_ref()
            .is_some_and(|identity| {
                matches!(
                    identity.preparation_mode,
                    CHECKPOINT_SCHEDULER_PREPARATION_MODE | CHECKPOINT_MIDLET_PREPARATION_MODE
                )
            });
        scheduler_checkpoint
            && (program
                .methods
                .get(root_method)
                .is_some_and(|method| is_prepared_callback(method) || timer::is_worker(method))
                || java_thread::is_thread_execution_root(program, root_method))
    };
    if !permitted_root {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}
pub(in crate::execution) fn validate_heap_counter(
    objects: &[ObjectRecord],
    next_id: u64,
) -> Result<(), CheckpointError> {
    if next_id == 0
        || objects.first().is_some_and(|object| object.id.0 == 0)
        || objects.windows(2).any(|pair| pair[0].id.0 >= pair[1].id.0)
        || objects.last().is_some_and(|object| object.id.0 >= next_id)
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}

pub(in crate::execution) fn validate_object_graph(
    program: &IntProgram,
    static_fields: &[Value],
    objects: &[ObjectRecord],
    heap_limits: MidletHeapLimits,
) -> Result<(), CheckpointError> {
    if objects.first().is_some_and(|object| object.id.0 == 0)
        || objects.windows(2).any(|pair| pair[0].id.0 >= pair[1].id.0)
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if let Some(limit) = heap_limits.instance_field_slots {
        if user_instance_field_slots(objects).ok_or(CheckpointError::InvalidObjectGraph)? > limit {
            return Err(CheckpointError::InputTooLarge);
        }
    }
    class_reflection::validate_mirrors(&program.class_environment, objects)?;
    if list::uses(program) && !list::valid_constant(program, static_fields, objects) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if form::uses_alerts(program) && !alert_constants::valid(program, static_fields, objects) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let expected_static_count = program
        .fields
        .iter()
        .filter(|field| field.is_static)
        .count();
    if static_fields.len() != expected_static_count {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    for field in program.fields.iter().filter(|field| field.is_static) {
        let value = *static_fields
            .get(field.slot)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        validate_field_value(value, field, program, objects)?;
        if !natives::valid_device_lights_static(program, field, value) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if matches!(
            field.owner,
            ClassId::Thread | ClassId::BoxedByte | ClassId::BoxedLong | ClassId::BoxedInteger
        ) && field
            .constant_value
            .is_some_and(|constant| {
                matches!(constant, FieldConstantValue::Primitive(constant) if constant != value)
            })
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }
    print_stream::validate_standard(program, static_fields, objects)?;
    let features = HeapFeatures::of(program);
    if !media::within_budget(objects) {
        return Err(CheckpointError::InputTooLarge);
    }
    let byte_array_output_layout_ready = program
        .class_environment
        .class(ClassId::ByteArrayOutputStream)
        .is_some_and(|class| class.declared_fields.len() == 2);
    let byte_array_input_layout_ready = byte_input::has_layout(&program.class_environment);
    let data_input_layout_ready = data_input::has_layout(&program.class_environment);
    let data_output_layout_ready = data_output::has_layout(&program.class_environment);
    let mut array_bytes = 0usize;
    let mut string_bytes = 0usize;
    let mut string_buffer_bytes = 0usize;
    let mut image_bytes = 0usize;
    for object in objects {
        if !vector::enumeration::valid(object) || !hashtable::valid_object(program, object, objects)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if object.class == ClassId::Math
            || (object.class == ClassId::ClassCastException && !features.reference_checks)
            || (object.class == ClassId::ArithmeticException && !features.arithmetic_faults)
            || (object.class == ClassId::NumberFormatException
                && !features.allows_number_format_exception_objects())
            || (object.class == ClassId::StringBuffer && !features.string_buffers)
            || (program
                .class_environment
                .is_assignable(object.class, ClassId::Random)
                && !features.random)
            || (!features.threads
                && matches!(
                    object.class,
                    ClassId::Thread
                        | ClassId::IllegalThreadStateException
                        | ClassId::InterruptedException
                ))
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !object.construction_complete {
            return Err(CheckpointError::UnsupportedState);
        }
        if !print_stream::valid_instance(&program.class_environment, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if program
            .class_environment
            .is_assignable(object.class, ClassId::Command)
            && (!features.commands || !command::valid_object(program, object, objects))
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let class = program
            .class_environment
            .class(object.class)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if object.class == ClassId::PackageInputStream {
            if !matches!(&object.body, ObjectBody::PackageInput(state) if state.valid())
                || object.throwable_trace.is_some()
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if program
            .class_environment
            .is_class_assignable(object.class, ClassId::ByteArrayOutputStream)
            && !byte_array_output_layout_ready
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !byte_array_input_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::ByteArrayInputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !data_input_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::DataInputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !data_output_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::DataOutputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if object.class == ClassId::String {
            let ObjectBody::String { value, interned } = &object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.strings || object.throwable_trace.is_some() {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            string_bytes = string_bytes
                .checked_add(value.as_units().len() * 2)
                .filter(|n| *n <= strings::MAX_STRING_BYTES)
                .ok_or(CheckpointError::InputTooLarge)?;
            if *interned && objects.iter().any(|other| other.id.0 < object.id.0 && matches!(&other.body, ObjectBody::String { value: previous, interned: true } if previous == value)) { return Err(CheckpointError::InvalidObjectGraph); }
            continue;
        }
        if object.class == ClassId::StringBuffer {
            let ObjectBody::StringBuffer(state) = &object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.string_buffers
                || object.throwable_trace.is_some()
                || state.capacity < state.units.len()
                || state.capacity > string_buffer::MAX_BUFFER_BYTES / 2
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            string_buffer_bytes = string_buffer_bytes
                .checked_add(state.capacity * 2)
                .filter(|n| *n <= string_buffer::MAX_BUFFER_BYTES)
                .ok_or(CheckpointError::InputTooLarge)?;
            continue;
        }
        if object.class == ClassId::Display {
            let ObjectBody::Display { midlet } = object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.ui
                || object.throwable_trace.is_some()
                || heap_object(objects, midlet).is_none_or(|owner| {
                    !owner.construction_complete
                        || !program
                            .class_environment
                            .is_assignable(owner.class, ClassId::Midlet)
                })
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if object.class == ClassId::PcmPlayer {
            if !features.media || !media::valid_player(object, program, objects) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if matches!(object.body, ObjectBody::Player(_)) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if object.class == ClassId::RecordStore {
            if !features.rms || !rms::valid_body(object, objects) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if object.class == ClassId::RecordEnumerationImpl {
            if !features.rms_enumerations
                || !rms_enumeration::valid_body(object, objects, &program.class_environment)
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            array_bytes = array_bytes
                .checked_add(
                    object
                        .array_bytes()
                        .ok_or(CheckpointError::InvalidObjectGraph)?,
                )
                .filter(|total| *total <= heap_limits.array_bytes)
                .ok_or(CheckpointError::InputTooLarge)?;
            continue;
        }
        if let Some(base) = form::storage_class(&program.class_environment, object.class) {
            if !features.forms || !form::valid(base, object, objects, &program.class_environment) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        } else if matches!(
            object.body,
            ObjectBody::Form(_)
                | ObjectBody::List(_)
                | ObjectBody::StringItem(_)
                | ObjectBody::TextField(_)
                | ObjectBody::ChoiceGroup(_)
                | ObjectBody::Alert(_)
        ) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if is_lcdui_object_class(object.class) {
            if !features.lcdui || object.throwable_trace.is_some() {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            lcdui::validate_body(
                object,
                objects,
                &mut image_bytes,
                heap_limits.image_bytes,
                features.fonts,
            )?;
            continue;
        }
        if is_array_class(object.class) {
            if !features.arrays
                || (!features.char_arrays && object.class == ClassId::CharArray)
                || (!features.short_arrays && object.class == ClassId::ShortArray)
                || (!features.wide_arrays && is_wide_array(object.class))
                || (!features.boolean_arrays && object.class == ClassId::BooleanArray)
                || (!features.object_arrays && object.class == ClassId::ObjectArray)
                || (!features.typed_arrays && matches!(object.class, ClassId::TypedArray(_)))
                || object.throwable_trace.is_some()
                || !matches!(
                    (&object.body, object.class),
                    (ObjectBody::IntArray(_), ClassId::IntArray)
                        | (ObjectBody::ByteArray(_), ClassId::ByteArray)
                        | (ObjectBody::BooleanArray(_), ClassId::BooleanArray)
                        | (ObjectBody::CharArray(_), ClassId::CharArray)
                        | (ObjectBody::ShortArray(_), ClassId::ShortArray)
                        | (ObjectBody::LongArray(_), ClassId::LongArray)
                        | (ObjectBody::FloatArray(_), ClassId::FloatArray)
                        | (ObjectBody::DoubleArray(_), ClassId::DoubleArray)
                        | (
                            ObjectBody::ReferenceArray(_),
                            ClassId::ObjectArray | ClassId::TypedArray(_)
                        )
                )
                || object.array_len().is_none_or(|length| {
                    length
                        > ArrayKind::of_class(object.class)
                            .expect("validated array class")
                            .element_limit(heap_limits)
                })
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            array_bytes = array_bytes
                .checked_add(
                    object
                        .array_bytes()
                        .ok_or(CheckpointError::InvalidObjectGraph)?,
                )
                .filter(|total| *total <= heap_limits.array_bytes)
                .ok_or(CheckpointError::InputTooLarge)?;
            if let ObjectBody::ReferenceArray(values) = &object.body {
                let component = program
                    .class_environment
                    .reference_component(object.class)
                    .ok_or(CheckpointError::InvalidObjectGraph)?;
                for id in values.iter().copied().filter(|id| id.0 != 0) {
                    let value =
                        heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
                    if !program
                        .class_environment
                        .is_assignable(value.class, component)
                    {
                        return Err(CheckpointError::InvalidObjectGraph);
                    }
                }
            }
            continue;
        }
        let fields = object
            .instance_fields()
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if class.is_interface || class.is_abstract || fields.len() != class.instance_layout.len() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !java_thread::valid_object_state(program, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !random::valid_object(&program.class_environment, &program.fields, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !http_connection::valid_object(object, objects) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        for field_id in &class.instance_layout {
            let field = program
                .fields
                .get(*field_id)
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            let value = *fields
                .get(field.slot)
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            validate_field_value(value, field, program, objects)?;
        }
        if !layer_sprite::validate_object(program, object, objects) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if program.class_environment.is_throwable(object.class) {
            let trace = object
                .throwable_trace
                .as_deref()
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            validate_throwable_trace(program, object.class, trace)?;
        } else if object.throwable_trace.is_some() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }
    rms_enumeration::validate_all(objects)?;
    Ok(())
}
pub(in crate::execution) fn validate_scheduler_reference(
    value: Value,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)
}

pub(in crate::execution) fn validate_scheduler_frame_against_shape(
    frame: &IntFrame,
    shape: &FrameShape,
    program: &IntProgram,
    objects: &[ObjectRecord],
    check_stack: bool,
) -> Result<(), CheckpointError> {
    if check_stack
        && (frame.stack.len() != shape.stack.len()
            || runtime_stack_words(&frame.stack) != verification_stack_words(&shape.stack))
    {
        return Err(CheckpointError::InvalidFrame);
    }
    validate_wide_local_pairs(frame, shape)?;
    if check_stack {
        for (actual, expected) in frame.stack.iter().zip(&shape.stack) {
            validate_scheduler_value_against_fact(*actual, *expected, program, objects)?;
        }
    }
    for (actual, expected) in frame.locals.iter().zip(&shape.locals) {
        match (actual, expected) {
            (None, Some(VerificationValue::WideTail)) => {}
            (None, Some(_)) | (Some(_), Some(VerificationValue::WideTail)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (Some(actual), Some(expected)) => {
                validate_scheduler_value_against_fact(*actual, *expected, program, objects)?;
            }
            (Some(actual), None) => validate_scheduler_reference(*actual, objects)?,
            (None, None) => {}
        }
    }
    Ok(())
}

pub(in crate::execution) fn validate_scheduler_value_against_fact(
    value: Value,
    expected: VerificationValue,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_scheduler_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), VerificationValue::Int) => true,
        (Value::Long(_), VerificationValue::Long) => true,
        (Value::Float(_), VerificationValue::Float) => true,
        (Value::Double(_), VerificationValue::Double) => true,
        (Value::Null, VerificationValue::Null | VerificationValue::Reference(_)) => true,
        (Value::Object(id), VerificationValue::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        (_, VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)) => {
            return Err(CheckpointError::UnsupportedState)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

pub(in crate::execution) fn validate_frame_against_shape(
    frame: &IntFrame,
    shape: &FrameShape,
    program: &IntProgram,
    objects: &[ObjectRecord],
    check_stack: bool,
) -> Result<(), CheckpointError> {
    if check_stack
        && (frame.stack.len() != shape.stack.len()
            || runtime_stack_words(&frame.stack) != verification_stack_words(&shape.stack))
    {
        return Err(CheckpointError::InvalidFrame);
    }
    validate_wide_local_pairs(frame, shape)?;
    if check_stack {
        for (actual, expected) in frame.stack.iter().zip(&shape.stack) {
            validate_value_against_fact(*actual, *expected, program, objects)?;
        }
    }
    for (actual, expected) in frame.locals.iter().zip(&shape.locals) {
        match (actual, expected) {
            (None, Some(VerificationValue::WideTail)) => {}
            (None, Some(_)) | (Some(_), Some(VerificationValue::WideTail)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (Some(actual), Some(expected)) => {
                validate_value_against_fact(*actual, *expected, program, objects)?;
            }
            (Some(actual), None) => validate_heap_reference(*actual, objects)?,
            (None, None) => {}
        }
    }
    Ok(())
}

pub(in crate::execution) fn validate_wide_local_pairs(
    frame: &IntFrame,
    shape: &FrameShape,
) -> Result<(), CheckpointError> {
    if frame.locals.len() != shape.locals.len() {
        return Err(CheckpointError::InvalidFrame);
    }
    for index in 0..frame.locals.len() {
        let actual = frame.locals[index];
        let expected = shape.locals[index];
        match (actual, expected) {
            (Some(value), Some(fact)) if value.is_wide() || fact.is_wide() => {
                let same_type = matches!(
                    (value, fact),
                    (Value::Long(_), VerificationValue::Long)
                        | (Value::Double(_), VerificationValue::Double)
                );
                if !same_type
                    || frame.locals.get(index + 1) != Some(&None)
                    || shape.locals.get(index + 1) != Some(&Some(VerificationValue::WideTail))
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (Some(value), None) if value.is_wide() => {
                if frame.locals.get(index + 1) != Some(&None)
                    || shape.locals.get(index + 1) != Some(&None)
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (None, Some(VerificationValue::WideTail)) => {
                if index == 0
                    || !matches!(
                        (frame.locals[index - 1], shape.locals[index - 1]),
                        (Some(Value::Long(_)), Some(VerificationValue::Long))
                            | (Some(Value::Double(_)), Some(VerificationValue::Double))
                    )
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (Some(_), Some(VerificationValue::WideTail))
            | (None, Some(VerificationValue::Long | VerificationValue::Double)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (None, Some(_)) | (None, None) | (Some(_), None) | (Some(_), Some(_)) => {}
        }
    }
    Ok(())
}

pub(in crate::execution) fn validate_value_against_fact(
    value: Value,
    expected: VerificationValue,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), VerificationValue::Int) => true,
        (Value::Long(_), VerificationValue::Long) => true,
        (Value::Float(_), VerificationValue::Float) => true,
        (Value::Double(_), VerificationValue::Double) => true,
        (Value::Null, VerificationValue::Null | VerificationValue::Reference(_)) => true,
        (Value::Object(id), VerificationValue::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        (_, VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)) => {
            return Err(CheckpointError::UnsupportedState)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

pub(in crate::execution) fn validate_field_value(
    value: Value,
    field: &FieldProgram,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    if field.normalize_store_value(value) != value {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    validate_typed_value(value, field.value_type, program, objects)
}

pub(in crate::execution) fn validate_typed_value(
    value: Value,
    expected: ValueType,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), ValueType::Int) => true,
        (Value::Long(_), ValueType::Long) => true,
        (Value::Float(_), ValueType::Float) => true,
        (Value::Double(_), ValueType::Double) => true,
        (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidObjectGraph)
    }
}

pub(in crate::execution) fn validate_heap_reference(
    value: Value,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    match value {
        Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => Ok(()),
        Value::Object(id) => match heap_object(objects, id) {
            Some(object) if object.construction_complete => Ok(()),
            _ => Err(CheckpointError::InvalidObjectGraph),
        },
        Value::UninitializedObject(_) => Err(CheckpointError::UnsupportedState),
    }
}

pub(in crate::execution) fn is_prepared_callback(method: &MethodProgram) -> bool {
    (matches!(method.owner, ClassId::User(_))
        || method.owner == ClassId::Canvas
            && ui::is_canvas_callback((method.name.as_slice(), method.descriptor.as_slice()))
        || game_canvas_binding::is_default_paint(method))
        && !method.is_static
        && is_host_callback_access(method.access_flags)
        && !method.constructor
        && method.native_hook.is_none()
        && (is_callback_descriptor(&method.descriptor)
            || ui::is_listener_callback(method)
            || media::is_listener_callback(method))
}

pub(in crate::execution) fn prepared_callback(
    program: &IntProgram,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<usize> {
    let environment = &program.class_environment;
    let (declaring, index) =
        select_class_implementation(environment, receiver_class, name, descriptor)?;
    let method = environment.class(declaring)?.methods[index].program_method?;
    is_prepared_callback(program.methods.get(method)?).then_some(method)
}

pub(in crate::execution) fn validate_frame_invocation_receiver(
    frame: &IntFrame,
    method: &MethodProgram,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    if method.is_static {
        if frame.invocation_receiver.is_none() {
            return Ok(());
        }
        return Err(CheckpointError::InvalidFrame);
    }
    let id = frame
        .invocation_receiver
        .ok_or(CheckpointError::InvalidFrame)?;
    if !string_buffer::valid_wrapper_receiver(frame, method, id)
        || !random::valid_wrapper_receiver(frame, method, id)
        || !vector::valid_wrapper_receiver(frame, method, id)
        || (hashtable::generated(method) && !vector::wrapper_receiver_matches(frame, method, id))
        || !object_methods::valid_receiver(frame, method, id)
        || !reference::valid_receiver(frame, method, id)
    {
        return Err(CheckpointError::InvalidFrame);
    }
    if checked_exception::is_generated_method(method) {
        let receiver = Value::Object(id);
        let receiver_offset = match method.instructions[frame.position].op {
            Op::GetField(_, _)
            | Op::ClassCall(ClassCall::GetClass(_))
            | Op::ThrowableTraceLength => Some(0),
            Op::ThrowableTraceFrame => Some(1),
            Op::CallInstance(site) => program
                .call_sites
                .get(site)
                .filter(|site| site.owner == ClassId::Throwable)
                .map(|_| 0),
            _ => None,
        };
        if frame.locals.first() != Some(&Some(receiver))
            || receiver_offset
                .is_some_and(|offset| frame.stack.iter().rev().nth(offset) != Some(&receiver))
        {
            return Err(CheckpointError::InvalidFrame);
        }
    }
    let object = heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
    if object.construction_complete
        && program
            .class_environment
            .is_assignable(object.class, method.owner)
    {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

pub(in crate::execution) fn checkpoint_call_matches(
    operation: &Op,
    caller: ClassId,
    child: &IntFrame,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> bool {
    match operation {
        Op::Call(target) => *target == child.method && child.invocation_receiver.is_none(),
        Op::ClassCall(ClassCall::NewInstance) => {
            class_reflection::checkpoint_edge(program, caller, child, objects)
        }
        Op::CallInstance(site_id) => {
            let Some(receiver_id) = child.invocation_receiver else {
                return false;
            };
            let Some(object) = heap_object(objects, receiver_id) else {
                return false;
            };
            let Some(site) = program.call_sites.get(*site_id) else {
                return false;
            };
            if !program
                .class_environment
                .is_assignable(object.class, site.owner)
            {
                return false;
            }
            site.target_for(object.class) == Some(child.method)
        }
        _ => false,
    }
}
