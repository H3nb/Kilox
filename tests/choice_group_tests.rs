// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    execution::{ChoiceGroupKind as Kind, DisplayChoiceGroup, SchedulerActivationError, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("fixtures/lcdui-choice-group-48_0.jar"),
        None,
        1,
        Surface::new(128, 244, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
}

fn group<'a>(vm: &'a MidletRuntime, kind: Kind) -> DisplayChoiceGroup<'a> {
    vm.session()
        .scheduler()
        .visible_choice_groups()
        .find(|group| group.kind == kind)
        .expect("visible ChoiceGroup")
}

fn selected(vm: &MidletRuntime, kind: Kind) -> Vec<usize> {
    group(vm, kind)
        .elements()
        .enumerate()
        .filter_map(|(index, element)| element.selected.then_some(index))
        .collect()
}

fn assert_image_snapshot(vm: &MidletRuntime) {
    let group = group(vm, Kind::Exclusive);
    let red = group.elements().next().unwrap();
    assert_eq!(String::from_utf16(red.text).unwrap(), "Red");
    let snapshot = red.image.expect("Red's captured image");
    assert_eq!(snapshot.dimensions(), (2, 2));
    assert_eq!(snapshot.pixels(), &[0xffff_00ff; 4]);
    assert!(vm.session().surface().pixels().contains(&0xffff_00ff));
    let scheduler = vm.session().scheduler();
    let source = scheduler
        .instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"mutableChoiceImage",
            b"Ljavax/microedition/lcdui/Image;",
        )
        .unwrap();
    assert_eq!(
        scheduler.image(source).unwrap().surface().pixels()[0],
        0xffff_0000
    );
}

fn start(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(int_field(vm, b"diagnostic"), Some(Value::Int(42)));
    assert_eq!(int_field(vm, b"itemChanges"), Some(Value::Int(0)));
    assert_eq!(selected(vm, Kind::Exclusive), [0]);
    assert!(selected(vm, Kind::Multiple).is_empty());
    assert_eq!(selected(vm, Kind::Popup), [0]);
    assert_image_snapshot(vm);
}

fn finish_first_selection(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    assert_eq!(selected(vm, Kind::Exclusive), [1]);
    assert_eq!(int_field(vm, b"itemChanges"), Some(Value::Int(1)));
    assert_eq!(int_field(vm, b"callbackStage"), Some(Value::Int(2)));
    assert_eq!(int_field(vm, b"observedIndex"), Some(Value::Int(1)));
    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"lastChanged",
            b"Ljavax/microedition/lcdui/Item;"
        ),
        Some(group(vm, Kind::Exclusive).handle)
    );
    assert_image_snapshot(vm);
}

#[test]
fn user_choice_changes_share_the_foreground_item_lane() {
    use SchedulerActivationError as Error;
    let mut vm = runtime();
    start(&mut vm);
    let exclusive = group(&vm, Kind::Exclusive).handle;
    let multiple = group(&vm, Kind::Multiple).handle;
    let popup = group(&vm, Kind::Popup).handle;
    assert!(!vm.select_choice(exclusive, 0, true).unwrap());
    assert!(!vm.select_choice(exclusive, 0, false).unwrap());
    assert_eq!(
        vm.select_choice(exclusive, 3, true),
        Err(MidletError::Activation(Error::InvalidArgument))
    );
    vm.set_foreground(false).unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(
        vm.select_choice(exclusive, 1, true),
        Err(MidletError::Activation(Error::InvalidContext))
    );
    vm.set_foreground(true).unwrap();
    vm.run(8_000).unwrap();
    let before = vm.session().surface().clone();
    assert!(vm.select_choice(exclusive, 1, true).unwrap());
    assert_eq!(
        vm.select_choice(multiple, 0, true),
        Err(MidletError::Activation(Error::ContextStillActive))
    );
    finish_first_selection(&mut vm);
    assert_ne!(*vm.session().surface(), before);

    for (index, checked) in [(0, true), (1, true), (0, false)] {
        assert!(vm.select_choice(multiple, index, checked).unwrap());
        vm.run(8_000).unwrap();
    }
    assert_eq!(selected(&vm, Kind::Multiple), [1]);
    assert!(vm.select_choice(popup, 1, true).unwrap());
    vm.run(8_000).unwrap();
    assert_eq!(selected(&vm, Kind::Popup), [1]);
    assert_eq!(int_field(&vm, b"observedIndex"), Some(Value::Int(1)));
    assert_eq!(int_field(&vm, b"itemChanges"), Some(Value::Int(5)));
}

#[test]
fn choice_group_finishes_the_queued_callback() {
    let mut vm = runtime();
    start(&mut vm);
    let exclusive = group(&vm, Kind::Exclusive).handle;
    assert!(vm.select_choice(exclusive, 1, true).unwrap());
    for _ in 0..100 {
        vm.step().unwrap();
        if int_field(&vm, b"callbackStage") == Some(Value::Int(1)) {
            break;
        }
    }
    assert_eq!(int_field(&vm, b"callbackStage"), Some(Value::Int(1)));
    finish_first_selection(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn choice_group_process_worker() {
    let Ok(mode) = std::env::var("KILOX_CHOICE_GROUP_CHECKPOINT_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("KILOX_CHOICE_GROUP_CHECKPOINT_PATH").unwrap());
    let mut vm = runtime();
    match mode.as_str() {
        "produce" => {
            start(&mut vm);
            let exclusive = group(&vm, Kind::Exclusive).handle;
            assert!(vm.select_choice(exclusive, 1, true).unwrap());
            fs::write(path.join("queued"), vm.checkpoint().unwrap()).unwrap();
            for _ in 0..100 {
                vm.step().unwrap();
                if int_field(&vm, b"callbackStage") == Some(Value::Int(1)) {
                    break;
                }
            }
            assert_eq!(int_field(&vm, b"callbackStage"), Some(Value::Int(1)));
            fs::write(path.join("running"), vm.checkpoint().unwrap()).unwrap();
            finish_first_selection(&mut vm);
            fs::write(path.join("expected"), vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            let expected = fs::read(path.join("expected")).unwrap();
            for stage in ["queued", "running"] {
                let image = fs::read(path.join(stage)).unwrap();
                vm.restore_checkpoint(&image).unwrap();
                assert_eq!(vm.checkpoint().unwrap(), image);
                finish_first_selection(&mut vm);
                assert_eq!(vm.checkpoint().unwrap(), expected);
            }
        }
        _ => panic!("unknown ChoiceGroup worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn choices_and_their_in_flight_callback_resume_in_a_separate_process() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-choice-group-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).unwrap();
    for mode in ["produce", "restore"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "choice_group_process_worker", "--nocapture"])
            .env("KILOX_CHOICE_GROUP_CHECKPOINT_MODE", mode)
            .env("KILOX_CHOICE_GROUP_CHECKPOINT_PATH", &path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    for stage in ["queued", "running", "expected"] {
        fs::remove_file(path.join(stage)).unwrap();
    }
    fs::remove_dir(path).unwrap();
}
