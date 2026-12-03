// SPDX-License-Identifier: GPL-3.0-only
//! Working and published color for the optional native GPU screen.

mod composite;
mod draw2d;
mod fills;
mod text_atlas;

use std::sync::{Arc, Mutex};

use self::{
    composite::Composite,
    draw2d::{Draw2d, Prepared},
};

use kilox_host::{
    render3d::ResidentScreen, DrawBatch3d, DrawCommand2d, PipelineState3d, Rect, RenderError3d,
    RenderTarget3d, Renderer3d, Surface, Viewport3d,
};

use super::{
    geometry, scale::RasterSize, target::Attachments, upload_color, Gpu, TransferStats3d,
    WgpuRenderer3d,
};

/// Presentation handle for the last completed frame on the renderer's device.
/// The frontend submits presentation on the same queue as the VM.
#[derive(Clone, Default)]
pub struct PublishedScreen(Arc<Mutex<Option<PublishedFrame>>>);

struct PublishedFrame {
    color: wgpu::Texture,
    transfers: TransferStats3d,
    attachment_bytes: u64,
}

impl PublishedScreen {
    pub fn transfer_stats(&self) -> Result<Option<TransferStats3d>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.transfers))
    }

    pub fn texture(&self) -> Result<Option<wgpu::Texture>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.color.clone()))
    }

    /// Logical bytes of live 3D targets and resident compositor textures at
    /// publication. Excludes driver padding, swapchain and transfer staging.
    pub fn attachment_bytes(&self) -> Result<Option<u64>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.attachment_bytes))
    }
}

pub(super) struct Screen {
    frame: PublishedScreen,
    working: Option<Attachments>,
    published: Option<Attachments>,
    seeded: bool,
    immediate: Option<Attachments>,
    depth_owner: Option<u64>,
    center_read: bool,
    published_center: bool,
    composite: Composite,
    draw2d: Draw2d,
}

impl Screen {
    pub fn invalidate(&mut self) {
        self.draw2d.fills.discard();
        self.seeded = false;
        self.depth_owner = None;
        self.published = None;
        if let Ok(mut frame) = self.frame.0.lock() {
            *frame = None;
        }
    }
}

fn rgba_material_bytes(texture: &wgpu::Texture) -> u64 {
    u64::from(texture.width()) * u64::from(texture.height()) * 4
}

fn attachment_bytes(target: &Attachments) -> u64 {
    rgba_material_bytes(&target.color) + target.depth.as_ref().map_or(0, rgba_material_bytes)
}

fn copy_color(gpu: &Gpu, source: &Attachments, dest: &Attachments) -> Result<(), RenderError3d> {
    gpu.checked(|| {
        let mut encoder = gpu.encoder();
        encoder.copy_texture_to_texture(
            source.color.as_image_copy(),
            dest.color.as_image_copy(),
            source.color.size(),
        );
        gpu.queue.submit([encoder.finish()]);
    })?;
    Ok(())
}

fn target((width, height): (u32, u32)) -> RenderTarget3d {
    RenderTarget3d::Screen { width, height }
}

impl WgpuRenderer3d {
    /// Opts in before installing this renderer in a native runtime. The host
    /// presents the returned handle and requests CPU pixels at observation boundaries.
    pub fn enable_resident_screen(&mut self) -> Result<PublishedScreen, RenderError3d> {
        if let Some(screen) = &self.resident {
            return Ok(screen.frame.clone());
        }
        if cfg!(target_arch = "wasm32") {
            return Err(RenderError3d::BackendFailure);
        }
        let frame = PublishedScreen::default();
        let composite = self.gpu.checked(|| Composite::new(&self.gpu))?;
        self.resident = Some(Screen {
            frame: frame.clone(),
            working: None,
            published: None,
            seeded: false,
            immediate: None,
            depth_owner: None,
            center_read: false,
            published_center: false,
            composite,
            draw2d: Draw2d::default(),
        });
        Ok(frame)
    }

