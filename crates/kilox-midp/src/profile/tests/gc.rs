// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use kilox_vm::execution::vm::gc::{
    allocation_need, incomplete_cleanup, under_pressure, AllocationNeed,
};

use crate::archive::PackageArchive;
use crate::graphics::{image::RasterImage, GraphicsState};
use crate::surface::Surface;

const MONITOR_PROOF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/compiled/MonitorProof.class"
));
const MONITOR_ROOTS: &[(&[u8], &[u8])] = &[
    (b"owner", b"()I"),
    (b"contender", b"()I"),
    (b"busy", b"()I"),
];

fn machine() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/gc-proof-45_3.jar"
            )),
            b"GcProof",
            b"makeGarbage",
            b"()I",
            &profile_bundles(),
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
    let mut program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/byte-array-output-45_3.jar"
        )),
        b"ByteArrayOutputProof",
        b"pressureAndRetainedAliases",
        b"()I",
        &profile_bundles(),
    )
    .unwrap();
    http_connection::register_classes(&mut program.class_environment);
    assert!(http_connection::uses(&program));
    assert!(byte_io::uses(&program));
    let mut machine = IntMachine::new(program);

    for _ in 0..2_000 {
        let frame = machine.frames.last().unwrap();
        let instruction = &machine.program.methods[frame.method].instructions[frame.position];
        let method = &machine.program.methods[frame.method];
        if method.name == b"bufferFor" && instruction.op == Op::NewArray(ArrayKind::Byte) {
            let Some(Value::Object(receiver)) = machine.thread_stack.local(frame, 0) else {
                panic!("write receiver");
            };
            let count = machine.instance_field_for_class(
                receiver,
                b"java/io/ByteArrayOutputStream",
                b"count",
                b"I",
            );
            let buffer = machine.instance_field_for_class(
                receiver,
                b"java/io/ByteArrayOutputStream",
                b"buf",
                b"[B",
            );
            assert_eq!(count, Some(Value::Int(1)));
            assert!(
                matches!(buffer, Some(Value::Object(id)) if machine.byte_array(id) == Some([7].as_slice()))
            );
            assert!(matches!(
                allocation_need(&machine, &machine.thread_stack, frame, None),
                Some(AllocationNeed::Array(2))
            ));
            return;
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
    let archive = PackageArchive::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/midp-http-get-45_3.jar"
    )))
    .unwrap();
    let entries = [
        (
            b"HttpGetProof".as_slice(),
            b"readBody".as_slice(),
            b"()I".as_slice(),
        ),
        (b"HttpGetProof", b"observer", b"()I"),
    ];
    let program = IntProgram::prepare_session_bundle_from_archive_with_classlibs(
        &archive,
        &entries,
        &[],
        &profile_bundles(),
    )
    .unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    let mut checked_component = false;

    for _ in 0..2_000 {
        let frame = machine.contexts[0].frames.last().unwrap();
        let instruction =
            &machine.engine.program.methods[frame.method].instructions[frame.position];
        if let Op::CallInstance(site_id) = &instruction.op {
            let site = &machine.engine.program.call_sites[*site_id];
            if site.name == b"getHost" {
                let need = allocation_need(
                    &machine.engine,
                    &machine.contexts[0].thread_stack,
                    frame,
                    None,
                );
                assert!(
                    matches!(need, Some(AllocationNeed::String(bytes)) if bytes >= 2 * "example.test".len())
                );
                checked_component = true;
            }
            if site.name == b"getResponseCode" {
                assert!(checked_component, "URL component preflight was not reached");
                let need = allocation_need(
                    &machine.engine,
                    &machine.contexts[0].thread_stack,
                    frame,
                    None,
                )
                .unwrap();
                assert!(matches!(
                    need,
                    AllocationNeed::ArrayStringBatch {
                        objects: 3,
                        array_bytes,
                        string_bytes,
                    } if array_bytes
                        == http_connection::MAX_RESPONSE_BYTES
                            + http_connection::MAX_HEADER_BLOCK_BYTES
                        && string_bytes > 0
                ));

                let used_string_bytes = machine.engine.objects.iter().fold(0, |sum, object| {
                    sum + match &object.body {
                        ObjectBody::String { value, .. } => value.as_units().len() * 2,
                        _ => 0,
                    }
                });
                let full_string_budget = JavaString::from_owned_units(vec![
                    b'a' as u16;
                    (strings::MAX_STRING_BYTES
                        - used_string_bytes)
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

fn append_monitor_object(machine: &mut SchedulerMachine, class: ClassId) -> ObjectId {
    let field_count = machine
        .engine
        .program
        .fields
        .iter()
        .filter(|field| !field.is_static)
        .count();
    let fields = vec![0u64; field_count].into_boxed_slice();
    let id = machine.engine.available_object_id().unwrap();
    machine.engine.objects.push(ObjectRecord {
        id,
        class,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(fields),
    });
    assert!(machine.engine.consume_object_id(id).is_ok());
    id
}

fn reach_queued_monitor(machine: &mut SchedulerMachine) -> ObjectId {
    for _ in 0..10_000 {
        if let Some(Value::Object(lock)) = machine.engine.static_field(b"lock", b"LMonitorProof;") {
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
        .position(|method| method.name == b"nested" && method.descriptor == b"(LMonitorProof;)I")
        .unwrap();
    let frame_root = append_monitor_object(&mut machine, monitor_class);
    let method = &machine.engine.program.methods[owner_method];
    assert!(method.is_static);
    assert_eq!(method.parameters, [ValueType::Reference(monitor_class)]);
    let mut frames = Vec::new();
    let mut thread_stack = ThreadStack::new();
    push_explicit_frame_into(
        &mut frames,
        &mut thread_stack,
        owner_method,
        method,
        None,
        &[Value::Object(frame_root)],
        None,
    )
    .unwrap();
    let context_id = machine.next_thread_id;
    machine.next_thread_id += 1;
    machine.next_timer_sequence = 2;
    machine.contexts.push(SchedulerContext {
        id: context_id,
        root_method: owner_method,
        guest_thread: None,
        implicit_thread: None,
        frames,
        thread_stack,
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
        let live = live_stack_len(&context.frames);
        for i in 0..live {
            if context.thread_stack.read_slot(i) == Some(Value::Object(lock)) {
                context.thread_stack.write_slot(i, Value::Null).unwrap();
            }
        }
        for frame in &mut context.frames {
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
        machine.thread_frame_locals(context_id, 0).unwrap()[0],
        Some(Value::Object(frame_root))
    );
    assert_eq!(
        machine.thread_state(context_id),
        Some(SchedulerThreadState::WaitingForTimer { deadline: 10 })
    );
    assert_eq!(machine.selected_thread_id(), selected);
    assert_eq!(machine.remaining_quantum(), quantum);
}

#[test]
fn profile_arena_round_trips_after_sweeping_its_last_slot() -> Result<(), Box<dyn std::error::Error>>
{
    let archive = PackageArchive::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/lcdui-midlet-45_3.jar"
    )))?;
    let program = IntProgram::prepare_midlet_bundle_from_archive_with_classlibs(
        &archive,
        b"LcduiMidletProof",
        &profile_bundles(),
    )
    .map_err(|error| format!("{error:?}"))?;
    let mut before =
        SchedulerMachine::new(program.clone()).map_err(|error| format!("{error:?}"))?;
    let mut restored = SchedulerMachine::new(program).map_err(|error| format!("{error:?}"))?;
    let live = before
        .engine
        .commit_lcdui_image(RasterImage::new_mutable(1, 1)?)
        .map_err(|error| format!("{error:?}"))?;
    before
        .engine
        .commit_lcdui_image(RasterImage::new_mutable(2, 2)?)
        .map_err(|error| format!("{error:?}"))?;
    // Keep the first image rooted for this collection without changing the saved layout.
    before.engine.static_fields.push(live);
    let plan = before
        .engine
        .plan_collection(&before.contexts, &before.monitors)
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(plan.reclaimed, 1);
    before.engine.apply_collection(
        plan,
        &mut before.monitors,
        Some(&mut before.active_monitors),
    );
    before.engine.static_fields.pop();

    let bytes = before.save_snapshot()?;
    restored.restore_snapshot(&bytes)?;
    assert_eq!(bytes, restored.save_snapshot()?);
    assert!(
        before == restored,
        "the swept arena must round-trip exactly"
    );
    let mut fork = before.engine.fork_detached();
    for engine in [&mut before.engine, &mut restored.engine, &mut fork] {
        let slot = engine
            .profile
            .arena_mut()
            .map_err(|e| format!("{e:?}"))?
            .insert_image(RasterImage::new_mutable(3, 3)?);
        assert_eq!(slot, 1);
    }
    Ok(())
}

#[test]
fn owned_graphics_and_display_edges_mark_their_heap_targets() {
    let mut environment = ClassEnvironment::test_environment();
    environment.enable_lcdui_objects();
    environment.enable_midlet();
    environment.enable_ui();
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
    let mut arena = MidpObjectArena::new();
    let display_slot = arena.insert_display(DisplayProfile { midlet });
    let image_slot = arena.insert_image(image);
    let image_graphics_slot = arena.insert_graphics(GraphicsProfile {
        target: GraphicsTarget::Image(image_id),
        state: image_state,
        font: None,
    });
    let screen_graphics_slot = arena.insert_graphics(GraphicsProfile {
        target: GraphicsTarget::Screen { canvas, lease: 1 },
        state: screen_state,
        font: None,
    });
    let objects = vec![
        ObjectRecord {
            id: midlet,
            class: environment.midp_id(MidpClass::Midlet),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Box::default()),
        },
        ObjectRecord {
            id: display,
            class: environment.midp_id(MidpClass::Display),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: TAG_DISPLAY,
                slot: display_slot,
            },
        },
        ObjectRecord {
            id: image_id,
            class: environment.midp_id(MidpClass::Image),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: TAG_IMAGE,
                slot: image_slot,
            },
        },
        ObjectRecord {
            id: image_graphics,
            class: environment.midp_id(MidpClass::Graphics),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: TAG_GRAPHICS,
                slot: image_graphics_slot,
            },
        },
        ObjectRecord {
            id: canvas,
            class: environment.midp_id(MidpClass::Canvas),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Box::default()),
        },
        ObjectRecord {
            id: screen_graphics,
            class: environment.midp_id(MidpClass::Graphics),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: TAG_GRAPHICS,
                slot: screen_graphics_slot,
            },
        },
        ObjectRecord {
            id: garbage,
            class: ClassId::Object,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Box::default()),
        },
    ];
    let objects = heap::ObjectHeap::from_vec(objects);
    let profile = test_profile(arena, None);
    let mut marker = Marker::new(&objects, &profile, &environment, None).unwrap();
    marker.object(display).unwrap();
    marker.object(image_graphics).unwrap();
    marker.object(screen_graphics).unwrap();
    let plan = marker.finish().unwrap();
    assert_eq!(
        (0..7).map(|i| plan.is_marked(i)).collect::<Vec<_>>(),
        [true, true, true, true, true, true, false]
    );
    assert_eq!(plan.reclaimed, 1);
}

