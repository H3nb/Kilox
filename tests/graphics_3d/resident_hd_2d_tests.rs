// SPDX-License-Identifier: GPL-3.0-only
//! Integration tests for HD 2D offscreen triangles, Nokia polygons,
//! non-destructive offscreen fallback composition, and HD high-level LCDUI.

use kilox_host::{Point, Rect, Shape2d};

use crate::hd_2d_harness::{build_canvas_midlet, pack_jar, run_with_recorder, CpBuilder, HdEvent};

#[test]
fn nokia_offscreen_triangle_submits_hd_shape_and_blits_hd_to_screen() {
    let mut cp = CpBuilder::new();
    let super_init = cp.method("javax/microedition/lcdui/Canvas", "<init>", "()V");
    let create_img = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
    );
    let get_graphics = cp.method(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
    );
    let get_dg = cp.method(
        "com/nokia/mid/ui/DirectUtils",
        "getDirectGraphics",
        "(Ljavax/microedition/lcdui/Graphics;)Lcom/nokia/mid/ui/DirectGraphics;",
    );
    let fill_tri = cp.iface_method(
        "com/nokia/mid/ui/DirectGraphics",
        "fillTriangle",
        "(IIIIIII)V",
    );
    let draw_tri = cp.iface_method(
        "com/nokia/mid/ui/DirectGraphics",
        "drawTriangle",
        "(IIIIIII)V",
    );
    let draw_img = cp.method(
        "javax/microedition/lcdui/Graphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;III)V",
    );
    let fill_color = cp.int(0xff11_2233u32 as i32);
    let stroke_color = cp.int(0x8044_5566u32 as i32);

    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let mut paint = Vec::new();
    // img = Image.createImage(16, 16); local 2
    paint.extend_from_slice(&[
        0x10,
        16,
        0x10,
        16,
        0xb8,
        (create_img >> 8) as u8,
        create_img as u8,
        0x4d,
    ]);
    // dg = DirectUtils.getDirectGraphics(img.getGraphics()); local 3
    paint.extend_from_slice(&[
        0x2c,
        0xb6,
        (get_graphics >> 8) as u8,
        get_graphics as u8,
        0xb8,
        (get_dg >> 8) as u8,
        get_dg as u8,
        0x4e,
    ]);
    // dg.fillTriangle(1, 1, 10, 1, 5, 10, fill_color)
    paint.extend_from_slice(&[
        0x2d,
        0x04,
        0x04,
        0x10,
        10,
        0x04,
        0x08,
        0x10,
        10,
        0x13,
        (fill_color >> 8) as u8,
        fill_color as u8,
        0xb9,
        (fill_tri >> 8) as u8,
        fill_tri as u8,
        8,
        0,
    ]);
    // dg.drawTriangle(2, 2, 12, 2, 6, 12, stroke_color)
    paint.extend_from_slice(&[
        0x2d,
        0x05,
        0x05,
        0x10,
        12,
        0x05,
        0x10,
        6,
        0x10,
        12,
        0x13,
        (stroke_color >> 8) as u8,
        stroke_color as u8,
        0xb9,
        (draw_tri >> 8) as u8,
        draw_tri as u8,
        8,
        0,
    ]);
    // g.drawImage(img, 0, 0, 20)
    paint.extend_from_slice(&[
        0x2b,
        0x2c,
        0x03,
        0x03,
        0x10,
        20,
        0xb6,
        (draw_img >> 8) as u8,
        draw_img as u8,
        0xb1,
    ]);

    let canvas = cp.build_class(
        "TriCanvas",
        "javax/microedition/lcdui/Canvas",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            (
                "paint",
                "(Ljavax/microedition/lcdui/Graphics;)V",
                10,
                4,
                &paint,
            ),
        ],
    );
    let midlet = build_canvas_midlet("TriMidlet", "TriCanvas");
    let jar = pack_jar(
        "TriMidlet",
        &[("TriMidlet.class", midlet), ("TriCanvas.class", canvas)],
    );
    let (_runtime, events) = run_with_recorder(&jar, b"TriMidlet", (32, 32));
    let events = events.lock().unwrap();

    let fill = Shape2d::FillTriangle([
        Point { x: 1, y: 1 },
        Point { x: 10, y: 1 },
        Point { x: 5, y: 10 },
    ]);
    let stroke = Shape2d::DrawTriangle([
        Point { x: 2, y: 2 },
        Point { x: 12, y: 2 },
        Point { x: 6, y: 12 },
    ]);
    let owner = events
        .iter()
        .find_map(|e| match *e {
            HdEvent::OffscreenShape(id, shape, 0xff11_2233) if shape == fill => Some(id),
            _ => None,
        })
        .expect("fillTriangle should submit to HD offscreen mirror");
    assert!(
        events.contains(&HdEvent::OffscreenShape(owner, stroke, 0x8044_5566)),
        "drawTriangle should submit to same HD offscreen mirror: {events:?}"
    );
    assert!(
        events.contains(&HdEvent::OffscreenBlitToScreen(owner)),
        "HD offscreen image should blit directly to screen in HD: {events:?}"
    );
    assert!(
        !events.contains(&HdEvent::OffscreenInvalidate(owner)),
        "offscreen triangle draws must not invalidate HD mirror: {events:?}"
    );
}