    fn ensure_screen(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        let resident = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let size = RasterSize::for_target(
            &self.gpu,
            target(cpu.dimensions()),
            self.screen_scale,
            false,
        )?;
        if resident
            .working
            .as_ref()
            .is_none_or(|raster| raster.size != size)
        {
            resident.draw2d.fills.discard();
            resident.working = Some(
                self.gpu
                    .checked(|| Attachments::new(&self.gpu, size, false, self.rescale.as_ref()))?,
            );
            resident.seeded = false;
        }
        if !resident.seeded {
            let working = resident
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            upload_color(
                &self.gpu,
                &mut self.rescale,
                &mut self.transfers,
                working,
                cpu,
                false,
            )?;
            resident.seeded = true;
            resident.center_read = false;
            self.stats.color_uploads += 1;
        }
        Ok(())
    }

    fn flush_2d(&mut self) -> Result<(), RenderError3d> {
        if let Some(screen) = &mut self.resident {
            if let Some(working) = &screen.working {
                screen.draw2d.fills.flush(&self.gpu, working)?;
            }
        }
        Ok(())
    }
}

impl ResidentScreen for WgpuRenderer3d {
    fn supports_2d_commands(&self) -> bool {
        self.screen_scale > 1
    }

    fn submit_2d(
        &mut self,
        cpu: &Surface,
        command: &DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        if !self.supports_2d_commands() {
            return Ok(false);
        }
        let Some(command) = Prepared::new(cpu.dimensions(), *command)? else {
            return Ok(false);
        };
        if matches!(command, Prepared::Empty) {
            return Ok(true);
        }
        self.ensure_screen(cpu)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .draw2d
            .submit(&self.gpu, working, &mut screen.composite, command)
    }

