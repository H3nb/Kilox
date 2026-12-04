// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, Value},
    session::{CallbackEntry, HeadlessSession, ResourceStreamError},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/resource-streams.jar");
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[8..10], &4u16.to_be_bytes());

        let mut target = open();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        let mut invalid = image.clone();
        let core_len = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
        let streams = 54 + core_len + 4 + 10;
        assert_eq!(
            &image[streams..streams + 14],
            &[0, 0, 0, 2, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]
        );
        invalid[streams + 10..streams + 14].copy_from_slice(&3u32.to_be_bytes());
        let checksum = rawzip::crc32(&invalid[..invalid.len() - 4]);
        invalid
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&checksum.to_be_bytes());
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(kilox::session::SessionError::ResourceStream(
                ResourceStreamError::InvalidImage
            ))
        );
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;

    assert_eq!(target.run(200), SchedulerRunStop::Complete);
    assert_eq!(field(&target, b"second"), Some(Value::Int(17)));
    assert_eq!(field(&target, b"end"), Some(Value::Int(-1)));
    assert_eq!(
        target.close_resource_stream(handle),
        Err(ResourceStreamError::InvalidHandle)
    );
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let closed = target.checkpoint().unwrap();
        let mut restored = open();
        restored.restore_checkpoint(&closed).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = target;
    assert_eq!(restored.open_resource_stream(ENTRY), Ok(2));
}
