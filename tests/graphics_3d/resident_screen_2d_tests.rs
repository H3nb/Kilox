// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Arc, Mutex};

use kilox::{
    execution::SchedulerRunStop,
    session::{MidletLimits, MidletRuntime},
};
use kilox_graphics::graphics::{source_over, Graphics, GraphicsState};
use kilox_host::{
    render3d::ResidentScreen, Clear3d, DrawBatch3d, DrawCommand2d, FontFace2d, FontSpec,
    ImageTransform2d, PipelineState3d, Point, Rect, RenderError3d, RenderTarget3d, Renderer3d,
    Shape2d, Surface, TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};

const BACKGROUND: u32 = 0xff10_2030;
const ORANGE: u32 = 0xfff0_8020;
const GREEN: u32 = 0xff80_e030;
const MOCK_3D: u32 = 0xff12_34ab;

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Fill(u32),
    Text(Vec<u16>, Point, FontSpec, u32),
    Blit(Rect, Point, Rect, ImageTransform2d),
    Compose(Rect),
    Begin3d,
    Draw3d,
    End3d,
    Publish,
    Read(bool),
}

struct MockScreen {
    events: Arc<Mutex<Vec<Event>>>,
    working: Option<Surface>,
    published: Option<Surface>,
    active_3d: bool,
    commands: bool,
}

impl MockScreen {
    fn record(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }

    fn working(&mut self, cpu: &Surface) -> &mut Surface {
        self.working.get_or_insert_with(|| cpu.clone())
    }
}

impl Renderer3d for MockScreen {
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
        assert!(self.active_3d);
        self.record(Event::Draw3d);
        Ok(())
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
        self.working = None;
        self.published = None;
        self.active_3d = false;
    }
}

impl ResidentScreen for MockScreen {
    fn supports_2d_commands(&self) -> bool {
        self.commands
    }

    fn submit_2d(
        &mut self,
        cpu: &Surface,
        command: &DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        assert!(self.commands);
        assert!(!self.active_3d);
        match *command {
            DrawCommand2d::Shape {
                shape: Shape2d::FillRect(region),
                translation,
                clip,
                color,
                ..
            } => {
                self.record(Event::Fill(color));
                if color == ORANGE {
                    return Ok(false);
                }
                let mut state =
                    GraphicsState::from_parts(cpu.dimensions(), translation, clip, color).unwrap();
                Graphics::bind_screen(self.working(cpu), &mut state)
                    .unwrap()
                    .fill_rect(region);
                Ok(true)
            }
            DrawCommand2d::DrawText {
                units,
                top_left,
                font,
                color,
                ..
            } => {
                self.record(Event::Text(units.to_vec(), top_left, font, color));
                Ok(false)
            }
            DrawCommand2d::BlitSurface {
                image,
                source,
                top_left,
                clip,
                transform,
                cache_key,
            } => {
                assert_eq!(image.dimensions(), (2, 2));
                assert!(
                    cache_key.is_some(),
                    "MIDP CPU Image blits must provide a static-image cache key"
                );
                self.record(Event::Blit(source, top_left, clip, transform));
                Ok(false)
            }
            other => panic!("unexpected test command {other:?}"),
        }
    }

    fn compose(&mut self, cpu: &Surface, layer: &Surface, area: Rect) -> Result<(), RenderError3d> {
        self.record(Event::Compose(area));
        let stride = cpu.dimensions().0 as usize;
        let out = self.working(cpu).pixels_mut();
        for y in area.origin.y as usize..area.origin.y as usize + area.height as usize {
            let start = y * stride + area.origin.x as usize;
            let row = start..start + area.width as usize;
            for (dst, &src) in out[row.clone()].iter_mut().zip(&layer.pixels()[row]) {
                *dst = source_over(src, *dst);
            }
        }
        Ok(())
    }