    fn compose(&mut self, cpu: &Surface, layer: &Surface, rect: Rect) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        if layer.dimensions().0 != size.0 || layer.dimensions().1 < area.y + area.height {
            return Err(RenderError3d::TargetMismatch);
        }
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .layer(&self.gpu, working, layer, area, false)?;
        self.stats.color_uploads += 1;
        Ok(())
    }

    fn flush_game_buffer(
        &mut self,
        cpu: &Surface,
        buffer: &Surface,
        rect: Rect,
        during_paint: bool,
    ) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        if buffer.dimensions().0 != size.0 || buffer.dimensions().1 < area.y + area.height {
            return Err(RenderError3d::TargetMismatch);
        }
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .layer(&self.gpu, working, buffer, area, true)?;
        self.stats.color_uploads += 1;
        if during_paint {
            if let Some(published) = &screen.published {
                screen
                    .composite
                    .layer(&self.gpu, published, buffer, area, true)?;
                self.stats.color_uploads += 1;
            }
        }
        Ok(())
    }

    fn clear_color(
        &mut self,
        cpu: &Surface,
        rect: Rect,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .clear(&self.gpu, working, area, color, mask)?;
        Ok(())
    }

    fn clear_depth(&mut self, owner: u64, rect: Rect, value: f32) -> Result<(), RenderError3d> {
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        if let Some(target) = screen
            .immediate
            .as_ref()
            .filter(|_| screen.depth_owner == Some(owner))
        {
            let size = target.size.logical;
            let viewport = Viewport3d::full(size.0, size.1);
            if let Some(area) = geometry::area(size, rect, viewport, None) {
                self.target_ops.clear(
                    &self.gpu,
                    &mut self.transfers,
                    target,
                    kilox_host::Clear3d {
                        depth: Some(value),
                        ..Default::default()
                    },
                    viewport,
                    target.size.scissor(area),
                )?;
            }
        }
        Ok(())
    }

    fn publish(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        if screen
            .published
            .as_ref()
            .is_none_or(|raster| raster.size != working.size)
        {
            screen.published = Some(self.gpu.checked(|| {
                Attachments::new(&self.gpu, working.size, false, self.rescale.as_ref())
            })?);
        }
        let published = screen
            .published
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        copy_color(&self.gpu, working, published)?;
        screen.published_center = screen.center_read;
        let bytes = [
            screen.working.as_ref(),
            Some(published),
            screen.immediate.as_ref(),
            self.active.as_ref().map(|pass| &pass.attachments),
            self.reusable.as_ref().map(|(_, attachments)| attachments),
            self.immediate.as_ref().map(|(_, attachments)| attachments),
        ]
        .into_iter()
        .flatten()
        .map(attachment_bytes)
        .sum::<u64>()
            + screen.composite.attachment_bytes()
            + screen.draw2d.attachment_bytes();
        *screen
            .frame
            .0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)? = Some(PublishedFrame {
            color: published.color.clone(),
            transfers: self.stats,
            attachment_bytes: bytes,
        });
        Ok(())
    }

    fn read(&mut self, output: &mut Surface, published: bool) -> Result<bool, RenderError3d> {
        if !published {
            self.flush_2d()?;
        }
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let raster = if published {
            screen.published.as_ref()
        } else {
            screen.working.as_ref().filter(|_| screen.seeded)
        };
        let Some(raster) = raster else {
            return Ok(false);
        };
        let raster = if raster.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(
                    &self.gpu,
                    raster,
                    if published {
                        screen.published_center
                    } else {
                        screen.center_read
                    },
                    false,
                )?
        } else {
            raster
        };
        self.transfers
            .resolve(&self.gpu, raster, output, None, &mut self.stats)?;
        Ok(true)
    }

    fn read_depth(&mut self, owner: u64, output: &mut [u32]) -> Result<(), RenderError3d> {
        let screen = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let immediate = screen
            .immediate
            .as_ref()
            .filter(|_| screen.depth_owner == Some(owner))
            .ok_or(RenderError3d::DepthAttachmentMismatch)?;
        let gpu = &self.gpu;
        let source = if immediate.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(gpu, immediate, true, true)?
        } else {
            immediate
        };
        self.transfers
            .read_depth(gpu, source, output, &mut self.stats)
    }

    fn invalidate_color(&mut self) {
        if let Some(screen) = &mut self.resident {
            screen.draw2d.fills.discard();
            screen.seeded = false;
        }
    }

    fn begin_3d(&mut self, cpu: &Surface, clip: Rect, depth: bool) -> Result<(), RenderError3d> {
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        self.begin_target(target(cpu.dimensions()), clip, depth, None)?;
        let source = self
            .resident
            .as_ref()
            .and_then(|screen| screen.working.as_ref())
            .ok_or(RenderError3d::BackendFailure)?;
        let dest = &self
            .active
            .as_ref()
            .ok_or(RenderError3d::NoActiveTarget)?
            .attachments;
        if let Err(error) = copy_color(&self.gpu, source, dest) {
            self.active = None;
            return Err(error);
        }
        Ok(())
    }

    fn end_3d(&mut self, id: RenderTarget3d) -> Result<(), RenderError3d> {
        self.flush_2d()?;
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if pass.id != id {
            return Err(RenderError3d::TargetMismatch);
        }
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let dest = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .opaque_copy(&self.gpu, &pass.attachments, dest)?;
        screen.center_read = false;
        self.end_target(id, None)
    }

    fn draw_3d(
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
        self.ensure_screen(cpu)?;
        self.flush_2d()?;
        let gpu = &self.gpu;
        let raster = RasterSize::for_target(gpu, target(size), self.screen_scale, true)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        if screen
            .immediate
            .as_ref()
            .is_none_or(|att| att.size != raster)
        {
            screen.immediate =
                Some(gpu.checked(|| Attachments::new(gpu, raster, true, self.rescale.as_ref()))?);
            screen.depth_owner = None;
        }
        let immediate = screen
            .immediate
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        copy_color(gpu, working, immediate)?;
        if screen.depth_owner != Some(owner) {
            self.target_ops
                .seed(gpu, &mut self.transfers, immediate, depth)?;
            self.stats.depth_uploads += 1;
            screen.depth_owner = Some(owner);
        }
        self.draw.render(
            gpu,
            &self.textures,
            immediate,
            area,
            state,
            batch,
            &mut self.stats,
        )?;
        copy_color(gpu, immediate, working)?;
        screen.center_read = true;
        Ok(true)
    }
}
