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
