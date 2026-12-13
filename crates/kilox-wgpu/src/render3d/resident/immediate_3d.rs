// SPDX-License-Identifier: GPL-3.0-only
//! Zero-copy batched immediate 3D rendering on the resident working target.

use kilox_host::{Clear3d, DrawBatch3d, PipelineState3d, Rect, RenderError3d, Surface, Viewport3d};

use super::super::{draw::DrawOwner, geometry, scale::RasterSize, WgpuRenderer3d};
use super::target;

impl WgpuRenderer3d {
    pub(super) fn clear_depth_resident(
        &mut self,
        owner: u64,
        rect: Rect,
        value: f32,
    ) -> Result<(), RenderError3d> {
        let clear_area = {
            let screen = self
                .resident
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            let Some(target) = screen
                .working
                .as_ref()
                .filter(|att| att.depth.is_some() && screen.depth_owner == Some(owner))
            else {
                return Ok(());
            };
            let size = target.size.logical;
            let viewport = Viewport3d::full(size.0, size.1);
            geometry::area(size, rect, viewport, None).map(|area| (viewport, area))
        };
        let Some((viewport, area)) = clear_area else {
            return Ok(());
        };
        self.flush_resident_3d_draws()?;
        let screen = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        if let Some(target) = screen
            .working
            .as_ref()
            .filter(|att| att.depth.is_some() && screen.depth_owner == Some(owner))
        {
            self.target_ops.clear(
                &self.gpu,
                &mut self.transfers,
                target,
                Clear3d {
                    depth: Some(value),
                    ..Default::default()
                },
                viewport,
                target.size.scissor(area),
            )?;
        }
        Ok(())
    }

    pub(super) fn read_depth_resident(
        &mut self,
        owner: u64,
        output: &mut [u32],
    ) -> Result<(), RenderError3d> {
        self.flush_pending_draws()?;
        let screen = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .filter(|att| att.depth.is_some() && screen.depth_owner == Some(owner))
            .ok_or(RenderError3d::DepthAttachmentMismatch)?;
        let gpu = &self.gpu;
        let source = if working.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(gpu, working, true, true)?
        } else {
            working
        };
        self.transfers
            .read_depth(gpu, source, output, &mut self.stats)
    }

    pub(super) fn draw_3d_resident(
        &mut self,
        cpu: &Surface,
        (owner, depth): (u64, &[u32]),
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d> {
        geometry::validate(state)?;
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, clip, state.viewport, state.scissor) else {
            return Ok(false);
        };
        let stride = size.0 as usize;
        if depth.len() < (area.y + area.height) as usize * stride
            || depth.len() > cpu.pixels().len()
            || !depth.len().is_multiple_of(stride)
        {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        // Validate adapter & attachment budget for color + depth before allocating.
        let _ = RasterSize::for_target(&self.gpu, target(size), self.screen_scale, true)?;
        self.ensure_screen(cpu)?;
        self.flush_active_draws()?;
        let has_pending_2d = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)
            .map(|screen| screen.encoder.is_some() || screen.draw2d.has_pending_batches())?;
        if has_pending_2d {
            self.submit_batch()?;
        }
        let needs_depth_seed = {
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            let working = screen
                .working
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            if working.depth.is_none() {
                working.attach_depth(&self.gpu, self.rescale.as_ref())?;
                screen.depth_owner = None;
            }
            screen.depth_owner != Some(owner)
        };
        if needs_depth_seed {
            self.flush_resident_3d_draws()?;
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            let working = screen
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            self.target_ops
                .seed(&self.gpu, &mut self.transfers, working, depth)?;
            self.stats.depth_uploads += 1;
            screen.depth_owner = Some(owner);
        }
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        self.draw
            .get_mut()
            .map_err(|_| RenderError3d::BackendFailure)?
            .record(
                DrawOwner::ResidentWorking,
                &self.gpu,
                &self.textures,
                working,
                area,
                state,
                batch,
                &mut self.stats,
            )?;
        screen.center_read = true;
        Ok(true)
    }
}