#[test]
fn nokia_polygons_submit_hd_commands_on_screen_and_offscreen() {
    let mut cp = CpBuilder::new();
    let super_init = cp.method("javax/microedition/lcdui/Canvas", "<init>", "()V");
    let create_img = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
    );
    let get_graphics = cp.method(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
    );
    let get_dg = cp.method(
        "com/nokia/mid/ui/DirectUtils",
        "getDirectGraphics",
        "(Ljavax/microedition/lcdui/Graphics;)Lcom/nokia/mid/ui/DirectGraphics;",
    );
    let fill_poly = cp.iface_method(
        "com/nokia/mid/ui/DirectGraphics",
        "fillPolygon",
        "([II[IIII)V",
    );
    let draw_poly = cp.iface_method(
        "com/nokia/mid/ui/DirectGraphics",
        "drawPolygon",
        "([II[IIII)V",
    );
    let fill_color = cp.int(0xffaa_bbccu32 as i32);
    let stroke_color = cp.int(0x8011_9922u32 as i32);

    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let mut paint = Vec::new();
    // xs = new int[]{1, 9, 5}; local 2
    paint.extend_from_slice(&[
        0x06, 0xbc, 10, // iconst_3, newarray int
        0x59, 0x03, 0x04, 0x4f, // dup, 0, 1, iastore
        0x59, 0x04, 0x10, 9, 0x4f, // dup, 1, 9, iastore
        0x59, 0x05, 0x08, 0x4f, // dup, 2, 5, iastore
        0x4d, // astore_2
    ]);
    // ys = new int[]{2, 2, 8}; local 3
    paint.extend_from_slice(&[
        0x06, 0xbc, 10, 0x59, 0x03, 0x05, 0x4f, 0x59, 0x04, 0x05, 0x4f, 0x59, 0x05, 0x10, 8, 0x4f,
        0x4e, // astore_3
    ]);
    // dg_screen = DirectUtils.getDirectGraphics(g); dg_screen.fillPolygon(xs, 0, ys, 0, 3, fill_color)
    paint.extend_from_slice(&[
        0x2b,
        0xb8,
        (get_dg >> 8) as u8,
        get_dg as u8,
        0x2c,
        0x03,
        0x2d,
        0x03,
        0x06,
        0x13,
        (fill_color >> 8) as u8,
        fill_color as u8,
        0xb9,
        (fill_poly >> 8) as u8,
        fill_poly as u8,
        7,
        0,
    ]);
    // A shorter outline using offset 1 must not reuse stale points from the fill.
    paint.extend([0x2b, 0xb8]);
    paint.extend(get_dg.to_be_bytes());
    paint.extend([0x2c, 0x04, 0x2d, 0x04, 0x05, 0x13]);
    paint.extend(stroke_color.to_be_bytes());
    paint.push(0xb9);
    paint.extend(draw_poly.to_be_bytes());
    paint.extend([7, 0]);
    // img = Image.createImage(16, 16); dg_img = DirectUtils.getDirectGraphics(img.getGraphics());
    // dg_img.drawPolygon(xs, 0, ys, 0, 3, stroke_color)
    paint.extend_from_slice(&[
        0x10,
        16,
        0x10,
        16,
        0xb8,
        (create_img >> 8) as u8,
        create_img as u8,
        0xb6,
        (get_graphics >> 8) as u8,
        get_graphics as u8,
        0xb8,
        (get_dg >> 8) as u8,
        get_dg as u8,
        0x2c,
        0x03,
        0x2d,
        0x03,
        0x06,
        0x13,
        (stroke_color >> 8) as u8,
        stroke_color as u8,
        0xb9,
        (draw_poly >> 8) as u8,
        draw_poly as u8,
        7,
        0,
        0xb1,
    ]);

    let canvas = cp.build_class(
        "PolyCanvas",
        "javax/microedition/lcdui/Canvas",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            (
                "paint",
                "(Ljavax/microedition/lcdui/Graphics;)V",
                10,
                4,
                &paint,
            ),
        ],
    );
    let midlet = build_canvas_midlet("PolyMidlet", "PolyCanvas");
    let jar = pack_jar(
        "PolyMidlet",
        &[("PolyMidlet.class", midlet), ("PolyCanvas.class", canvas)],
    );
    let (_runtime, events) = run_with_recorder(&jar, b"PolyMidlet", (32, 32));
    let events = events.lock().unwrap();

    let expected_verts = vec![
        Point { x: 1, y: 2 },
        Point { x: 9, y: 2 },
        Point { x: 5, y: 8 },
    ];
    assert!(
        events.contains(&HdEvent::ScreenPolygon(
            expected_verts.clone(),
            true,
            0xffaa_bbcc
        )),
        "fillPolygon on screen should submit HD polygon: {events:?}"
    );
    assert!(events.contains(&HdEvent::ScreenPolygon(
        expected_verts[1..].to_vec(),
        false,
        0x8011_9922
    )));
    assert!(
        events.iter().any(|e| matches!(
            e,
            HdEvent::OffscreenPolygon(_, verts, false, 0x8011_9922) if verts == &expected_verts
        )),
        "drawPolygon on offscreen image should submit HD offscreen polygon: {events:?}"
    );
}

