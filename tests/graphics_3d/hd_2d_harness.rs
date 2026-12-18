// SPDX-License-Identifier: GPL-3.0-only
//! Shared mock resident screen and minimal JVM classfile builder for HD 2D integration tests.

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
pub(crate) enum HdEvent {
    ScreenShape(Shape2d, u32),
    OffscreenShape(u64, Shape2d, u32),
    ScreenPolygon(Vec<Point>, bool, u32),
    OffscreenPolygon(u64, Vec<Point>, bool, u32),
    ScreenText(Vec<u16>, u32),
    OffscreenCompose(u64, Rect),
    OffscreenBlitToScreen(u64),
    OffscreenBlitToOffscreen(u64, u64, Rect, ImageTransform2d),
    CpuBlit((u32, u32), u32),
    OffscreenInvalidate(u64),
    ScreenCompose(Rect),
    Read(u64),
    InvalidateCaches,
}

struct RecordingResident {
    fail_screen_blit: bool,
    accept_copies: bool,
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
    fn invalidate_caches(&mut self) {
        self.record(HdEvent::InvalidateCaches);
    }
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
            DrawCommand2d::BlitSurface { image, .. } => {
                self.record(HdEvent::CpuBlit(image.dimensions(), image.pixels()[0]));
                if self.fail_screen_blit {
                    return Err(RenderError3d::BackendFailure);
                }
                Ok(true)
            }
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
    fn blit_offscreen_to_offscreen(
        &mut self,
        dst_owner: u64,
        blank: &Surface,
        src_owner: u64,
        source: Rect,
        transform: ImageTransform2d,
        _: Point,
        _: Rect,
    ) -> Result<bool, RenderError3d> {
        assert!(blank.pixels().iter().all(|&p| p == 0));
        self.record(HdEvent::OffscreenBlitToOffscreen(
            dst_owner, src_owner, source, transform,
        ));
        Ok(self.accept_copies)
    }
    fn read_offscreen(&mut self, owner: u64, output: &mut Surface) -> Result<bool, RenderError3d> {
        self.record(HdEvent::Read(owner));
        for (i, pixel) in output.pixels_mut().iter_mut().enumerate() {
            *pixel = 0xff00_0000 | i as u32;
        }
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

pub(crate) struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    pub(crate) fn new() -> Self {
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
    pub(crate) fn int(&mut self, v: i32) -> u16 {
        let mut e = vec![3];
        e.extend_from_slice(&v.to_be_bytes());
        self.push(e)
    }
    pub(crate) fn string(&mut self, s: &str) -> u16 {
        let idx = self.utf8(s);
        let mut e = vec![8];
        e.extend_from_slice(&idx.to_be_bytes());
        self.push(e)
    }
    pub(crate) fn class(&mut self, name: &str) -> u16 {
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
    pub(crate) fn method(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(owner);
        let nt = self.nat(name, desc);
        let mut e = vec![10];
        e.extend_from_slice(&c.to_be_bytes());
        e.extend_from_slice(&nt.to_be_bytes());
        self.push(e)
    }
    pub(crate) fn iface_method(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(owner);
        let nt = self.nat(name, desc);
        let mut e = vec![11];
        e.extend_from_slice(&c.to_be_bytes());
        e.extend_from_slice(&nt.to_be_bytes());
        self.push(e)
    }
    pub(crate) fn build_class(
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
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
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
            out.extend_from_slice(&0u16.to_be_bytes());
            out.extend_from_slice(&0u16.to_be_bytes());
        }
        out.extend_from_slice(&0u16.to_be_bytes());
        out
    }
}

pub(crate) fn pack_jar(midlet_name: &str, classes: &[(&str, Vec<u8>)]) -> Vec<u8> {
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

pub(crate) fn build_canvas_midlet(midlet_name: &str, canvas_name: &str) -> Vec<u8> {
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

pub(crate) fn run_with_recorder(
    jar: &[u8],
    class: &[u8],
    size: (u32, u32),
) -> (MidletRuntime, Arc<Mutex<Vec<HdEvent>>>) {
    run_with_copy_support(jar, class, size, true)
}

pub(crate) fn run_with_copy_support(
    jar: &[u8],
    class: &[u8],
    size: (u32, u32),
    accept_copies: bool,
) -> (MidletRuntime, Arc<Mutex<Vec<HdEvent>>>) {
    let (mut runtime, events) = start_with_recorder(jar, class, size, accept_copies, false);
    runtime.drive(0, 65_536).unwrap();
    (runtime, events)
}

pub(crate) fn start_with_recorder(
    jar: &[u8],
    class: &[u8],
    size: (u32, u32),
    accept_copies: bool,
    fail_screen_blit: bool,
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
        fail_screen_blit,
        accept_copies,
    }));
    assert_eq!(runtime.run(4_000), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    (runtime, events)
}
