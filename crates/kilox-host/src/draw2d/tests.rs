// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{
    render3d::ResidentScreen, DrawBatch3d, PipelineState3d, RenderError3d, RenderTarget3d,
};

struct CpuLayers;

impl ResidentScreen for CpuLayers {
    fn compose(&mut self, _: &Surface, _: &Surface, _: Rect) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn flush_game_buffer(
        &mut self,
        _: &Surface,
        _: &Surface,
        _: Rect,
        _: bool,
    ) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn clear_color(&mut self, _: &Surface, _: Rect, _: u32, _: u32) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn clear_depth(&mut self, _: u64, _: Rect, _: f32) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn publish(&mut self, _: &Surface) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn read(&mut self, _: &mut Surface, _: bool) -> Result<bool, RenderError3d> {
        unreachable!()
    }
    fn read_depth(&mut self, _: u64, _: &mut [u32]) -> Result<(), RenderError3d> {
        unreachable!()
    }
    fn invalidate_color(&mut self) {
        unreachable!()
    }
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
fn legacy_resident_screens_decline_borrowed_commands_by_default() {
    let cpu = Surface::new(1, 1, 0xff11_2233).unwrap();
    let top_left = Point { x: 0, y: 0 };
    let clip = Rect {
        origin: top_left,
        width: 1,
        height: 1,
    };
    let units = [0xd83d, 0xde00];
    let command = DrawCommand2d::DrawText {
        units: &units,
        top_left,
        clip,
        color: 0x8012_3456,
        font: FontSpec {
            face: FontFace2d::System,
            height: 16,
            baseline: 14,
            bold: false,
            italic: false,
            underlined: false,
        },
    };
    let screen: &mut dyn ResidentScreen = &mut CpuLayers;
    assert!(!screen.supports_2d_commands());
    assert_eq!(screen.submit_2d(&cpu, &command), Ok(false));
    assert_eq!(cpu.pixels(), &[0xff11_2233]);
}