#[test]
fn offscreen_draw_rgb_composes_without_invalidating_hd_mirror() {
    let mut cp = CpBuilder::new();
    let super_init = cp.method("javax/microedition/lcdui/Canvas", "<init>", "()V");
    let create_img = cp.method(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
    );
    let get_graphics = cp.method(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
    );
    let set_color = cp.method("javax/microedition/lcdui/Graphics", "setColor", "(I)V");
    let fill_rect = cp.method("javax/microedition/lcdui/Graphics", "fillRect", "(IIII)V");
    let draw_rgb = cp.method(
        "javax/microedition/lcdui/Graphics",
        "drawRGB",
        "([IIIIIIIZ)V",
    );
    let draw_img = cp.method(
        "javax/microedition/lcdui/Graphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;III)V",
    );
    let bg_color = cp.int(0x0010_2030);
    let px_color = cp.int(0xffff_0000u32 as i32);

    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let mut paint = Vec::new();
    // img = Image.createImage(16, 16); local 2
    paint.extend_from_slice(&[
        0x10,
        16,
        0x10,
        16,
        0xb8,
        (create_img >> 8) as u8,
        create_img as u8,
        0x4d,
    ]);
    // ig = img.getGraphics(); local 3
    paint.extend_from_slice(&[
        0x2c,
        0xb6,
        (get_graphics >> 8) as u8,
        get_graphics as u8,
        0x4e,
    ]);
    // ig.setColor(0x102030); ig.fillRect(0, 0, 16, 16) -> promotes img to HD mirror
    paint.extend_from_slice(&[
        0x2d,
        0x13,
        (bg_color >> 8) as u8,
        bg_color as u8,
        0xb6,
        (set_color >> 8) as u8,
        set_color as u8,
        0x2d,
        0x03,
        0x03,
        0x10,
        16,
        0x10,
        16,
        0xb6,
        (fill_rect >> 8) as u8,
        fill_rect as u8,
    ]);
    // rgb = new int[]{0xffff0000}; ig.drawRGB(rgb, 0, 1, 4, 5, 1, 1, true)
    paint.extend_from_slice(&[
        0x2d,
        0x04,
        0xbc,
        10, // iconst_1, newarray int
        0x59,
        0x03,
        0x13,
        (px_color >> 8) as u8,
        px_color as u8,
        0x4f,
        0x03,
        0x04,
        0x07,
        0x08,
        0x04,
        0x04,
        0x04,
        0xb6,
        (draw_rgb >> 8) as u8,
        draw_rgb as u8,
    ]);
    // g.drawImage(img, 0, 0, 20)
    paint.extend_from_slice(&[
        0x2b,
        0x2c,
        0x03,
        0x03,
        0x10,
        20,
        0xb6,
        (draw_img >> 8) as u8,
        draw_img as u8,
        0xb1,
    ]);

    let canvas = cp.build_class(
        "RgbCanvas",
        "javax/microedition/lcdui/Canvas",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            (
                "paint",
                "(Ljavax/microedition/lcdui/Graphics;)V",
                12,
                4,
                &paint,
            ),
        ],
    );
    let midlet = build_canvas_midlet("RgbMidlet", "RgbCanvas");
    let jar = pack_jar(
        "RgbMidlet",
        &[("RgbMidlet.class", midlet), ("RgbCanvas.class", canvas)],
    );
    let (_runtime, events) = run_with_recorder(&jar, b"RgbMidlet", (32, 32));
    let events = events.lock().unwrap();

    let owner = events
        .iter()
        .find_map(|e| match *e {
            HdEvent::OffscreenShape(id, Shape2d::FillRect(_), 0xff10_2030) => Some(id),
            _ => None,
        })
        .expect("fillRect should promote offscreen image to HD mirror");
    assert!(
        events.contains(&HdEvent::OffscreenCompose(
            owner,
            Rect {
                origin: Point { x: 4, y: 5 },
                width: 1,
                height: 1,
            }
        )),
        "drawRGB on HD offscreen image should compose 1x layer non-destructively: {events:?}"
    );
    assert!(
        !events.contains(&HdEvent::OffscreenInvalidate(owner)),
        "drawRGB must not invalidate the HD offscreen mirror: {events:?}"
    );
    assert!(
        events.contains(&HdEvent::OffscreenBlitToScreen(owner)),
        "HD offscreen image should still blit in HD to screen after drawRGB: {events:?}"
    );
}

