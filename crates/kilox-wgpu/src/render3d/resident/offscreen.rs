// SPDX-License-Identifier: GPL-3.0-only
//! Bounded GPU HD mirrors for mutable offscreen images and GameCanvas buffers.

use std::collections::BTreeMap;

use kilox_host::{RenderError3d, RenderTarget3d, Surface};

use super::super::{
    rescale::Rescale,
    scale::RasterSize,
    target::{Attachments, Transfers},
    upload_color, Gpu, TransferStats3d,
};

const MAX_SURFACES: usize = 16;
const MAX_OFFSCREEN_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Default)]
pub(super) struct OffscreenPool {
    entries: BTreeMap<u64, Entry>,
    total_bytes: u64,
}

struct Entry {
    attachments: Attachments,
    bytes: u64,
}

impl OffscreenPool {
    pub(super) fn get(&self, owner: u64) -> Option<&Attachments> {
        self.entries.get(&owner).map(|entry| &entry.attachments)
    }

    pub(super) fn attachment_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    pub(super) fn remove(&mut self, owner: u64) {
        if let Some(entry) = self.entries.remove(&owner) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        }
    }

    pub(super) fn retain(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        let mut retained_bytes = 0u64;
        self.entries.retain(|&owner, entry| {
            let keep = live(owner);
            if keep {
                retained_bytes += entry.bytes;
            }
            keep
        });
        self.total_bytes = retained_bytes;
    }

    /// Ensures a mutable offscreen image has an HD GPU mirror seeded from `cpu`.
    /// Returns `Ok(None)` when the image exceeds scale/texture limits or the
    /// bounded pool budget, letting the caller stay safely on the 1x CPU surface
    /// without ever losing pixels from other resident images.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ensure(
        &mut self,
        gpu: &Gpu,
        rescale: &mut Option<Rescale>,
        transfers: &mut Transfers,
        stats: &mut TransferStats3d,
        owner: u64,
        cpu: &Surface,
        scale: u32,
    ) -> Result<Option<&Attachments>, RenderError3d> {
        let (width, height) = cpu.dimensions();
        let Ok(size) =
            RasterSize::for_target(gpu, RenderTarget3d::Screen { width, height }, scale, false)
        else {
            return Ok(None);
        };
        if let Some(matches) = self
            .entries
            .get(&owner)
            .map(|entry| entry.attachments.size == size)
        {
            if matches {
                return Ok(self.entries.get(&owner).map(|entry| &entry.attachments));
            }
            self.remove(owner);
        }
        let bytes = u64::from(size.physical.0) * u64::from(size.physical.1) * 4;
        if self.entries.len() >= MAX_SURFACES
            || self.total_bytes.saturating_add(bytes) > MAX_OFFSCREEN_BYTES
        {
            return Ok(None);
        }
        let attachments = gpu.checked(|| Attachments::new(gpu, size, false, rescale.as_ref()))?;
        upload_color(gpu, rescale, transfers, &attachments, cpu, false)?;
        stats.color_uploads += 1;
        self.total_bytes += bytes;
        self.entries.insert(owner, Entry { attachments, bytes });
        Ok(self.entries.get(&owner).map(|entry| &entry.attachments))
    }
}

