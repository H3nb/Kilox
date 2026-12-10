// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::{
    classfile::parse_class,
    execution::{SchedulerRunStop, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};

use super::canvas_runtime_tests::*;

fn repaint_region_reference(bytes: &[u8]) -> u16 {
    use kilox::classfile::Constant;
    let class = parse_class(bytes).unwrap();
    let name_and_type = class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(i, c)| match c {
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } if class.utf8_bytes(*name_index) == Some(b"repaint")
                && class.utf8_bytes(*descriptor_index) == Some(b"(IIII)V") =>
            {
                Some(i as u16)
            }
            _ => None,
        })
        .unwrap();
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(i, c)| {
            matches!(c, Constant::Methodref { name_and_type_index, .. } if *name_and_type_index == name_and_type)
                .then_some(i as u16)
        })
        .unwrap()
}

#[test]
fn service_repaints_waits_for_paint_from_key_callback() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();

    input(&mut vm, KeyInput::Pressed(52));
    input(&mut vm, KeyInput::Released(52));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"keyValue"), 52);
    assert_eq!(field(&vm, b"log"), 12_343);
    assert_eq!(field(&vm, b"paintCount"), 2);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);
    assert_eq!(vm.session().surface().pixels()[0], 0xff12_3456);
    assert_eq!(
        vm.session().presented_surface().unwrap().pixels()[0],
        0xff34_5678
    );

    vm.drive(10, 1_000).unwrap();
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 2);
    assert_eq!(field(&vm, b"log"), 12_3435);
    assert_eq!(vm.session().surface().pixels()[0], 0xff34_5678);
}

#[test]
fn service_repaints_inside_synchronized_paint_defers_the_new_repaint() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();

    input(&mut vm, KeyInput::Pressed(53));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"paintCount"), 2);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);

    vm.drive(10, 1_000).unwrap();
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 2);
    for _ in 0..2 {
        vm.drive(10, 1_000).unwrap();
    }
    assert_eq!(field(&vm, b"paintCount"), 4);
    assert!(!vm.session().is_painting());
}

#[test]
fn service_repaints_waits_for_an_already_running_paint() {
    let open_race = || {
        MidletRuntime::new(
            include_bytes!("../fixtures/canvas-service-race.jar"),
            b"CanvasServiceRace",
            Surface::new(3, 2, 0xff00_0000).unwrap(),
        )
        .unwrap()
    };
    let count =
        |vm: &MidletRuntime, field: &[u8]| vm.session().scheduler().static_field(field, b"I");
    let pending = || {
        let mut vm = open_race();
        vm.run(1_000).unwrap();
        vm.request_start().unwrap();
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        vm.drive(10, 1_000).unwrap();
        input(&mut vm, KeyInput::Pressed(55));
        assert_eq!(vm.run(3_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(count(&vm, b"paintsStarted"), Some(Value::Int(2)));
        assert!(vm.session().is_painting());

        assert_eq!(vm.drive(1, 3_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(
            count(&vm, b"paintsCompletedAtServiceReturn"),
            Some(Value::Int(0))
        );
        assert_eq!(
            vm.session().presented_surface().unwrap().pixels()[0],
            0xff34_5678
        );
        vm
    };
    let mut vm = pending();
    let mut restored = pending();
    vm.drive(9, 3_000).unwrap();
    restored.drive(9, 3_000).unwrap();
    assert_eq!(count(&vm, b"paintsStarted"), Some(Value::Int(2)));
    assert_eq!(
        count(&vm, b"paintsCompletedAtServiceReturn"),
        Some(Value::Int(2))
    );
    assert!(!vm.session().is_painting());
    assert!(!restored.session().is_painting());
    assert_eq!(restored.session().surface(), vm.session().surface());
    assert_eq!(count(&restored, b"paintsStarted"), Some(Value::Int(2)));
    assert_eq!(
        count(&restored, b"paintsCompletedAtServiceReturn"),
        Some(Value::Int(2))
    );
}

#[test]
fn service_repaints_returns_immediately_when_no_repaint_is_pending() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();
    input(&mut vm, KeyInput::Pressed(54));

    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"paintCount"), 1);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 1);
    assert_eq!(field(&vm, b"log"), 1_234);
}

#[test]
fn continuously_dirty_paint_and_pending_keys_both_make_progress() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneBase.class" {
            let repaint = repaint_region_reference(bytes);
            let class = parse_class(bytes).unwrap();
            let paint = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"paint"))
                .unwrap()
                .code
                .as_ref()
                .unwrap();
            let code = paint.instructions;
            let end = code.len() - 7;
            assert_eq!(&code[end..end + 4], &[0x2b, 0x04, 0x03, 0xb6]);
            let mut instructions = code[..end].to_vec();
            instructions.extend_from_slice(&[
                0x2a,
                0x03,
                0x03,
                0x04,
                0x04,
                0xb6,
                (repaint >> 8) as u8,
                repaint as u8,
                0xb1,
            ]);
            replace_code(bytes, b"paint", &instructions, paint.max_stack);
        }
        None
    });
    let mut vm = from_jar(&jar);
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    for code in [7, 8, 9] {
        input(&mut vm, KeyInput::Pressed(code));
    }
    for (code, paints) in [(7, 2), (8, 3), (9, 4)] {
        let mut stop = vm.drive(10, 1).unwrap();
        for _ in 0..1_000 {
            if stop != SchedulerRunStop::BudgetExhausted {
                break;
            }
            stop = vm.run(1).unwrap();
        }
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        assert_eq!(field(&vm, b"keyValue"), code);
        assert_eq!(field(&vm, b"paintCount"), paints);
    }
}

