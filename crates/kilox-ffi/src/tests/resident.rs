// SPDX-License-Identifier: MPL-2.0
use super::*;
use kilox_host::{render3d::ResidentScreen, DrawCommand2d};

// Accept the frame on the host and fail the test on implicit CPU readback.
impl ResidentScreen for BootRenderer {
    fn supports_2d_commands(&self) -> bool {
        true
    }
    fn submit_2d(&mut self, _: &Surface, _: &DrawCommand2d<'_>) -> Result<bool, RenderError3d> {
        Ok(true)
    }
    fn compose(&mut self, _: &Surface, _: &Surface, _: Rect) -> Result<(), RenderError3d> {
        Ok(())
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
        unreachable!()
    }
    fn publish(&mut self, _: &Surface) -> Result<(), RenderError3d> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn read(&mut self, _: &mut Surface, _: bool) -> Result<bool, RenderError3d> {
        panic!("unexpected readback")
    }
    fn read_depth(&mut self, _: u64, _: &mut [u32]) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn invalidate_color(&mut self) {}
    fn begin_3d(&mut self, _: &Surface, _: Rect, _: bool) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn end_3d(&mut self, _: RenderTarget3d) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn draw_3d(
        &mut self,
        _: &Surface,
        _: (u64, &[u32]),
        _: Rect,
        _: &PipelineState3d,
        _: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d> {
        unreachable!()
    }
}

#[test]
fn logical_dimensions_survive_a_resident_frame_without_cpu_pixels() {
    let publishes = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        renderer_3d: Some(Box::new(BootRenderer(
            publishes.clone(),
            Arc::default(),
            true,
        ))),
        ..Default::default()
    };
    let mut engine =
        KiloxEngine::prepare_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160, config)
            .unwrap();
    engine.advance(0).unwrap();
    let step = engine.advance(16_666_667).unwrap();
    assert!(publishes.load(Ordering::Relaxed) > 0);
    assert!(engine.capabilities().custom_renderer_3d);
    assert!(!engine.capabilities().cpu_frame_available);
    assert!(engine.framebuffer_argb().is_empty());
    assert_eq!(engine.framebuffer_dimensions(), (0, 0));
    assert_eq!(engine.logical_size(), (120, 160));
    assert_eq!((step.width, step.height), engine.logical_size());
}
