// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    execution::{HostObjectHandle, SchedulerActivationError, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("fixtures/lcdui-text-field-48_0.jar"),
        b"TextFieldStateMidlet",
        Surface::new(128, 155, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn start(vm: &mut MidletRuntime) {
    vm.run(4_000).unwrap();
    vm.request_start().unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(vm, b"initialDiagnostic"), Some(Value::Int(42)));
    assert_eq!(
        int_field(vm, b"programmaticDiagnostic"),
        Some(Value::Int(42))
    );
    assert_eq!(int_field(vm, b"itemStateChangedCalls"), Some(Value::Int(0)));
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
}

fn object_field(vm: &MidletRuntime, name: &[u8], descriptor: &[u8]) -> Option<HostObjectHandle> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_object_field(scheduler.launch_receiver().unwrap(), name, descriptor)
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn visible(vm: &MidletRuntime, name: &str, text: &str) -> HostObjectHandle {
    let name = units(name);
    let field = vm
        .session()
        .scheduler()
        .visible_text_fields()
        .find(|field| field.label == Some(&name))
        .expect("visible TextField");
    assert_eq!(field.text, Some(units(text).as_slice()));
    field.handle
}

#[test]
fn text_edits_are_committed_only_on_a_foreground_field() {
    use SchedulerActivationError as Error;
    let mut vm = runtime();
    start(&mut vm);
    let any = visible(&vm, "Any", "ready");
    assert_eq!(
        Some(any),
        object_field(&vm, b"anyField", b"Ljavax/microedition/lcdui/TextField;")
    );
    let number = visible(&vm, "Digits", "42");
    let locked_label = units("Locked");
    let locked = vm
        .session()
        .scheduler()
        .visible_text_fields()
        .find(|field| field.label == Some(locked_label.as_slice()))
        .expect("locked password field");
    assert_eq!(locked.text, None);
    assert_eq!(
        vm.edit_text_field(locked.handle, &units("change")),
        Err(MidletError::Activation(Error::InvalidArgument))
    );
    let initial_pixels = vm.session().surface().clone();
    assert!(!vm.edit_text_field(any, &units("ready")).unwrap());
    assert_eq!(
        vm.edit_text_field(number, &units("no")),
        Err(MidletError::Activation(Error::InvalidArgument))
    );
    assert_eq!(
        vm.edit_text_field(any, &units("too long")),
        Err(MidletError::Activation(Error::InvalidArgument))
    );
    let mut other = runtime();
    start(&mut other);
    assert_eq!(
        other.edit_text_field(any, &units("other")),
        Err(MidletError::Activation(Error::InvalidReceiver))
    );
    vm.set_foreground(false).unwrap();
    assert_eq!(
        vm.edit_text_field(any, &units("edit")),
        Err(MidletError::Activation(Error::InvalidContext))
    );
    vm.run(4_000).unwrap();
    assert!(vm
        .session()
        .scheduler()
        .visible_text_fields()
        .next()
        .is_none());
    vm.set_foreground(true).unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(visible(&vm, "Any", "ready"), any);
    assert_eq!(*vm.session().surface(), initial_pixels);
    assert_eq!(
        int_field(&vm, b"itemStateChangedCalls"),
        Some(Value::Int(0))
    );

    assert!(vm.edit_text_field(any, &units("edit")).unwrap());
    assert_eq!(
        vm.edit_text_field(number, &units("43")),
        Err(MidletError::Activation(Error::ContextStillActive))
    );
    vm.run(4_000).unwrap();
    assert_eq!(visible(&vm, "Any", "edit"), any);
    assert_eq!(visible(&vm, "Digits", "42"), number);
    assert_eq!(
        int_field(&vm, b"itemStateChangedCalls"),
        Some(Value::Int(1))
    );
    assert_eq!(int_field(&vm, b"callbackDiagnostic"), Some(Value::Int(42)));
    assert_eq!(
        object_field(&vm, b"lastChangedItem", b"Ljavax/microedition/lcdui/Item;"),
        Some(any)
    );
    assert_ne!(*vm.session().surface(), initial_pixels);

    assert!(vm.edit_text_field(number, &units("43")).unwrap());
    vm.run(4_000).unwrap();
    assert_eq!(
        int_field(&vm, b"itemStateChangedCalls"),
        Some(Value::Int(2))
    );
    assert_eq!(
        object_field(&vm, b"lastChangedItem", b"Ljavax/microedition/lcdui/Item;"),
        Some(number)
    );
}