pub(super) fn copy_within_hd(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    target: &Attachments,
    composite: &mut super::composite::Composite,
    source: kilox_host::Rect,
    dest_origin: kilox_host::Point,
) -> Result<(), RenderError3d> {
    if source.width == 0 || source.height == 0 {
        return Ok(());
    }
    let scale = target.size.scale;
    let extent = wgpu::Extent3d {
        width: source.width.saturating_mul(scale),
        height: source.height.saturating_mul(scale),
        depth_or_array_layers: 1,
    };
    let (Ok(sx), Ok(sy), Ok(dx), Ok(dy)) = (
        u32::try_from(source.origin.x),
        u32::try_from(source.origin.y),
        u32::try_from(dest_origin.x),
        u32::try_from(dest_origin.y),
    ) else {
        return Ok(());
    };
    let (pw, ph) = target.size.physical;
    let src_x = sx.saturating_mul(scale);
    let src_y = sy.saturating_mul(scale);
    let dst_x = dx.saturating_mul(scale);
    let dst_y = dy.saturating_mul(scale);
    if src_x + extent.width > pw
        || src_y + extent.height > ph
        || dst_x + extent.width > pw
        || dst_y + extent.height > ph
    {
        return Ok(());
    }
    let scratch = composite.destination(gpu, target.size)?.clone();
    let mut from_src = target.color.as_image_copy();
    from_src.origin = wgpu::Origin3d {
        x: src_x,
        y: src_y,
        z: 0,
    };
    encoder.copy_texture_to_texture(from_src, scratch.as_image_copy(), extent);
    let mut to_dst = target.color.as_image_copy();
    to_dst.origin = wgpu::Origin3d {
        x: dst_x,
        y: dst_y,
        z: 0,
    };
    encoder.copy_texture_to_texture(scratch.as_image_copy(), to_dst, extent);
    Ok(())
}

pub(super) fn snapshot_full_for_self_blit(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    target: &Attachments,
    composite: &mut super::composite::Composite,
) -> Result<wgpu::Texture, RenderError3d> {
    let scratch = composite.destination(gpu, target.size)?.clone();
    let extent = wgpu::Extent3d {
        width: target.size.physical.0,
        height: target.size.physical.1,
        depth_or_array_layers: 1,
    };
    encoder.copy_texture_to_texture(
        target.color.as_image_copy(),
        scratch.as_image_copy(),
        extent,
    );
    Ok(scratch)
}

impl super::super::WgpuRenderer3d {
    pub(super) fn copy_offscreen_area_hd(
        &mut self,
        owner: u64,
        source: kilox_host::Rect,
        dest_origin: kilox_host::Point,
    ) -> Result<bool, RenderError3d> {
        use kilox_host::render3d::ResidentScreen;
        if !self.supports_2d_commands() {
            return Ok(false);
        }
        self.flush_resident_3d_draws()?;
        self.flush_2d_batches()?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let Some(target) = screen.offscreen.get(owner) else {
            return Ok(false);
        };
        let encoder = screen.encoder.get_or_insert_with(|| self.gpu.encoder());
        copy_within_hd(
            &self.gpu,
            encoder,
            target,
            &mut screen.composite,
            source,
            dest_origin,
        )?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn blit_offscreen_to_offscreen_hd(
        &mut self,
        dst_owner: u64,
        dst_cpu: &Surface,
        src_owner: u64,
        source_rect: kilox_host::Rect,
        transform: kilox_host::ImageTransform2d,
        top_left: kilox_host::Point,
        clip: kilox_host::Rect,
    ) -> Result<bool, RenderError3d> {
        use kilox_host::render3d::ResidentScreen;
        if !self.supports_2d_commands() {
            return Ok(false);
        }
        self.flush_resident_3d_draws()?;
        self.flush_2d_batches()?;
        let self_blit = dst_owner == src_owner;
        {
            let screen = self
                .resident
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?;
            if screen.offscreen.get(src_owner).is_none() {
                return Ok(false);
            }
            if !self_blit
                && screen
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
            let Some(dst) = screen.offscreen.get(dst_owner) else {
                return Ok(super::draw2d::SubmitOutcome::Fallback);
            };
            let encoder = screen.encoder.get_or_insert_with(|| gpu.encoder());
            let (src_tex, src_logical) = if self_blit {
                let tex = snapshot_full_for_self_blit(gpu, encoder, dst, &mut screen.composite)?;
                (tex, dst.size.logical)
            } else {
                let Some(src) = screen.offscreen.get(src_owner) else {
                    return Ok(super::draw2d::SubmitOutcome::Fallback);
                };
                (src.color.clone(), src.size.logical)
            };
            screen.draw2d.blit_hd(
                gpu,
                encoder,
                dst,
                &mut screen.composite,
                &src_tex,
                src_logical,
                source_rect,
                transform,
                top_left,
                clip,
            )
        })
    }
}