#[test]
fn canvas_commands_and_listener_are_heap_edges() {
    let mut environment = ClassEnvironment::test_environment();
    environment.enable_ui();
    command::register_classes(&mut environment);
    let objects = [
        environment.midp_id(MidpClass::Canvas),
        environment.midp_id(MidpClass::Command),
        ClassId::User(0),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, class)| ObjectRecord {
        id: ObjectId(index as u64 + 1),
        class,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(Box::default()),
    })
    .collect::<Vec<_>>();
    let mut ui = ui::UiState::new(Surface::new(1, 1, 0xff00_0000).unwrap());
    let mut canvas = ui::CanvasState::new(ObjectId(1));
    canvas.commands.push(ObjectId(2));
    canvas.listener = Some(ObjectId(3));
    ui.canvases.push(canvas);

    let objects = heap::ObjectHeap::from_vec(objects);
    let profile = test_profile(MidpObjectArena::default(), Some(ui));
    let mut marker = Marker::new(&objects, &profile, &environment, None).unwrap();
    marker.object(ObjectId(1)).unwrap();
    assert_eq!(marker.finish().unwrap().reclaimed, 0);
    assert_eq!(
        Marker::new(&objects, &NoProfile, &environment, None)
            .unwrap()
            .finish()
            .unwrap()
            .reclaimed,
        3
    );
}

