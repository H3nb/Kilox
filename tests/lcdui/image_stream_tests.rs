// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const PNG: &[u8] = include_bytes!("../fixtures/png/rgba16-alpha-categories.png");
const PIXELS: [u32; 5] = [0x00ff0000, 0x01ff0000, 0x80ff0000, 0xfeff0000, 0xffff0000];
const BOUNDARY: usize = 16 * 1024;

fn stream_png() -> Vec<u8> {
    // Split the IEND length/type header across two VM read buffers.
    let padding = BOUNDARY - 3 - PNG.len();
    let mut bytes = PNG[..33].to_vec();
    bytes.extend((padding as u32).to_be_bytes());
    let chunk = bytes.len();
    bytes.extend(b"paDd");
    bytes.resize(bytes.len() + padding, 0);
    bytes.extend(rawzip::crc32(&bytes[chunk..]).to_be_bytes());
    bytes.extend(&PNG[33..]);
    assert_eq!(&bytes[BOUNDARY + 1..BOUNDARY + 5], b"IEND");
    bytes.push(73);
    bytes
}

fn stream_jpeg() -> Vec<u8> {
    // A single grayscale pixel. DC=0 and AC=EOB produce mid-gray.
    let mut frame = vec![0xff, 0xdb, 0, 67, 0]; // DQT
    frame.extend([1; 64]);
    frame.extend([0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]); // SOF0
    for table in [0, 0x10] {
        frame.extend([0xff, 0xc4, 0, 20, table, 1]); // DHT
        frame.extend([0; 16]);
    }
    frame.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9]); // SOS, EOI

    // Include marker-like bytes in an APP segment and straddle the real EOI.
    let segment_end = BOUNDARY + 1 - frame.len();
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xef];
    bytes.extend(((segment_end - 4) as u16).to_be_bytes());
    bytes.extend([0xff, 0xd9]);
    bytes.resize(segment_end, 0);
    bytes.extend(frame);
    assert_eq!(&bytes[BOUNDARY - 1..], &[0xff, 0xd9]);
    bytes.push(73);
    bytes
}

fn runtime() -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let stream = stream_png();
        let jpeg = stream_jpeg();
        assert!(kilox::graphics::image::RasterImage::from_encoded(&jpeg[..jpeg.len() - 1]).is_ok());
        let mut damaged = PNG.to_vec();
        *damaged.last_mut().unwrap() ^= 1;
        let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Stream Image Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Stream Image, , imageprobe.ImageStreamMidlet\n\n";
        let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
        let files: [(&str, &[u8]); 8] = [
            ("META-INF/MANIFEST.MF", manifest),
            ("imageprobe/stream.png", &stream),
            ("imageprobe/truncated.png", &PNG[..PNG.len() - 1]),
            ("imageprobe/bad-crc.png", &damaged),
            ("imageprobe/stream.jpg", &jpeg),
            ("imageprobe/truncated.jpg", &jpeg[..BOUNDARY]),
            (
                "imageprobe/ImageStreamMidlet.class",
                include_bytes!("../fixtures/compiled/ImageStreamMidlet.class"),
            ),
            (
                "imageprobe/ImageInput.class",
                include_bytes!("../fixtures/compiled/ImageInput.class"),
            ),
        ];
        for (name, bytes) in files {
            let (entry, config) = jar.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        jar.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn int(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}")
    };
    value
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(int(vm, b"position"), BOUNDARY as i32);
    assert_eq!(int(vm, b"suspended"), 1);
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(10_000_000)
    );
    assert_eq!(
        vm.drive(10_000_000, 10_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int(vm, b"ready"), 1);
    assert_eq!(int(vm, b"suspended"), 2);
    assert_eq!(int(vm, b"position"), (BOUNDARY + 10) as i32);

    let sched = vm.session().scheduler();
    let array = sched.static_object_field(b"pixels", b"[I").unwrap();
    assert_eq!(sched.int_array(array).unwrap(), &PIXELS.map(|p| p as i32));
    let image = sched
        .static_object_field(b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    assert_eq!(sched.image(image).unwrap().surface().pixels(), &PIXELS);

    vm.request_pause().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(int(vm, b"errors"), 1111);
    assert_eq!(int(vm, b"jpegPixel") as u32, 0xff80_8080);
    assert_eq!(int(vm, b"jpegTruncated"), 1);
    assert_eq!(int(vm, b"closes"), 0);
    let sched = vm.session().scheduler();
    let fault = sched
        .static_object_field(b"truncated", b"Ljava/io/IOException;")
        .unwrap();
    assert_eq!(
        sched.exception_class_name(fault),
        Some("java.io.IOException")
    );
    assert_eq!(sched.throwable_trace(fault).unwrap().len(), 3);
}

#[test]
fn png_chunk_split_and_faults_resume_after_timer_wait() {
    let mut vm = runtime();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Quiescent);
    finish(&mut vm);
}

#[test]
fn null_stream_fault_needs_no_concrete_input_stream() {
    let classes = [include_bytes!("../fixtures/compiled/BareImageStream.class").as_slice()];
    let program = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &classes,
        b"imageprobe/BareImageStream",
        b"rejectNull",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .unwrap();
    assert_eq!(IntMachine::new(program).run(300), Some(42));
}
