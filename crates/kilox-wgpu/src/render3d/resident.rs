// SPDX-License-Identifier: GPL-3.0-only
//! Working and published color for the optional native GPU screen.

mod composite;
mod draw2d;
mod fills;
mod offscreen;
mod screen;
mod text_atlas;

pub use self::screen::PublishedScreen;
pub(super) use self::screen::Screen;
pub(crate) use self::text_atlas::load_embedded_outline_slices;

use self::{
    composite::Composite,
    draw2d::{Draw2d, Prepared, SubmitOutcome},
    offscreen::OffscreenPool,
    screen::{attachment_bytes, copy_color, copy_color_into, copy_region_into, PublishedFrame},
};

use kilox_host::{
    render3d::ResidentScreen, DrawBatch3d, DrawCommand2d, ImageTransform2d, PipelineState3d, Point,
    Rect, RenderError3d, RenderTarget3d, Renderer3d, Surface, Viewport3d,
};

use super::{
    geometry,
    mipmap::{self, MipmapGenerator},
    scale::RasterSize,
    target::Attachments,
    upload_color, Gpu, WgpuRenderer3d,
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
            immediate: None,
            depth_owner: None,
            center_read: false,
            published_center: false,
            composite,
            draw2d: Draw2d::default(),
            offscreen: OffscreenPool::default(),
            fills_owner: None,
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
                if screen.fills_owner.is_none() {
                    screen.draw2d.fills.discard();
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

    fn flush_fills_into_encoder(gpu: &Gpu, screen: &mut Screen) -> Result<(), RenderError3d> {
        if screen.draw2d.fills.is_empty() {
            return Ok(());
        }
        let target = match screen.fills_owner {
            Some(owner) => screen.offscreen.get(owner),
            None => screen.working.as_ref(),
        };
        if let Some(target) = target {
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            if screen.draw2d.fills.flush_into(gpu, encoder, target)? {
                screen.fills_used = true;
            }
        } else {
            screen.draw2d.fills.discard();
        }
        screen.fills_owner = None;
        Ok(())
    }

    fn flush_fills_only(&mut self) -> Result<(), RenderError3d> {
        let needs_submit = self
            .resident
            .as_ref()
            .is_some_and(|s| !s.draw2d.fills.is_empty() && s.fills_used);
        if needs_submit {
            self.submit_batch()?;
        }
        if let Some(screen) = &mut self.resident {
            Self::flush_fills_into_encoder(&self.gpu, screen)?;
        }
        Ok(())
    }

    fn submit_batch(&mut self) -> Result<(), RenderError3d> {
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
        Self::flush_fills_into_encoder(&self.gpu, screen)?;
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
        if self
            .resident
            .as_ref()
            .is_some_and(|screen| screen.fills_owner.is_some())
        {
            self.flush_fills_only()?;
        }
        self.ensure_screen(cpu)?;
        self.run_batched(|gpu, screen| {
            let working = screen
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            screen.draw2d.submit(
                gpu,
                encoder,
                working,
                &mut screen.composite,
                &mut screen.fills_used,
                &command,
            )
        })
    }

    fn submit_offscreen_2d(
        &mut self,
        owner: u64,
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
        if self
            .resident
            .as_ref()
            .is_some_and(|screen| screen.fills_owner != Some(owner))
        {
            self.flush_fills_only()?;
        }
        {
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            if screen
                .offscreen
                .ensure(
                    &self.gpu,
                    &mut self.rescale,
                    &mut self.transfers,
                    &mut self.stats,
                    owner,
                    cpu,
                    self.screen_scale,
                )?
                .is_none()
            {
                return Ok(false);
            }
        }
        let drawn = self.run_batched(|gpu, screen| {
            let Some(target) = screen.offscreen.get(owner) else {
                return Ok(SubmitOutcome::Fallback);
            };
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            screen.draw2d.submit(
                gpu,
                encoder,
                target,
                &mut screen.composite,
                &mut screen.fills_used,
                &command,
            )
        })?;
        if drawn {
            if let Some(screen) = &mut self.resident {
                if !screen.draw2d.fills.is_empty() {
                    screen.fills_owner = Some(owner);
                }
            }
        }
        Ok(drawn)
    }

    fn compose_offscreen(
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

    fn blit_offscreen_to_screen(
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
        self.flush_fills_only()?;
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

    fn blit_offscreen_to_offscreen(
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
        self.flush_fills_only()?;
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

    fn flush_hd_game_buffer(
        &mut self,
        cpu: &Surface,
        owner: u64,
        rect: Rect,
        during_paint: bool,
    ) -> Result<bool, RenderError3d> {
        if !self.supports_2d_commands() {
            return Ok(false);
        }
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(true);
        };
        self.flush_fills_only()?;
        let has_matching = self
            .resident
            .as_ref()
            .and_then(|screen| screen.offscreen.get(owner))
            .is_some_and(|src| {
                src.size.logical.0 == size.0 && src.size.logical.1 >= area.y + area.height
            });
        if !has_matching {
            return Ok(false);
        }
        self.ensure_screen(cpu)?;
        let mut flush_now = false;
        {
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            let Some(src) = screen.offscreen.get(owner) else {
                return Ok(false);
            };
            let working = screen
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            let encoder = screen.encoder.get_or_insert_with(|| self.gpu.encoder());
            copy_region_into(encoder, src, working, area);
            if during_paint {
                if let Some(published) = &screen.published {
                    copy_region_into(encoder, src, published, area);
                    screen
                        .mipmaps
                        .record(&self.gpu, encoder, &published.color)?;
                    flush_now = true;
                }
            }
        }
        if flush_now {
            self.submit_batch()?;
        }
        Ok(true)
    }

    fn read_offscreen(&mut self, owner: u64, output: &mut Surface) -> Result<bool, RenderError3d> {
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

    fn invalidate_offscreen(&mut self, owner: u64) {
        if let Some(screen) = &mut self.resident {
            if screen.fills_owner == Some(owner) {
                screen.draw2d.fills.discard();
                screen.fills_owner = None;
            }
            screen.offscreen.remove(owner);
        }
    }

    fn retain_offscreen(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        let _ = self.submit_batch();
        if let Some(screen) = &mut self.resident {
            screen.offscreen.retain(live);
        }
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
        self.submit_batch()?;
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
        self.submit_batch()?;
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
                let mut encoder = self.gpu.encoder();
                screen
                    .mipmaps
                    .record(&self.gpu, &mut encoder, &published.color)?;
                self.gpu.checked(|| {
                    self.gpu.queue.submit([encoder.finish()]);
                })?;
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
        self.flush_fills_only()?;
        if self
            .resident
            .as_ref()
            .is_some_and(|screen| screen.composite.needs_flush())
        {
            self.submit_batch()?;
        }
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let encoder = screen.encoder.get_or_insert_with(|| self.gpu.encoder());
        screen
            .composite
            .clear(&self.gpu, encoder, working, area, color, mask)?;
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
        self.flush_fills_only()?;
        {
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
                let levels = mipmap::level_count(working.size.physical, working.size.scale);
                screen.mipmaps.invalidate();
                screen.published = Some(self.gpu.checked(|| {
                    Attachments::new_with_mips(
                        &self.gpu,
                        working.size,
                        false,
                        levels,
                        self.rescale.as_ref(),
                    )
                })?);
            }
            let published = screen
                .published
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            let encoder = screen.encoder.get_or_insert_with(|| self.gpu.encoder());
            copy_color_into(encoder, working, published);
            screen
                .mipmaps
                .record(&self.gpu, encoder, &published.color)?;
        }
        self.submit_batch()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let published = screen
            .published
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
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
            + screen.draw2d.attachment_bytes()
            + screen.offscreen.attachment_bytes();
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
            self.submit_batch()?;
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
            if screen.fills_owner.is_none() {
                screen.draw2d.fills.discard();
            }
        }
        if self
            .resident
            .as_ref()
            .is_some_and(|screen| screen.encoder.is_some())
        {
            let _ = self.submit_batch();
        }
        if let Some(screen) = &mut self.resident {
            screen.seeded = false;
        }
    }

    fn begin_3d(&mut self, cpu: &Surface, clip: Rect, depth: bool) -> Result<(), RenderError3d> {
        self.ensure_screen(cpu)?;
        self.submit_batch()?;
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
        self.submit_batch()?;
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
        self.submit_batch()?;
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