fn finish_delivery(vm: &mut MidletRuntime) {
    let any = visible(vm, "Any", "edit");
    vm.run(4_000).unwrap();
    assert_eq!(int_field(vm, b"itemStateChangedCalls"), Some(Value::Int(1)));
    assert_eq!(int_field(vm, b"callbackDiagnostic"), Some(Value::Int(42)));
    assert_eq!(
        object_field(vm, b"lastChangedItem", b"Ljavax/microedition/lcdui/Item;"),
        Some(any)
    );
}

#[test]
fn text_edit_delivery_completes_exactly_once() {
    let mut vm = runtime();
    start(&mut vm);
    let any = visible(&vm, "Any", "ready");
    assert!(vm.edit_text_field(any, &units("edit")).unwrap());
    for _ in 0..100 {
        vm.step().unwrap();
        if int_field(&vm, b"callbackStage") == Some(Value::Int(1)) {
            break;
        }
    }
    assert_eq!(
        int_field(&vm, b"itemStateChangedCalls"),
        Some(Value::Int(1))
    );
    assert_eq!(
        object_field(&vm, b"lastChangedItem", b"Ljavax/microedition/lcdui/Item;"),
        None
    );
    finish_delivery(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn text_field_process_worker() {
    let Ok(mode) = std::env::var("KILOX_TEXT_FIELD_CHECKPOINT_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("KILOX_TEXT_FIELD_CHECKPOINT_PATH").unwrap());
    let mut vm = runtime();
    match mode.as_str() {
        "produce" => {
            start(&mut vm);
            let any = visible(&vm, "Any", "ready");
            assert!(vm.edit_text_field(any, &units("edit")).unwrap());
            fs::write(path.join("queued"), vm.checkpoint().unwrap()).unwrap();
            for _ in 0..100 {
                vm.step().unwrap();
                if int_field(&vm, b"callbackStage") == Some(Value::Int(1)) {
                    break;
                }
            }
            assert_eq!(
                int_field(&vm, b"itemStateChangedCalls"),
                Some(Value::Int(1))
            );
            assert_eq!(
                object_field(&vm, b"lastChangedItem", b"Ljavax/microedition/lcdui/Item;"),
                None
            );
            fs::write(path.join("executing"), vm.checkpoint().unwrap()).unwrap();
            finish_delivery(&mut vm);
            fs::write(path.join("completed"), vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            let completed = fs::read(path.join("completed")).unwrap();
            for stage in ["queued", "executing"] {
                let image = fs::read(path.join(stage)).unwrap();
                vm.restore_checkpoint(&image).unwrap();
                assert_eq!(vm.checkpoint().unwrap(), image);
                finish_delivery(&mut vm);
                assert_eq!(vm.checkpoint().unwrap(), completed);
            }
        }
        _ => panic!("unknown TextField worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn text_edit_delivery_resumes_exactly_once_in_a_separate_process() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-text-field-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).unwrap();
    for mode in ["produce", "restore"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "text_field_process_worker", "--nocapture"])
            .env("KILOX_TEXT_FIELD_CHECKPOINT_MODE", mode)
            .env("KILOX_TEXT_FIELD_CHECKPOINT_PATH", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
    for stage in ["queued", "executing", "completed"] {
        fs::remove_file(path.join(stage)).unwrap();
    }
    fs::remove_dir(path).unwrap();
}
