// SPDX-License-Identifier: GPL-3.0-only
//! Integration tests for HD 2D offscreen triangles, Nokia polygons,
//! non-destructive offscreen fallback composition, and HD high-level LCDUI.

use std::io::Write;
use std::sync::{Arc, Mutex};

use kilox::{
    execution::SchedulerRunStop,
    session::{MidletLimits, MidletRuntime},
};
use kilox_host::{
    render3d::ResidentScreen, Clear3d, DrawBatch3d, DrawCommand2d, ImageTransform2d,
    PipelineState3d, Point, Rect, RenderError3d, RenderTarget3d, Renderer3d, Shape2d, Surface,
    TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};

#[derive(Debug, PartialEq, Eq)]
enum HdEvent {
    ScreenShape(Shape2d, u32),
    OffscreenShape(u64, Shape2d, u32),
    ScreenPolygon(Vec<Point>, bool, u32),
    OffscreenPolygon(u64, Vec<Point>, bool, u32),
    ScreenText(Vec<u16>, u32),
    OffscreenCompose(u64, Rect),
    OffscreenBlitToScreen(u64),
    OffscreenInvalidate(u64),
    ScreenCompose(Rect),
}

struct RecordingResident {
    events: Arc<Mutex<Vec<HdEvent>>>,
}

impl RecordingResident {
    fn record(&self, event: HdEvent) {
        self.events.lock().unwrap().push(event);
    }
}