#[test]
fn constructor_selection_waits_for_ams_start() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneMidlet.class" {
            let class = parse_class(bytes).unwrap();
            let start = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"startApp"))
                .unwrap()
                .code
                .as_ref()
                .unwrap();
            let stack = start.max_stack;
            let mut constructor = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"<init>"))
                .unwrap()
                .code
                .as_ref()
                .unwrap()
                .instructions[..4]
                .to_vec();
            constructor.extend_from_slice(start.instructions);
            replace_code(bytes, b"<init>", &constructor, stack);
            replace_code(bytes, b"startApp", &[0xb1], 0);
        }
        None
    });
    let mut vm = from_jar(&jar);
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"initialWidth"), 3);
    assert_eq!(field(&vm, b"initialHeight"), 2);
    assert_eq!(field(&vm, b"log"), 0);
    assert!(!vm.session().scheduler().canvas_is_shown(scene(&vm)));
    let mut restored = vm;
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&restored, b"log"), 0);
    restored.request_start().unwrap();
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&restored, b"log"), 123);
}

#[test]
fn host_background_denial_overrides_guest_foreground_requests() {
    let mut target = {
        let mut vm = started();
        vm.pause();
        vm.set_foreground(false).unwrap();
        vm
    };
    target.resume();
    assert_eq!(target.drive(10, 1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&target, b"log"), 1236);
    assert!(!target.session().scheduler().canvas_is_shown(scene(&target)));
    target.request_pause().unwrap();
    target.run(1_000).unwrap();
    target.request_start().unwrap(); // startApp requests the non-null Canvas again.
    target.run(1_000).unwrap();
    assert_eq!(field(&target, b"paintCount"), 1);
    assert!(!target.session().scheduler().canvas_is_shown(scene(&target)));
    target.set_foreground(true).unwrap();
    assert_eq!(target.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&target, b"paintCount"), 2);
}

struct Ids {
    seed: u8,
    calls: usize,
}
impl kilox::execution::HostIdentityProvider for Ids {
    fn reserve_owner(
        &mut self,
    ) -> Result<kilox::execution::HostIdentity, kilox::execution::HostIdentityError> {
        self.calls += 1;
        Ok(kilox::execution::HostIdentity::new([self.seed; 16]))
    }
    fn reserve_activation(
        &mut self,
        _: kilox::execution::HostIdentity,
    ) -> Result<kilox::execution::HostIdentity, kilox::execution::HostIdentityError> {
        self.calls += 1;
        Ok(kilox::execution::HostIdentity::new(
            [self.seed.wrapping_add(self.calls as u8); 16],
        ))
    }
}

