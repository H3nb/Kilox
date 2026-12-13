// SPDX-License-Identifier: GPL-3.0-only
//! Working and published color for the optional native GPU screen.

mod composite;
mod draw2d;
mod fills;
mod immediate_3d;
mod offscreen;
mod screen;
mod screen_impl;
mod text_atlas;

pub use self::screen::PublishedScreen;
pub(super) use self::screen::Screen;
pub(crate) use self::text_atlas::load_embedded_outline_slices;

use self::{
    composite::Composite,
    draw2d::{Draw2d, SubmitOutcome},
    offscreen::OffscreenPool,
};

use kilox_host::{
    render3d::ResidentScreen, ImageTransform2d, Point, Rect, RenderError3d, RenderTarget3d,
    Surface, Viewport3d,
};

use super::{
    geometry, mipmap::MipmapGenerator, scale::RasterSize, target::Attachments, upload_color, Gpu,
    WgpuRenderer3d,
};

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
        let mipmaps = self.gpu.checked(|| MipmapGenerator::new(&self.gpu))?;
        self.resident = Some(Screen {
            frame: frame.clone(),
            working: None,
            published: None,
            seeded: false,
            depth_owner: None,
            center_read: false,
            published_center: false,
            composite,
            draw2d: Draw2d::default(),
            offscreen: OffscreenPool::default(),
            batch_owner: None,
            fills_used: false,
            encoder: None,
            mipmaps,
        });
        Ok(frame)
    }

    fn ensure_screen(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        let size = RasterSize::for_target(
            &self.gpu,
            target(cpu.dimensions()),
            self.screen_scale,
            false,
        )?;
        let needs_recreate = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?
            .working
            .as_ref()
            .is_none_or(|raster| raster.size != size);
        let needs_seed = needs_recreate
            || !self
                .resident
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?
                .seeded;
        if needs_recreate {
            if let Some(screen) = &mut self.resident {
                if screen.batch_owner.is_none() {
                    screen.draw2d.discard_pending_batches();
                }
            }
        }
        if needs_seed {
            self.submit_batch()?;
        }
        let resident = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        if needs_recreate {
            resident.working = Some(
                self.gpu
                    .checked(|| Attachments::new(&self.gpu, size, false, self.rescale.as_ref()))?,
            );
            resident.seeded = false;
            resident.depth_owner = None;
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

    fn flush_2d_batches_into_encoder(gpu: &Gpu, screen: &mut Screen) -> Result<(), RenderError3d> {
        if !screen.draw2d.has_pending_batches() {
            return Ok(());
        }
        let target = match screen.batch_owner {
            Some(owner) => screen.offscreen.get(owner),
            None => screen.working.as_ref(),
        };
        if let Some(target) = target {
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            if screen.draw2d.fills.flush_into(gpu, encoder, target)? {
                screen.fills_used = true;
            }
            screen.draw2d.flush_quads_into(gpu, encoder, target)?;
        } else {
            screen.draw2d.discard_pending_batches();
        }
        screen.batch_owner = None;
        Ok(())
    }

    fn flush_2d_batches(&mut self) -> Result<(), RenderError3d> {
        let needs_submit = self
            .resident
            .as_ref()
            .is_some_and(|s| !s.draw2d.fills.is_empty() && s.fills_used);
        if needs_submit {
            self.submit_batch()?;
        }
        if let Some(screen) = &mut self.resident {
            Self::flush_2d_batches_into_encoder(&self.gpu, screen)?;
        }
        Ok(())
    }

    pub(super) fn submit_batch(&mut self) -> Result<(), RenderError3d> {
        self.flush_pending_draws()?;
        let Some(screen) = &mut self.resident else {
            return Ok(());
        };
        if !screen.draw2d.fills.is_empty() && screen.fills_used {
            // Flush prior encoder first so Fills buffers are not overwritten in-flight.
            screen.composite.upload_pending(&self.gpu);
            screen.draw2d.upload_pending(&self.gpu);
            if let Some(encoder) = screen.encoder.take() {
                self.gpu.checked(|| {
                    self.gpu.queue.submit([encoder.finish()]);
                })?;
            }
            screen.fills_used = false;
        }
        Self::flush_2d_batches_into_encoder(&self.gpu, screen)?;
        screen.composite.upload_pending(&self.gpu);
        screen.draw2d.upload_pending(&self.gpu);
        if let Some(encoder) = screen.encoder.take() {
            self.gpu.checked(|| {
                self.gpu.queue.submit([encoder.finish()]);
            })?;
        }
        screen.fills_used = false;
        Ok(())
    }

    fn run_batched(
        &mut self,
        mut record: impl FnMut(&Gpu, &mut Screen) -> Result<SubmitOutcome, RenderError3d>,
    ) -> Result<bool, RenderError3d> {
        for attempt in 0..2 {
            let outcome = {
                let screen = self
                    .resident
                    .as_mut()
                    .ok_or(RenderError3d::BackendFailure)?;
                record(&self.gpu, screen)?
            };
            match outcome {
                SubmitOutcome::Drawn => return Ok(true),
                SubmitOutcome::Fallback => return Ok(false),
                SubmitOutcome::NeedsFlush if attempt == 0 => self.submit_batch()?,
                SubmitOutcome::NeedsFlush => return Ok(false),
            }
        }
        Ok(false)
    }
    fn compose_offscreen_hd(
        &mut self,
        owner: u64,
        cpu: &Surface,
        layer: &Surface,
        rect: Rect,
    ) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        if layer.dimensions().0 != size.0 || layer.dimensions().1 < area.y + area.height {
            return Err(RenderError3d::TargetMismatch);
        }
        self.submit_batch()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let Some(target) = screen.offscreen.get(owner) else {
            return Ok(());
        };
        screen
            .composite
            .layer(&self.gpu, target, layer, area, false)?;
        self.stats.color_uploads += 1;
        Ok(())
    }

    fn blit_offscreen_to_screen_hd(
        &mut self,
        cpu: &Surface,
        source_owner: u64,
        source_rect: Rect,
        transform: ImageTransform2d,
        top_left: Point,
        clip: Rect,
    ) -> Result<bool, RenderError3d> {
        if !self.supports_2d_commands() {
            return Ok(false);
        }
        self.flush_resident_3d_draws()?;
        self.flush_2d_batches()?;
        if self
            .resident
            .as_ref()
            .and_then(|screen| screen.offscreen.get(source_owner))
            .is_none()
        {
            return Ok(false);
        }
        self.ensure_screen(cpu)?;
        self.run_batched(|gpu, screen| {
            let Some(src) = screen.offscreen.get(source_owner) else {
                return Ok(SubmitOutcome::Fallback);
            };
            let working = screen
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            screen.draw2d.blit_hd(
                gpu,
                encoder,
                working,
                &mut screen.composite,
                &src.color,
                src.size.logical,
                source_rect,
                transform,
                top_left,
                clip,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_offscreen_to_offscreen_hd(
        &mut self,
        dst_owner: u64,
        dst_cpu: &Surface,
        src_owner: u64,
        source_rect: Rect,
        transform: ImageTransform2d,
        top_left: Point,
        clip: Rect,
    ) -> Result<bool, RenderError3d> {
        if !self.supports_2d_commands() || dst_owner == src_owner {
            return Ok(false);
        }
        self.flush_resident_3d_draws()?;
        self.flush_2d_batches()?;
        {
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            if screen.offscreen.get(src_owner).is_none() {
                return Ok(false);
            }
            if screen
                .offscreen
                .ensure(
                    &self.gpu,
                    &mut self.rescale,
                    &mut self.transfers,
                    &mut self.stats,
                    dst_owner,
                    dst_cpu,
                    self.screen_scale,
                )?
                .is_none()
            {
                return Ok(false);
            }
        }
        self.run_batched(|gpu, screen| {
            let Some(src) = screen.offscreen.get(src_owner) else {
                return Ok(SubmitOutcome::Fallback);
            };
            let Some(dst) = screen.offscreen.get(dst_owner) else {
                return Ok(SubmitOutcome::Fallback);
            };
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            screen.draw2d.blit_hd(
                gpu,
                encoder,
                dst,
                &mut screen.composite,
                &src.color,
                src.size.logical,
                source_rect,
                transform,
                top_left,
                clip,
            )
        })
    }

    fn read_offscreen_hd(
        &mut self,
        owner: u64,
        output: &mut Surface,
    ) -> Result<bool, RenderError3d> {
        self.submit_batch()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let Some(raster) = screen.offscreen.get(owner) else {
            return Ok(false);
        };
        let reduced = if raster.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(&self.gpu, raster, false, false)?
        } else {
            raster
        };
        self.transfers
            .resolve(&self.gpu, reduced, output, None, &mut self.stats)?;
        Ok(true)
    }
}
