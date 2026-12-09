// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, Value},
    session::{CallbackEntry, HeadlessSession, ResourceStreamError},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/resource-streams.jar");
const CLASS: &[u8] = b"ResourceStreamProof";
const ENTRY: &str = "data/sample.bin";

#[test]
fn guest_stream_continues_from_saved_cursor_and_closes_without_reusing_id() {
    let open = || {
        HeadlessSession::new_for_class(
            JAR,
            CLASS,
            &[CallbackEntry {
                receiver_class: CLASS,
                name: b"scan",
                descriptor: b"(I)V",
            }],
            Surface::new(1, 1, 0).unwrap(),
        )
        .unwrap()
    };
    let mut source = open();
    assert_eq!(source.run(200), SchedulerRunStop::Complete);
    assert_eq!(
        source.open_resource_stream("absent"),
        Err(ResourceStreamError::MissingEntry)
    );
    let handle = source.open_resource_stream(ENTRY).unwrap();
    assert_eq!(handle, 1);
    let receiver = source.scheduler().launch_receiver().unwrap();
    let field = |session: &HeadlessSession, name: &[u8]| {
        let receiver = session.scheduler().launch_receiver().unwrap();
        session
            .scheduler()
            .instance_field_for_class(receiver, CLASS, name, b"I")
    };
    assert_eq!(
        source.activate_callback(0, receiver, b"scan", Some(handle)),
        Ok(2)
    );
    for _ in 0..20 {
        if field(&source, b"first") == Some(Value::Int(255)) {
            break;
        }
        assert!(matches!(source.step(), SchedulerStep::Advanced { .. }));
    }
    assert_eq!(field(&source, b"first"), Some(Value::Int(255)));
    let mut target = source;

    assert_eq!(target.run(200), SchedulerRunStop::Complete);
    assert_eq!(field(&target, b"second"), Some(Value::Int(17)));
    assert_eq!(field(&target, b"end"), Some(Value::Int(-1)));
    assert_eq!(
        target.close_resource_stream(handle),
        Err(ResourceStreamError::InvalidHandle)
    );
    let mut restored = target;
    assert_eq!(restored.open_resource_stream(ENTRY), Ok(2));
}