#[test]
fn host_suspended_paint_serializes_input_and_validates_ui_before_reserving_host_authority() {
    use kilox::{
        execution::{CallbackArgument, SchedulerActivationError},
        session::HeadlessSession,
    };
    // Retarget the original private probe, preserving its (I)I stack shape.
    let jar = changed_jar(|name, bytes| {
        if matches!(
            name,
            "CanvasSceneBase.class" | "org/j2mevm/probe/SessionClock.class"
        ) {
            rename_utf8(
                bytes,
                b"org/j2mevm/probe/SessionClock",
                b"org/j2mevm/probe/SessionHost",
            );
            rename_utf8(bytes, b"delayNanos", b"echo");
        }
        (name == "org/j2mevm/probe/SessionClock.class")
            .then(|| "org/j2mevm/probe/SessionHost.class".to_owned())
    });
    let open = || {
        HeadlessSession::new_for_midlet(&jar, b"CanvasSceneMidlet", Surface::new(3, 2, 0).unwrap())
            .unwrap()
    };
    let suspended = |seed| {
        let mut source = open();
        assert!(source.surface_mut().is_none());
        assert_eq!(source.surface().pixels(), &[0xff00_0000; 6]);
        source.run(1_000);
        source.set_foreground(true).unwrap();
        source.bind_host(&mut Ids { seed, calls: 0 }).unwrap();
        let midlet = source.scheduler().launch_receiver().unwrap();
        source
            .activate_typed_callback(0, midlet, b"startApp", CallbackArgument::None)
            .unwrap();
        assert_eq!(source.run(1_000), SchedulerRunStop::Quiescent);
        source
            .enqueue_input(TimedInput {
                at_nanos: 0,
                key: KeyInput::Pressed(49),
            })
            .unwrap();
        source
    };
    let mut source = suspended(10);
    let canvas = source.scheduler().current_canvas().unwrap();
    assert_eq!(
        source.activate_callback(0, canvas, b"keyPressed", Some(49)),
        Err(SchedulerActivationError::InvalidContext)
    );
    assert_eq!(
        source.spawn_callback(canvas, b"keyPressed", Some(49)),
        Err(SchedulerActivationError::InvalidContext)
    );
    let old_token = source
        .scheduler()
        .pending_host_requests()
        .next()
        .unwrap()
        .1
        .token;
    let mut target = {
        let mut vm = suspended(50);
        vm.pause();
        vm
    };
    let fresh_canvas = target.scheduler().current_canvas().unwrap();
    assert_eq!(fresh_canvas.logical_id(), canvas.logical_id());
    assert_ne!(fresh_canvas, canvas);
    let canvas = fresh_canvas;
    target.resume();
    assert!(target.complete_host_request(old_token, 10).is_err());
    assert_eq!(target.run(1_000), SchedulerRunStop::Quiescent);
    assert_eq!(
        target.scheduler().instance_field(canvas, b"log", b"I"),
        Some(Value::Int(123))
    );
    for session in [&mut source, &mut target] {
        for _ in 0..2 {
            let token = session
                .scheduler()
                .pending_host_requests()
                .next()
                .unwrap()
                .1
                .token;
            session.complete_host_request(token, 10).unwrap();
            session.run(1_000);
        }
    }
    assert_eq!(
        target
            .scheduler()
            .instance_field(canvas, b"paintCount", b"I"),
        Some(Value::Int(2))
    );
}

#[test]
fn repeated_paint_collects_unreachable_graphics_without_recycling_retained_ids() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();
    let first = reference(&vm, b"firstGraphics");
    for _ in 0..512 {
        input(&mut vm, KeyInput::Pressed(49));
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        vm.drive(10, 1_000).unwrap();
        assert!(vm.session().scheduler().object_count() <= 64);
    }
    assert_eq!(reference(&vm, b"firstGraphics"), first);
    let latest = reference(&vm, b"retained");
    assert!(latest.logical_id() > 512);
    assert_ne!(latest, first);
    input(&mut vm, KeyInput::Pressed(51));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
}

fn process_phase(phase: &str) -> MidletRuntime {
    let mut vm = started();
    match phase {
        "timer" => {}
        "clipped" => {
            vm.drive(10, 1_000).unwrap();
            input(&mut vm, KeyInput::Pressed(49));
            assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        }
        "collected" => {
            vm.drive(10, 1_000).unwrap();
            for index in 0..128 {
                input(&mut vm, KeyInput::Pressed(49));
                assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
                if index < 127 {
                    vm.drive(10, 1_000).unwrap();
                }
            }
        }
        "foreground" => {
            vm.drive(10, 1_000).unwrap();
            input(&mut vm, KeyInput::Pressed(50));
            vm.run(1_000).unwrap();
            vm.set_foreground(true).unwrap();
            assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        }
        "service" => {
            input(&mut vm, KeyInput::Pressed(53));
            assert_eq!(vm.drive(10, 1_000).unwrap(), SchedulerRunStop::Quiescent);
            assert_eq!(field(&vm, b"log"), 12_343);
            assert_eq!(field(&vm, b"paintCount"), 2);
            assert_eq!(field(&vm, b"serviceInPaint"), 2);
            assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);
        }
        _ => panic!("unknown phase"),
    }
    vm
}

fn finish_phase(vm: &mut MidletRuntime, phase: &str) {
    let mut stop = vm.drive(10, 1_000).unwrap();
    if phase == "service" {
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        stop = vm.drive(10, 1_000).unwrap();
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        stop = vm.drive(10, 1_000).unwrap();
    }
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert_eq!(field(vm, b"marker"), 42);
    assert_eq!(
        field(vm, b"paintCount"),
        if phase == "timer" {
            1
        } else if phase == "collected" {
            129
        } else if phase == "service" {
            4
        } else {
            2
        }
    );
    let expected_pixels = if phase == "service" {
        &[
            0xff34_5678,
            0xff34_5678,
            0xff34_5678,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
        ][..]
    } else {
        &[
            0xff34_5678,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
        ][..]
    };
    assert_eq!(vm.session().surface().pixels(), expected_pixels);
    if phase == "service" {
        assert_eq!(field(vm, b"log"), 1_234_333);
        assert_eq!(field(vm, b"serviceReturnPaintCount"), 2);
        assert_eq!(field(vm, b"serviceInPaint"), 3);
    }
}

#[test]
fn canvas_continuations_preserve_callbacks_fields_and_pixels() {
    for phase in ["timer", "clipped", "foreground", "collected", "service"] {
        finish_phase(&mut process_phase(phase), phase);
    }
}