#[test]
fn allocation_counter_survives_large_ids_and_exhaustion_without_reuse() {
    let mut vm = machine();
    for _ in 0..2_000 {
        match vm.step() {
            Step::GarbageCollected { .. } => break,
            Step::Advanced { .. } => {}
            step => panic!("unexpected pre-collection transition: {step:?}"),
        }
    }
    assert!(vm.next_object_id > vm.objects.len() as u64 + 1);
    vm.next_object_id = 70_000;
    for _ in 0..100 {
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        if vm.objects.last().unwrap().id.0 == 70_000 {
            break;
        }
    }
    assert_eq!(vm.objects.last().unwrap().id.0, 70_000);
    let fork = vm.fork_detached();
    assert_eq!(fork, vm);

    vm.next_object_id = u64::MAX;
    let mut fork = vm.fork_detached();
    for _ in 0..100 {
        let frames = fork.frames.clone();
        let objects = fork.objects.clone();
        match fork.step() {
            Step::Advanced { .. } => {}
            Step::Failed(ExecutionError::ObjectIdExhausted) => {
                assert_eq!(fork.frames, frames);
                assert_eq!(fork.objects, objects);
                assert_eq!(fork.next_object_id, u64::MAX);
                return;
            }
            step => panic!("unexpected exhausted-counter stop: {step:?}"),
        }
    }
    panic!("allocation counter wrapped or was reused");
}

