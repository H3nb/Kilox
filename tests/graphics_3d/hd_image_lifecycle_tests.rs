// SPDX-License-Identifier: GPL-3.0-only
use crate::hd_2d_harness::{pack_jar, run_with_recorder, start_with_recorder, CpBuilder, HdEvent};

fn image_midlet(rotate: bool, form: bool) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let init = cp.method("javax/microedition/midlet/MIDlet", "<init>", "()V");
    let display = cp.method(
        "javax/microedition/lcdui/Display",
        "getDisplay",
        "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
    );
    let current = cp.method(
        "javax/microedition/lcdui/Display",
        "setCurrent",
        "(Ljavax/microedition/lcdui/Displayable;)V",
    );
    let img = "javax/microedition/lcdui/Image";
    let create = cp.method(img, "createImage", "(II)Ljavax/microedition/lcdui/Image;");

    let gfx = cp.method(img, "getGraphics", "()Ljavax/microedition/lcdui/Graphics;");
    let fill = cp.method("javax/microedition/lcdui/Graphics", "fillRect", "(IIII)V");
    let alert = cp.class("javax/microedition/lcdui/Alert");
    let ctor = cp.method(
        "javax/microedition/lcdui/Alert",
        "<init>",
        concat!(
            "(Ljava/lang/String;Ljava/lang/String;",
            "Ljavax/microedition/lcdui/Image;Ljavax/microedition/lcdui/AlertType;)V"
        ),
    );
    let init_code = [42, 183, (init >> 8) as u8, init as u8, 177];
    // Fill a mutable image before installing it on the display.
    let mut start = vec![16, 16, 16, 16, 184];
    start.extend(create.to_be_bytes());
    start.extend([76, 43, 182]);
    start.extend(gfx.to_be_bytes());
    start.extend([3, 3, 16, 16, 16, 16, 182]);
    start.extend(fill.to_be_bytes());
    if rotate {
        let orient = cp.method(
            "com/nokia/mid/ui/orientation/Orientation",
            "setAppOrientation",
            "(I)V",
        );
        start.extend([6, 184]);
        start.extend(orient.to_be_bytes());
    }
    start.extend([42, 184]);
    start.extend(display.to_be_bytes());
    if form {
        let class = cp.class("javax/microedition/lcdui/Form");
        let new = cp.method(
            "javax/microedition/lcdui/Form",
            "<init>",
            "(Ljava/lang/String;)V",
        );
        let item = cp.class("javax/microedition/lcdui/ImageItem");
        let item_init = cp.method(
            "javax/microedition/lcdui/ImageItem",
            "<init>",
            "(Ljava/lang/String;Ljavax/microedition/lcdui/Image;ILjava/lang/String;)V",
        );
        let append = cp.method(
            "javax/microedition/lcdui/Form",
            "append",
            "(Ljavax/microedition/lcdui/Item;)I",
        );
        start.push(187);
        start.extend(class.to_be_bytes());
        start.extend([89, 1, 183]);
        start.extend(new.to_be_bytes());
        start.extend([89, 187]);
        start.extend(item.to_be_bytes());
        start.extend([89, 1, 43, 3, 1, 183]);
        start.extend(item_init.to_be_bytes());
        start.push(182);
        start.extend(append.to_be_bytes());
        start.push(87);
    } else {
        start.push(187);
        start.extend(alert.to_be_bytes());
        start.extend([89, 1, 1, 43, 1, 183]);
        start.extend(ctor.to_be_bytes());
    }
    start.push(182);
    start.extend(current.to_be_bytes());
    start.push(177);
    let m = cp.build_class(
        "Audit",
        "javax/microedition/midlet/MIDlet",
        &[
            ("<init>", "()V", 2, 1, &init_code),
            ("startApp", "()V", 9, 2, &start),
            ("pauseApp", "()V", 1, 1, &[177]),
            ("destroyApp", "(Z)V", 1, 2, &[177]),
        ],
    );
    pack_jar("Audit", &[("Audit.class", m)])
}

#[test]
fn alert_snapshot_resolves_mutable_hd_pixels() {
    let (_, events) = run_with_recorder(&image_midlet(false, false), b"Audit", (120, 160));
    let events = events.lock().unwrap();
    assert!(
        events.contains(&HdEvent::CpuBlit((16, 16), 0xff00_0000)),
        "{events:?}"
    );
}

#[test]
fn rotation_reads_before_invalidation_and_forgets_old_mirror() {
    let (_, events) = run_with_recorder(&image_midlet(true, false), b"Audit", (120, 160));
    let events = events.lock().unwrap();
    let index = events
        .iter()
        .position(|e| matches!(e, HdEvent::InvalidateCaches))
        .unwrap();
    assert!(events[..index]
        .iter()
        .any(|e| matches!(e, HdEvent::Read(_))));
    assert!(!events[index..]
        .iter()
        .any(|e| matches!(e, HdEvent::Read(_))));
    assert!(events.contains(&HdEvent::CpuBlit((16, 16), 0xff00_0000)));
}

#[test]
fn form_propagates_image_item_blit_failure() {
    let (mut runtime, events) =
        start_with_recorder(&image_midlet(false, true), b"Audit", (120, 160), true, true);
    let result = runtime.drive(0, 65536);
    let events = events.lock().unwrap();
    assert!(
        events.iter().any(|e| matches!(e, HdEvent::CpuBlit(..))),
        "{events:?}"
    );
    assert!(result.is_err());
}
