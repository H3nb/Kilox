// SPDX-License-Identifier: GPL-3.0-only
use crate::hd_2d_harness::{
    build_canvas_midlet, pack_jar, run_with_copy_support, run_with_recorder, CpBuilder, HdEvent,
};
use kilox_host::{ImageTransform2d, Point, Rect, Shape2d};

fn freeze_jar() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let super_init = cp.method("javax/microedition/lcdui/Canvas", "<init>", "()V");
    let create_mut = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
    );
    let create_copy = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(Ljavax/microedition/lcdui/Image;)Ljavax/microedition/lcdui/Image;",
    );
    let create_region = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(Ljavax/microedition/lcdui/Image;IIIII)Ljavax/microedition/lcdui/Image;",
    );
    let get_graphics = cp.method(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
    );
    let fill_rect = cp.method("javax/microedition/lcdui/Graphics", "fillRect", "(IIII)V");
    let draw_img = cp.method(
        "javax/microedition/lcdui/Graphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;III)V",
    );

    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let mut paint = Vec::new();
    // Mutable image in local 2, promoted to HD by fillRect.
    paint.extend([0x10, 16, 0x10, 16, 0xb8]);
    paint.extend(create_mut.to_be_bytes());
    paint.extend([0x4d, 0x2c, 0xb6]);
    paint.extend(get_graphics.to_be_bytes());
    paint.extend([0x03, 0x03, 0x10, 16, 0x10, 16, 0xb6]);
    paint.extend(fill_rect.to_be_bytes());
    // Freeze in local 3, then mirror the 8x8 crop at (2, 2) into local 4.
    paint.extend([0x2c, 0xb8]);
    paint.extend(create_copy.to_be_bytes());
    paint.extend([0x4e, 0x2d, 0x05, 0x05, 0x10, 8, 0x10, 8, 0x05, 0xb8]);
    paint.extend(create_region.to_be_bytes());
    paint.extend([0x3a, 4]);
    // Draw both images side by side with TOP | LEFT.
    paint.extend([0x2b, 0x2d, 0x03, 0x03, 0x10, 20, 0xb6]);
    paint.extend(draw_img.to_be_bytes());
    paint.extend([0x2b, 0x19, 4, 0x10, 16, 0x03, 0x10, 20, 0xb6]);
    paint.extend(draw_img.to_be_bytes());
    paint.push(0xb1);

    let canvas = cp.build_class(
        "FreezeCanvas",
        "javax/microedition/lcdui/Canvas",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            (
                "paint",
                "(Ljavax/microedition/lcdui/Graphics;)V",
                10,
                5,
                &paint,
            ),
        ],
    );
    let midlet = build_canvas_midlet("FreezeMidlet", "FreezeCanvas");
    pack_jar(
        "FreezeMidlet",
        &[
            ("FreezeMidlet.class", midlet),
            ("FreezeCanvas.class", canvas),
        ],
    )
}

#[test]
fn immutable_image_copies_from_hd_mutable_image_retain_hd_mirrors() {
    let (_runtime, events) = run_with_recorder(&freeze_jar(), b"FreezeMidlet", (32, 32));
    let events = events.lock().unwrap();

    let mut_owner = events
        .iter()
        .find_map(|e| match *e {
            HdEvent::OffscreenShape(id, Shape2d::FillRect(_), _) => Some(id),
            _ => None,
        })
        .expect("mutable image should be promoted to HD");
    let frozen_owner = events
        .iter()
        .find_map(|e| match *e {
            HdEvent::OffscreenBlitToOffscreen(
                dst,
                src,
                Rect {
                    origin: Point { x: 0, y: 0 },
                    width: 16,
                    height: 16,
                },
                ImageTransform2d::Identity,
            ) if src == mut_owner && dst != src => Some(dst),
            _ => None,
        })
        .expect("Image.createImage(Image) should clone HD texture");
    let sliced_owner = events
        .iter()
        .find_map(|e| match *e {
            HdEvent::OffscreenBlitToOffscreen(
                dst,
                src,
                Rect {
                    origin: Point { x: 2, y: 2 },
                    width: 8,
                    height: 8,
                },
                ImageTransform2d::Mirror,
            ) if src == frozen_owner && dst != src => Some(dst),
            _ => None,
        })
        .expect("Image.createImage(Image, x, y, w, h, transform) should clone HD region");
    assert!(
        events.contains(&HdEvent::OffscreenBlitToScreen(frozen_owner))
            && events.contains(&HdEvent::OffscreenBlitToScreen(sliced_owner)),
        "both frozen and sliced immutable images must blit in HD to screen: {events:?}"
    );
}

#[test]
fn declined_mirror_keeps_resolved_cpu_pixels_for_both_copies() {
    let (_, events) = run_with_copy_support(&freeze_jar(), b"FreezeMidlet", (32, 32), false);
    let events = events.lock().unwrap();
    assert!(events
        .iter()
        .any(|e| matches!(e, HdEvent::OffscreenBlitToOffscreen(..))));
    assert!(!events
        .iter()
        .any(|e| matches!(e, HdEvent::OffscreenBlitToScreen(_))));
    assert!(
        events.contains(&HdEvent::CpuBlit((16, 16), 0xff00_0000)),
        "{events:?}"
    );
    // The mirrored crop starts at source (9, 2) in the 16-wide readback.
    assert!(
        events.contains(&HdEvent::CpuBlit((8, 8), 0xff00_0029)),
        "{events:?}"
    );
}
