// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{DisplayList, DisplayListKind, SchedulerActivationError, SchedulerRunStop, Value},
    session::{KeyInput, MidletError, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_MIDP_LIST_TRANSFER";

fn suite() -> &'static [u8] {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: List Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: List, , menus.MenuMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "menus/MenuMidlet.class",
                include_bytes!("fixtures/compiled/MenuMidlet.class"),
            ),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        suite(),
        None,
        1,
        Surface::new(128, 72, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn idle(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4096).unwrap(), SchedulerRunStop::Complete);
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing integer field");
    };
    value
}

fn list(vm: &MidletRuntime) -> DisplayList<'_> {
    vm.session().scheduler().visible_list().unwrap()
}

fn key(vm: &mut MidletRuntime, key: i32) {
    vm.enqueue_input(TimedInput {
        at_nanos: vm.session().timeline().now_nanos(),
        key: KeyInput::Pressed(key),
    })
    .unwrap();
}

fn finish(vm: &mut MidletRuntime) {
    let default_select = list(vm).select_command.unwrap();
    assert_eq!(list(vm).focus, Some(1));
    assert_eq!(field(vm, b"defaultHits"), 0);
    idle(vm);
    assert_eq!(field(vm, b"defaultHits"), 1);
    assert_eq!(field(vm, b"selectedIndex"), 1);
    assert_eq!(field(vm, b"selectedWhileHandling"), 1);
    assert_ne!(list(vm).select_command, Some(default_select));
    assert!(vm.session().scheduler().visible_commands().any(|command| {
        command.handle == list(vm).select_command.unwrap()
            && String::from_utf16_lossy(command.short_label) == "Open"
    }));

    key(vm, -1);
    key(vm, -5);
    idle(vm);
    assert_eq!(field(vm, b"customHits"), 1);
    assert_eq!(field(vm, b"selectedIndex"), 0);
    let display = list(vm).handle;
    assert_eq!(list(vm).focus, None);
    assert!(list(vm).select_command.is_none());
    assert_eq!(
        vm.activate_command(display, default_select),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    );
    key(vm, 53);
    idle(vm);
    assert_eq!(field(vm, b"defaultHits"), 1);

    let settings = vm
        .session()
        .scheduler()
        .visible_commands()
        .find(|command| String::from_utf16_lossy(command.short_label) == "Settings")
        .unwrap()
        .handle;
    vm.activate_command(display, settings).unwrap();
    idle(vm);
    let options = list(vm);
    assert_eq!(options.kind, DisplayListKind::Multiple);
    assert!(options.select_command.is_none());
    let handle = options.handle;
    let selected = |vm: &MidletRuntime| {
        list(vm)
            .elements()
            .map(|element| element.selected)
            .collect::<Vec<_>>()
    };
    assert_eq!(selected(vm), [true, false]);
    vm.select_list_element(handle, 0).unwrap();
    key(vm, 56);
    key(vm, 53);
    idle(vm);
    assert_eq!(list(vm).focus, Some(1));
    assert_eq!(selected(vm), [false, true]);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn list_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

fn with_queued_list_selection() -> MidletRuntime {
    let mut vm = runtime();
    idle(&mut vm);
    vm.request_start().unwrap();
    idle(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(field(&vm, b"initialChecks"), 3);
    let menu = list(&vm);
    assert_eq!(menu.kind, DisplayListKind::Implicit);
    assert_eq!(String::from_utf16_lossy(menu.title.unwrap()), "Main menu");
    assert_eq!(menu.focus, Some(0));
    let icon = menu.elements().nth(1).unwrap().image.unwrap();
    assert_eq!(icon.pixels(), &[0xff33_66cc; 4]);
    assert!(vm.session().surface().pixels().contains(&0xff33_66cc));
    let handle = menu.handle;
    vm.select_list_element(handle, 1).unwrap();
    assert_eq!(
        vm.select_list_element(handle, 1),
        Err(MidletError::Activation(
            SchedulerActivationError::ContextStillActive
        ))
    );
    vm
}

#[test]
fn list_selection_delivers_the_queued_command() {
    let mut vm = with_queued_list_selection();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn list_selection_and_queued_command_resume_in_a_new_process() {
    let mut vm = with_queued_list_selection();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-list-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("expected");
    fs::write(&path, image).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "list_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