    fn flush_game_buffer(
        &mut self,
        _: &Surface,
        _: &Surface,
        _: Rect,
        _: bool,
    ) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }

    fn clear_color(&mut self, _: &Surface, _: Rect, _: u32, _: u32) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }

    fn clear_depth(&mut self, _: u64, _: Rect, _: f32) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }

    fn publish(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        self.record(Event::Publish);
        self.published = Some(self.working(cpu).clone());
        Ok(())
    }

    fn read(&mut self, output: &mut Surface, published: bool) -> Result<bool, RenderError3d> {
        self.record(Event::Read(published));
        let source = if published {
            &self.published
        } else {
            &self.working
        };
        if let Some(source) = source {
            output.pixels_mut().copy_from_slice(source.pixels());
        }
        Ok(source.is_some())
    }

    fn read_depth(&mut self, _: u64, _: &mut [u32]) -> Result<(), RenderError3d> {
        Err(RenderError3d::BackendFailure)
    }

    fn invalidate_color(&mut self) {
        self.working = None;
    }

    fn begin_3d(&mut self, cpu: &Surface, _: Rect, _: bool) -> Result<(), RenderError3d> {
        assert!(!self.active_3d);
        self.active_3d = true;
        self.record(Event::Begin3d);
        self.working(cpu);
        Ok(())
    }

    fn end_3d(&mut self, _: RenderTarget3d) -> Result<(), RenderError3d> {
        assert!(self.active_3d);
        self.active_3d = false;
        self.record(Event::End3d);
        // A single observable pixel marks the ordered write from this mock pass.
        self.working.as_mut().unwrap().pixels_mut()[100 * 240 + 120] = MOCK_3D;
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
        Err(RenderError3d::BackendFailure)
    }
}

type Trace = Arc<Mutex<Vec<Event>>>;