impl Renderer3d for RecordingResident {
    fn resident_screen(&mut self) -> Option<&mut dyn ResidentScreen> {
        Some(self)
    }
    fn begin_target(
        &mut self,
        _: RenderTarget3d,
        _: Rect,
        _: bool,
        _: Option<&Surface>,
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn clear(
        &mut self,
        _: Clear3d<'_>,
        _: Viewport3d,
        _: Option<Rect>,
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn sync_texture(&mut self, _: TextureUpload<'_>) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn sync_texture_levels(
        &mut self,
        _: TextureKey,
        _: (u32, u32),
        _: TextureFormat3d,
        _: &[&[i8]],
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn retain_textures(&mut self, _: &mut dyn FnMut(u64) -> bool) {}
    fn draw(&mut self, _: &PipelineState3d, _: &DrawBatch3d<'_>) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn draw_into(
        &mut self,
        _: RenderTarget3d,
        _: &mut Surface,
        _: Option<&mut [u32]>,
        _: Rect,
        _: &PipelineState3d,
        _: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn end_target(
        &mut self,
        _: RenderTarget3d,
        _: Option<&mut Surface>,
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }
    fn invalidate_caches(&mut self) {}
}

impl ResidentScreen for RecordingResident {
    fn supports_2d_commands(&self) -> bool {
        true
    }
    fn submit_2d(
        &mut self,
        _: &Surface,
        command: &DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        match *command {
            DrawCommand2d::Shape { shape, color, .. } => {
                self.record(HdEvent::ScreenShape(shape, color));
                Ok(true)
            }
            DrawCommand2d::DrawText { units, color, .. } => {
                self.record(HdEvent::ScreenText(units.to_vec(), color));
                Ok(true)
            }
            DrawCommand2d::Polygon {
                vertices,
                filled,
                color,
                ..
            } => {
                self.record(HdEvent::ScreenPolygon(vertices.to_vec(), filled, color));
                Ok(true)
            }
            DrawCommand2d::BlitSurface { .. } => Ok(true),
            _ => Ok(false),
        }
    }
    fn submit_offscreen_2d(
        &mut self,
        owner: u64,
        _: &Surface,
        command: &DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        match *command {
            DrawCommand2d::Shape { shape, color, .. } => {
                self.record(HdEvent::OffscreenShape(owner, shape, color));
                Ok(true)
            }
            DrawCommand2d::Polygon {
                vertices,
                filled,
                color,
                ..
            } => {
                self.record(HdEvent::OffscreenPolygon(
                    owner,
                    vertices.to_vec(),
                    filled,
                    color,
                ));
                Ok(true)
            }
            DrawCommand2d::DrawText { .. } | DrawCommand2d::BlitSurface { .. } => Ok(true),
            _ => Ok(false),
        }
    }
    fn compose(&mut self, _: &Surface, _: &Surface, rect: Rect) -> Result<(), RenderError3d> {
        self.record(HdEvent::ScreenCompose(rect));
        Ok(())
    }
    fn compose_offscreen(
        &mut self,
        owner: u64,
        _: &Surface,
        _: &Surface,
        rect: Rect,
    ) -> Result<(), RenderError3d> {
        self.record(HdEvent::OffscreenCompose(owner, rect));
        Ok(())
    }
    fn blit_offscreen_to_screen(
        &mut self,
        _: &Surface,
        source_owner: u64,
        _: Rect,
        _: ImageTransform2d,
        _: Point,
        _: Rect,
    ) -> Result<bool, RenderError3d> {
        self.record(HdEvent::OffscreenBlitToScreen(source_owner));
        Ok(true)
    }
    fn invalidate_offscreen(&mut self, owner: u64) {
        self.record(HdEvent::OffscreenInvalidate(owner));
    }
    fn flush_game_buffer(
        &mut self,
        _: &Surface,
        _: &Surface,
        _: Rect,
        _: bool,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn clear_color(&mut self, _: &Surface, _: Rect, _: u32, _: u32) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn clear_depth(&mut self, _: u64, _: Rect, _: f32) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn publish(&mut self, _: &Surface) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn read(&mut self, _: &mut Surface, _: bool) -> Result<bool, RenderError3d> {
        Ok(true)
    }
    fn read_depth(&mut self, _: u64, _: &mut [u32]) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn invalidate_color(&mut self) {}
    fn begin_3d(&mut self, _: &Surface, _: Rect, _: bool) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn end_3d(&mut self, _: RenderTarget3d) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn draw_3d(
        &mut self,
        _: &Surface,
        _: (u64, &[u32]),
        _: Rect,
        _: &PipelineState3d,
        _: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d> {
        Ok(true)
    }
}

struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
    fn push(&mut self, entry: Vec<u8>) -> u16 {
        self.entries.push(entry);
        self.entries.len() as u16
    }
    fn utf8(&mut self, s: &str) -> u16 {
        let mut e = Vec::with_capacity(3 + s.len());
        e.push(1);
        e.extend_from_slice(&(s.len() as u16).to_be_bytes());
        e.extend_from_slice(s.as_bytes());
        self.push(e)
    }
    fn int(&mut self, v: i32) -> u16 {
        let mut e = vec![3];
        e.extend_from_slice(&v.to_be_bytes());
        self.push(e)
    }
    fn class(&mut self, name: &str) -> u16 {
        let idx = self.utf8(name);
        let mut e = vec![7];
        e.extend_from_slice(&idx.to_be_bytes());
        self.push(e)
    }
    fn nat(&mut self, name: &str, desc: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        let mut e = vec![12];
        e.extend_from_slice(&n.to_be_bytes());
        e.extend_from_slice(&d.to_be_bytes());
        self.push(e)
    }
    fn method(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(owner);
        let nt = self.nat(name, desc);
        let mut e = vec![10];
        e.extend_from_slice(&c.to_be_bytes());
        e.extend_from_slice(&nt.to_be_bytes());
        self.push(e)
    }
    fn iface_method(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(owner);
        let nt = self.nat(name, desc);
        let mut e = vec![11];
        e.extend_from_slice(&c.to_be_bytes());
        e.extend_from_slice(&nt.to_be_bytes());
        self.push(e)
    }
    fn build_class(
        mut self,
        this_name: &str,
        super_name: &str,
        methods: &[(&str, &str, u16, u16, &[u8])],
    ) -> Vec<u8> {
        let this_cls = self.class(this_name);
        let super_cls = self.class(super_name);
        let code_attr = self.utf8("Code");
        let mut method_infos = Vec::new();
        for &(name, desc, max_stack, max_locals, code) in methods {
            let n = self.utf8(name);
            let d = self.utf8(desc);
            method_infos.push((n, d, max_stack, max_locals, code));
        }
        let mut out = Vec::new();
        out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&45u16.to_be_bytes());
        out.extend_from_slice(&((self.entries.len() + 1) as u16).to_be_bytes());
        for entry in &self.entries {
            out.extend_from_slice(entry);
        }
        out.extend_from_slice(&0x0021u16.to_be_bytes());
        out.extend_from_slice(&this_cls.to_be_bytes());
        out.extend_from_slice(&super_cls.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // interfaces
        out.extend_from_slice(&0u16.to_be_bytes()); // fields
        out.extend_from_slice(&(method_infos.len() as u16).to_be_bytes());
        for (n, d, max_stack, max_locals, code) in method_infos {
            out.extend_from_slice(&0x0001u16.to_be_bytes());
            out.extend_from_slice(&n.to_be_bytes());
            out.extend_from_slice(&d.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&code_attr.to_be_bytes());
            let attr_len = 12 + code.len() as u32;
            out.extend_from_slice(&attr_len.to_be_bytes());
            out.extend_from_slice(&max_stack.to_be_bytes());
            out.extend_from_slice(&max_locals.to_be_bytes());
            out.extend_from_slice(&(code.len() as u32).to_be_bytes());
            out.extend_from_slice(code);
            out.extend_from_slice(&0u16.to_be_bytes()); // exceptions
            out.extend_from_slice(&0u16.to_be_bytes()); // code attributes
        }
        out.extend_from_slice(&0u16.to_be_bytes()); // class attributes
        out
    }
}

fn pack_jar(midlet_name: &str, classes: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let manifest = format!(
        "Manifest-Version: 1.0\n\
         MIDlet-Name: {midlet_name}\n\
         MIDlet-Version: 1.0\n\
         MIDlet-Vendor: Kilox\n\
         MIDlet-1: {midlet_name}, , {midlet_name}\n\n"
    );
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = archive.new_file("META-INF/MANIFEST.MF").start().unwrap();
    let mut writer = config.wrap(entry);
    writer.write_all(manifest.as_bytes()).unwrap();
    let (entry, descriptor) = writer.finish().unwrap();
    entry.finish(descriptor).unwrap();
    for (name, bytes) in classes {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap()
}

fn build_canvas_midlet(midlet_name: &str, canvas_name: &str) -> Vec<u8> {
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
    let canvas_cls = cp.class(canvas_name);
    let canvas_init = cp.method(canvas_name, "<init>", "()V");
    let ctor = [0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1];
    let start_app = [
        0x2a,
        0xb8,
        (get_display >> 8) as u8,
        get_display as u8,
        0xbb,
        (canvas_cls >> 8) as u8,
        canvas_cls as u8,
        0x59,
        0xb7,
        (canvas_init >> 8) as u8,
        canvas_init as u8,
        0xb6,
        (set_current >> 8) as u8,
        set_current as u8,
        0xb1,
    ];
    let noop = [0xb1];
    cp.build_class(
        midlet_name,
        "javax/microedition/midlet/MIDlet",
        &[
            ("<init>", "()V", 2, 1, &ctor),
            ("startApp", "()V", 4, 1, &start_app),
            ("pauseApp", "()V", 1, 1, &noop),
            ("destroyApp", "(Z)V", 1, 2, &noop),
        ],
    )
}

fn run_with_recorder(
    jar: &[u8],
    class: &[u8],
    size: (u32, u32),
) -> (MidletRuntime, Arc<Mutex<Vec<HdEvent>>>) {
    let mut runtime = MidletRuntime::new_with_limits(
        jar,
        class,
        Surface::new(size.0, size.1, 0xff00_0000).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    runtime.set_renderer_3d(Box::new(RecordingResident {
        events: events.clone(),
    }));
    assert_eq!(runtime.run(4_000), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    runtime.drive(0, 65_536).unwrap();
    (runtime, events)
}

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
