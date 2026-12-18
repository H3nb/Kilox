// SPDX-License-Identifier: GPL-3.0-only
//! Bounded GPU HD mirrors for mutable offscreen images and GameCanvas buffers.

use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use kilox_host::{RenderError3d, RenderTarget3d, Surface};

use super::super::{
    rescale::Rescale,
    scale::RasterSize,
    target::{Attachments, Transfers},
    upload_color, Gpu, TransferStats3d,
};
use super::composite::Composite;

const MAX_SURFACES: usize = 16;
const DEFAULT_POOL_BYTES: u64 = 256 * 1024 * 1024;
// Four 240x320 RGBA8 mirrors at 16x. See the resident memory measurements in docs/benchmarks.md.
const DISCRETE_POOL_BYTES: u64 = 300 * 1024 * 1024;

// Each reason goes from zero to its limit, then to DELIVERED. Host polling
// never blocks the draw path, including when several frames pass between polls.
#[derive(Default)]
pub(super) struct PoolWarnings {
    slots: AtomicUsize,
    mib: AtomicUsize,
}

impl PoolWarnings {
    const DELIVERED: usize = usize::MAX;

    fn report(reason: &AtomicUsize, limit: usize) {
        if reason.load(Ordering::Relaxed) == 0 {
            reason.store(limit, Ordering::Relaxed);
        }
    }

    pub(super) fn take(&self) -> Option<String> {
        for (reason, unit) in [(&self.slots, "images"), (&self.mib, "MiB")] {
            let limit = reason.load(Ordering::Relaxed);
            if limit != 0
                && limit != Self::DELIVERED
                && reason
                    .compare_exchange(limit, Self::DELIVERED, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                return Some(format!(
                    "HD offscreen limit ({limit} {unit}). Using 1x CPU rendering for this image."
                ));
            }
        }
        None
    }
}

pub(super) struct OffscreenPool {
    pub(super) warnings: Arc<PoolWarnings>,
    limit_bytes: u64,
    entries: BTreeMap<u64, Entry>,
    total_bytes: u64,
}

struct Entry {
    attachments: Attachments,
    bytes: u64,
}

impl OffscreenPool {
    pub(super) fn new(device_type: wgpu::DeviceType) -> Self {
        Self {
            limit_bytes: if device_type == wgpu::DeviceType::DiscreteGpu {
                DISCRETE_POOL_BYTES
            } else {
                DEFAULT_POOL_BYTES
            },
            warnings: Arc::default(),
            entries: BTreeMap::new(),
            total_bytes: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn set_test_budget(&mut self, bytes: u64) {
        self.limit_bytes = bytes;
    }

    pub(super) fn can_fit(&self, bytes: u64) -> bool {
        self.entries.len() < MAX_SURFACES
            && bytes <= self.limit_bytes.saturating_sub(self.total_bytes)
    }

    pub(super) fn get(&self, owner: u64) -> Option<&Attachments> {
        self.entries.get(&owner).map(|entry| &entry.attachments)
    }

    pub(super) fn attachment_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub(super) fn remove(&mut self, owner: u64, composite: &mut Composite) {
        if let Some(entry) = self.entries.remove(&owner) {
            composite.forget_source(&entry.attachments.color);
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        }
    }

    pub(super) fn retain(&mut self, composite: &mut Composite, live: &mut dyn FnMut(u64) -> bool) {
        let mut retained_bytes = 0u64;
        self.entries.retain(|&owner, entry| {
            let keep = live(owner);
            if keep {
                retained_bytes += entry.bytes;
            } else {
                composite.forget_source(&entry.attachments.color);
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
        composite: &mut Composite,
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
            self.remove(owner, composite);
        }
        let bytes = u64::from(size.physical.0) * u64::from(size.physical.1) * 4;
        if !self.can_fit(bytes) {
            if self.entries.len() >= MAX_SURFACES {
                PoolWarnings::report(&self.warnings.slots, MAX_SURFACES);
            } else {
                PoolWarnings::report(
                    &self.warnings.mib,
                    (self.limit_bytes / (1024 * 1024)) as usize,
                );
            }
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
                        &mut screen.composite,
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
            let Some(src) = screen.offscreen.get(src_owner) else {
                return Ok(super::draw2d::SubmitOutcome::Fallback);
            };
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
}
