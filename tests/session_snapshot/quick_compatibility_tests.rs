// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{DeviceProfile, MidletRuntime},
    surface::Surface,
};
use kilox_host::{
    HttpPermission, HttpRequest, HttpResponse, HttpTransport, HttpTransportError, KeyInput,
    TimedInput,
};

const JAR: &[u8] = include_bytes!("../fixtures/quick-compatibility.jar");

struct Transport(HttpPermission);

impl HttpTransport for Transport {
    fn permission(&self) -> HttpPermission {
        self.0
    }

    fn perform(&mut self, _: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        panic!("checking permission must not perform a request");
    }
}

fn boot(
    permission: Option<HttpPermission>,
    profile: DeviceProfile,
    repeats: bool,
) -> MidletRuntime {
    let mut vm =
        MidletRuntime::new_from_package(JAR, None, 1, Surface::new(48, 48, 0).unwrap()).unwrap();
    vm.set_device_profile(profile);
    vm.set_key_repeat_supported(repeats);
    if let Some(permission) = permission {
        vm.set_http_transport(Transport(permission));
    }
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let stop = vm.run(65_536).unwrap();
    assert!(
        matches!(
            stop,
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent
        ),
        "{stop:?}"
    );
    vm
}

fn value(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(b"QuickCompatibilityMidlet", field, b"I")
    {
        Some(Value::Int(value)) => value,
        other => panic!("fixture field {field:?}: {other:?}"),
    }
}

#[test]
fn strings_and_character_streams_share_legacy_codecs_and_vendor_shims_boot() {
    let vm = boot(None, DeviceProfile::Generic, true);
    for field in [
        b"windows1252".as_slice(),
        b"windows1251",
        b"shiftJis",
        b"gbk",
        b"malformed",
        b"vendor",
    ] {
        assert_eq!(value(&vm, field), 1, "{}", String::from_utf8_lossy(field));
    }
}

#[test]
fn permission_query_reports_policy_and_denies_undefined_permissions() {
    for (permission, expected) in [
        (None, 0),
        (Some(HttpPermission::Denied), 0),
        (Some(HttpPermission::Allowed), 1),
        (Some(HttpPermission::Unknown), -1),
    ] {
        let vm = boot(permission, DeviceProfile::Generic, true);
        assert_eq!(value(&vm, b"permission"), expected);
        assert_eq!(value(&vm, b"unsupported"), 0);
        assert_eq!(value(&vm, b"nullPermission"), 0);
    }
}

#[test]
fn canvas_repeats_preserve_order_and_profiles_report_input_capabilities() {
    let keypad = boot(None, DeviceProfile::NokiaS40, false);
    assert_eq!(value(&keypad, b"pointer"), 0);
    assert_eq!(value(&keypad, b"repeats"), 0);

    let mut touch = boot(None, DeviceProfile::NokiaTouch, true);
    assert_eq!(value(&touch, b"pointer"), 1);
    assert_eq!(value(&touch, b"repeats"), 1);
    let at_nanos = touch.session().timeline().now_nanos();
    for key in [
        KeyInput::Pressed(53),
        KeyInput::Repeated(53),
        KeyInput::Repeated(53),
        KeyInput::Released(53),
    ] {
        touch.enqueue_input(TimedInput { at_nanos, key }).unwrap();
    }
    touch.drive(16_666_667, 10_000).unwrap();
    assert_eq!(value(&touch, b"eventOrder"), 1223);
}