fn start(
    jar: &[u8],
    class: &[u8],
    dimensions: (u32, u32),
    commands: bool,
) -> (MidletRuntime, Trace) {
    let mut runtime = MidletRuntime::new_with_limits(
        jar,
        class,
        Surface::new(dimensions.0, dimensions.1, 0xff01_0203).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    runtime.set_renderer_3d(Box::new(MockScreen {
        events: events.clone(),
        working: None,
        published: None,
        active_3d: false,
        commands,
    }));
    assert_eq!(runtime.run(2_000), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    (runtime, events)
}

#[test]
fn resident_commands_and_cpu_layers_preserve_mixed_draw_order_and_logical_reads() {
    let (mut runtime, events) = start(
        include_bytes!("../fixtures/m3g-mixed-screen.jar"),
        b"m3gprobe/HdScreenProof",
        (240, 320),
        true,
    );
    assert!(matches!(
        runtime.drive(16_666_667, 65_536),
        Ok(SchedulerRunStop::Complete | SchedulerRunStop::Quiescent)
    ));
    let pixel = |surface: &Surface, x: usize, y: usize| surface.pixels()[y * 240 + x];
    let working = runtime.read_surface().unwrap();
    assert_eq!(pixel(working, 0, 0), GREEN);
    assert_eq!(pixel(working, 22, 30), ORANGE);
    assert_eq!(pixel(working, 120, 100), MOCK_3D);
    assert_eq!(pixel(runtime.read_surface().unwrap(), 5, 5), BACKGROUND);
    assert_eq!(
        pixel(runtime.read_presented_surface().unwrap().unwrap(), 22, 30),
        ORANGE
    );

    use Event::*;
    let events = events.lock().unwrap();
    assert!(
        matches!(
            &events[..],
            [
                Fill(BACKGROUND),
                Begin3d,
                Draw3d,
                Draw3d,
                Draw3d,
                Draw3d,
                End3d,
                Fill(ORANGE),
                Compose(_),
                Compose(_),
                Begin3d,
                Draw3d,
                Draw3d,
                Draw3d,
                Draw3d,
                End3d,
                Compose(_),
                Fill(GREEN),
                Publish,
                Read(false),
                Read(true),
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn disabled_backend_receives_batched_cpu_layers_without_commands() {
    let (mut runtime, events) = start(
        include_bytes!("../fixtures/m3g-mixed-screen.jar"),
        b"m3gprobe/HdScreenProof",
        (240, 320),
        false,
    );
    runtime.drive(16_666_667, 65_536).unwrap();
    let events = events.lock().unwrap();
    use Event::*;
    assert!(
        matches!(
            &events[..],
            [
                Compose(_),
                Begin3d,
                Draw3d,
                Draw3d,
                Draw3d,
                Draw3d,
                End3d,
                Compose(_),
                Compose(_),
                Begin3d,
                Draw3d,
                Draw3d,
                Draw3d,
                Draw3d,
                End3d,
                Compose(_),
                Publish,
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn blit_submission_resolves_image_anchor_and_translation_before_fallback() {
    let (mut runtime, events) = start(
        include_bytes!("../fixtures/graphics-blit-canvas-45_3.jar"),
        b"GraphicsBlitMidlet",
        (5, 4),
        true,
    );
    runtime.drive(0, 8_192).unwrap();
    runtime.drive(50, 8_192).unwrap();
    let events = events.lock().unwrap();
    let commands: Vec<_> = events
        .iter()
        .filter(|event| matches!(event, Event::Blit(..)))
        .collect();
    let clip = Rect {
        origin: Point { x: 1, y: 0 },
        width: 4,
        height: 4,
    };
    assert_eq!(
        commands,
        [
            &Event::Blit(
                Rect {
                    origin: Point { x: 0, y: 0 },
                    width: 2,
                    height: 2
                },
                Point { x: 1, y: 0 },
                clip,
                ImageTransform2d::Identity
            ),
            &Event::Blit(
                Rect {
                    origin: Point { x: 0, y: 0 },
                    width: 2,
                    height: 1
                },
                Point { x: 3, y: 1 },
                clip,
                ImageTransform2d::Identity
            ),
        ]
    );
    drop(events);
    let screen = runtime.read_presented_surface().unwrap().unwrap();
    assert_eq!(screen.pixels()[1], 0xff80_007f);
}

#[test]
fn borrowed_text_submission_preserves_font_metrics_and_leaves_image_text_on_the_cpu() {
    let entries: [(&str, &[u8]); 3] = [
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\nMIDlet-Name: Font Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox\nMIDlet-1: Font, , FontMidlet\n"),
        ("FontMidlet.class", include_bytes!("../fixtures/compiled/FontMidlet.class")),
        ("FontCanvas.class", include_bytes!("../fixtures/compiled/FontCanvas.class")),
    ];
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for (path, bytes) in entries {
        use std::io::Write;
        let (entry, config) = archive.new_file(path).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let (mut runtime, events) = start(&archive.finish().unwrap(), b"FontMidlet", (48, 40), true);
    runtime.drive(0, 65_536).unwrap();
    let spec = FontSpec {
        face: FontFace2d::Proportional,
        height: 12,
        baseline: 9,
        bold: false,
        italic: false,
        underlined: true,
    };
    let events = events.lock().unwrap();
    let text: Vec<_> = events
        .iter()
        .filter(|event| matches!(event, Event::Text(..)))
        .collect();
    assert_eq!(
        text,
        [
            &Event::Text(vec![65, 66], Point { x: 10, y: 9 }, spec, 0xff24_68ac),
            &Event::Text(vec![88], Point { x: 33, y: 20 }, spec, 0xff24_68ac),
            &Event::Text(vec![65], Point { x: 1, y: 19 }, spec, 0xff24_68ac),
        ]
    );
    drop(events);
    let screen = runtime.read_presented_surface().unwrap().unwrap();
    assert!(screen.pixels().contains(&0xff24_68ac));
    assert!(!screen.pixels().contains(&0xff12_3456));
}
