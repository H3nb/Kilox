// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{CallbackEntry, HeadlessSession},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/named-image.jar");
const CLASS: &[u8] = b"imageprobe/NamedImageProof";

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        JAR,
        CLASS,
        &[CallbackEntry {
            receiver_class: CLASS,
            name: b"probe",
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn static_int(session: &HeadlessSession, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = session.scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

#[test]
fn named_image_loads_suite_resources_and_reports_io_failures() {
    let mut source = session();
    assert_eq!(source.run(200), SchedulerRunStop::Complete);
    let receiver = source.scheduler().launch_receiver().unwrap();
    source
        .activate_callback(0, receiver, b"probe", None)
        .unwrap();
    assert_eq!(source.run(500), SchedulerRunStop::Complete);
    for field in [
        b"relative".as_slice(),
        b"absolute",
        b"missing",
        b"malformed",
        b"nullName",
    ] {
        assert_eq!(static_int(&source, field), 42, "fixture field {field:?}");
    }

    let image = source
        .scheduler()
        .static_object_field(b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    assert_eq!(
        source.scheduler().image(image).unwrap().surface().pixels(),
        &[0xff000000, 0xff123456, 0xffffffff]
    );

    #[cfg(feature = "legacy-checkpoint")]
    {
        let checkpoint = source.checkpoint().unwrap();
        let mut restored = session();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
    }
    let restored = source;
    let restored_image = restored
        .scheduler()
        .static_object_field(b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    assert_eq!(
        restored
            .scheduler()
            .image(restored_image)
            .unwrap()
            .surface()
            .pixels(),
        &[0xff000000, 0xff123456, 0xffffffff]
    );
}
