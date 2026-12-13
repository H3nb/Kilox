// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{SchedulerStep, Value},
    session::{KeyInput, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("../fixtures/lcdui-form-48_0.jar"),
        b"FormLifecycleMidlet",
        Surface::new(120, 37, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
}

fn start(vm: &mut MidletRuntime) {
    vm.request_start().unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
}

fn start_until_append_has_run(vm: &mut MidletRuntime) {
    vm.request_start().unwrap();
    for _ in 0..1_000 {
        let SchedulerStep::Advanced { thread_id, .. } = vm.step().unwrap() else {
            continue;
        };
        let scheduler = vm.session().scheduler();
        let Some(frames) = scheduler.thread_frames(thread_id) else {
            continue;
        };
        let Some(depth) = frames.len().checked_sub(1) else {
            continue;
        };
        if scheduler.thread_frame_method_signature(thread_id, depth)
            == Some((
                b"append".as_slice(),
                b"(Ljavax/microedition/lcdui/Item;)I".as_slice(),
            ))
            && scheduler
                .thread_frame_operand_stack(thread_id, depth)
                .as_deref()
                == Some([Value::Int(1)].as_slice())
        {
            return;
        }
    }
    panic!("guest did not reach the completed append before returning");
}

fn scroll(vm: &mut MidletRuntime, key: i32) {
    let at_nanos = vm.session().timeline().now_nanos();
    for key in [KeyInput::Pressed(key), KeyInput::Released(key)] {
        vm.enqueue_input(TimedInput { at_nanos, key }).unwrap();
    }
    vm.run(4_000).unwrap();
}

fn continue_from_scroll(vm: &mut MidletRuntime) {
    let scheduler = vm.session().scheduler();
    let current = scheduler.current_displayable().expect("visible Form");
    assert_eq!(
        scheduler.object_class_name(current),
        Some(b"FormProbeScreen".as_slice())
    );
    assert_eq!(
        scheduler.instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"form",
            b"Ljavax/microedition/lcdui/Form;",
        ),
        Some(current)
    );
    assert!(scheduler.current_canvas().is_none());
    assert_eq!(field(vm, b"initialDiagnostic"), Some(Value::Int(42)));
    let scrolled = vm.session().surface().clone();
    scroll(vm, -1);
    let top = vm.session().surface().clone();
    assert_ne!(top, scrolled);
    scroll(vm, -2);
    assert_eq!(*vm.session().surface(), scrolled);
    scroll(vm, -1);
    assert_eq!(*vm.session().surface(), top);

    vm.request_pause().unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(vm, b"pauseDiagnostic"), Some(Value::Int(42)));
    let paused = vm.session().surface().clone();
    assert_ne!(paused, top);
    start(vm);
    assert_eq!(field(vm, b"resumeDiagnostic"), Some(Value::Int(42)));
    assert_ne!(*vm.session().surface(), paused);
}

#[test]
fn form_pixels_and_item_ownership_follow_scroll_and_launch() {
    let mut vm = runtime();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    start_until_append_has_run(&mut vm);
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    let initial = vm.session().surface().clone();
    assert!(initial.pixels().contains(&0xffff_ffff));
    assert!(initial.pixels().iter().any(|pixel| *pixel != 0xffff_ffff));
    scroll(&mut vm, -2);
    assert_ne!(*vm.session().surface(), initial);
    assert_eq!(field(&vm, b"initialDiagnostic"), Some(Value::Int(42)));
    continue_from_scroll(&mut vm);
}

#[test]
fn display_border_style_set_current_item_size_changed_and_shared_rms() {
    use std::io::Write;
    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: DisplayApiGap\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: DisplayApiGap, , DisplayApiGapMidlet\n\n";
    let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
    for (name, bytes) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "DisplayApiGapMidlet.class",
            include_bytes!("../fixtures/compiled/DisplayApiGapMidlet.class").as_slice(),
        ),
        (
            "DisplayApiGapMidlet$SizingForm.class",
            include_bytes!("../fixtures/compiled/DisplayApiGapMidlet$SizingForm.class").as_slice(),
        ),
    ] {
        let (entry, config) = zip.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = zip.finish().unwrap();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(120, 160, 0xff00_0000).unwrap(),
    )
    .expect("prepare DisplayApiGapMidlet");
    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().static_field(b"results", b"I"),
        Some(Value::Int(0x7F))
    );
    let current = vm
        .session()
        .scheduler()
        .current_displayable()
        .expect("setCurrentItem should show owning Form");
    assert_eq!(
        vm.session().scheduler().object_class_name(current),
        Some(b"DisplayApiGapMidlet$SizingForm".as_slice())
    );
}