#[test]
fn collected_monitor_graph_keeps_large_ids_and_continues_the_queue() {
    let program =
        IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, MONITOR_ROOTS).unwrap();
    let mut source = SchedulerMachine::new(program).unwrap();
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
    assert_eq!(
        source.monitor_owner(source.engine.host_handle(lock)),
        Some(1)
    );
    assert_eq!(source.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        source.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        source.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
}

#[test]
fn constructor_keeps_the_launch_object_at_id_one() {
    let archive = PackageArchive::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/gc-session-45_3.jar"
    )))
    .unwrap();
    let program = IntProgram::prepare_constructor_bundle_from_archive_with_classlibs(
        &archive,
        b"GcSessionProof",
        &[CallbackEntry {
            receiver_class: b"GcSessionProof",
            name: b"tick",
            descriptor: b"(I)V",
        }],
        &profile_bundles(),
    )
    .unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    assert_eq!(machine.run(500), SchedulerRunStop::Complete);
    assert_eq!(machine.launch_receiver().unwrap().logical_id(), 1);
}

#[test]
fn telemetry_counters_track_steps_and_collections_without_affecting_equality() {
    let make = || {
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, MONITOR_ROOTS).unwrap();
        let mut m = SchedulerMachine::new(program).unwrap();
        let class = m
            .engine
            .program
            .class_environment
            .id_for_name(b"MonitorProof")
            .unwrap();
        append_monitor_object(&mut m, class);
        m
    };
    let mut machine = make();
    assert_eq!(machine.executed_steps(), 0);
    assert_eq!(machine.gc_collections(), 0);
    assert_eq!(machine.gc_reclaimed_objects(), 0);

    let plan = machine
        .engine
        .plan_collection(&machine.contexts, &machine.monitors)
        .unwrap();
    assert_eq!(plan.reclaimed, 1);
    machine.engine.apply_collection(
        plan,
        &mut machine.monitors,
        Some(&mut machine.active_monitors),
    );
    assert_eq!(machine.gc_collections(), 1);
    assert_eq!(machine.gc_reclaimed_objects(), 1);
    assert_eq!(machine.run(10_000), SchedulerRunStop::Complete);
    assert!(machine.executed_steps() > 0);

    // Telemetry counters are excluded from deterministic VM state equality.
    let mut clone_same = make();
    let plan = clone_same
        .engine
        .plan_collection(&clone_same.contexts, &clone_same.monitors)
        .unwrap();
    clone_same.engine.apply_collection(
        plan,
        &mut clone_same.monitors,
        Some(&mut clone_same.active_monitors),
    );
    assert_eq!(clone_same.run(10_000), SchedulerRunStop::Complete);
    clone_same.executed_steps = 0;
    clone_same.engine.gc_collections = 0;
    clone_same.engine.gc_reclaimed_objects = 0;
    assert_eq!(machine, clone_same);
}