#[test]
fn high_level_form_renders_title_text_and_gauge_in_hd() {
    let mut cp = CpBuilder::new();
    let super_init = cp.method("javax/microedition/midlet/MIDlet", "<init>", "()V");
    let get_display = cp.method(
        "javax/microedition/lcdui/Display",
        "getDisplay",
        "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
    );
    let set_current = cp.method(
        "javax/microedition/lcdui/Display",
        "setCurrent",
        "(Ljavax/microedition/lcdui/Displayable;)V",
    );
    let form_cls = cp.class("javax/microedition/lcdui/Form");
    let form_init = cp.method(
        "javax/microedition/lcdui/Form",
        "<init>",
        "(Ljava/lang/String;)V",
    );
    let append_str = cp.method(
        "javax/microedition/lcdui/Form",
        "append",
        "(Ljava/lang/String;)I",
    );
    let append_item = cp.method(
        "javax/microedition/lcdui/Form",
        "append",
        "(Ljavax/microedition/lcdui/Item;)I",
    );
    let gauge_cls = cp.class("javax/microedition/lcdui/Gauge");
    let gauge_init = cp.method(
        "javax/microedition/lcdui/Gauge",
        "<init>",
        "(Ljava/lang/String;ZII)V",
    );
    let title_s = cp.string("Menu");
    let body_s = cp.string("Hello");
    let gauge_s = cp.string("Vol");

    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let mut start_app = Vec::new();
    // form = new Form("Menu"); local 1
    start_app.extend_from_slice(&[
        0xbb,
        (form_cls >> 8) as u8,
        form_cls as u8,
        0x59,
        0x13,
        (title_s >> 8) as u8,
        title_s as u8,
        0xb7,
        (form_init >> 8) as u8,
        form_init as u8,
        0x4c, // astore_1
    ]);
    // form.append("Hello"); pop
    start_app.extend_from_slice(&[
        0x2b,
        0x13,
        (body_s >> 8) as u8,
        body_s as u8,
        0xb6,
        (append_str >> 8) as u8,
        append_str as u8,
        0x57,
    ]);
    // form.append(new Gauge("Vol", true, 10, 5)); pop
    start_app.extend_from_slice(&[
        0x2b,
        0xbb,
        (gauge_cls >> 8) as u8,
        gauge_cls as u8,
        0x59,
        0x13,
        (gauge_s >> 8) as u8,
        gauge_s as u8,
        0x04,
        0x10,
        10,
        0x08, // true, 10, 5
        0xb7,
        (gauge_init >> 8) as u8,
        gauge_init as u8,
        0xb6,
        (append_item >> 8) as u8,
        append_item as u8,
        0x57,
    ]);
    // Display.getDisplay(this).setCurrent(form)
    start_app.extend_from_slice(&[
        0x2a,
        0xb8,
        (get_display >> 8) as u8,
        get_display as u8,
        0x2b,
        0xb6,
        (set_current >> 8) as u8,
        set_current as u8,
        0xb1,
    ]);
    let noop = [0xb1];
    let midlet = cp.build_class(
        "FormHdMidlet",
        "javax/microedition/midlet/MIDlet",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            ("startApp", "()V", 8, 2, &start_app),
            ("pauseApp", "()V", 1, 1, &noop),
            ("destroyApp", "(Z)V", 1, 2, &noop),
        ],
    );
    let jar = pack_jar("FormHdMidlet", &[("FormHdMidlet.class", midlet)]);
    let (_runtime, events) = run_with_recorder(&jar, b"FormHdMidlet", (120, 160));
    let events = events.lock().unwrap();

    let texts: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            HdEvent::ScreenText(units, _) => Some(String::from_utf16_lossy(units)),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t == "Menu")
            && texts.iter().any(|t| t == "Hello")
            && texts.iter().any(|t| t == "Vol"),
        "Form title, StringItem, and Gauge label should render via HD DrawText: {texts:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, HdEvent::ScreenShape(Shape2d::DrawRect(_), _))),
        "Form Gauge border should render via HD DrawRect: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, HdEvent::ScreenCompose(_))),
        "HD Form rendering must not fall back to 1x CPU ScreenCompose: {events:?}"
    );
}
