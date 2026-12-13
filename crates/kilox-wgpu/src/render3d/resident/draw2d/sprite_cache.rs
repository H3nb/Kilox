// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, deterministic LRU GPU texture cache for static 2D sprites.

use std::collections::BTreeMap;

use kilox_host::{RenderError3d, Surface, SurfaceAlpha};

use super::super::super::{
    geometry,
    target::{self, COLOR},
    Gpu,
};

pub(super) const MAX_SPRITE_ENTRIES: usize = 256;
pub(super) const MAX_SPRITE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Default)]
pub(super) struct SpriteCache {
    entries: BTreeMap<u64, SpriteEntry>,
    total_bytes: u64,
    clock: u64,
    bytes: Vec<u8>,
    #[cfg(test)]
    uploads: u64,
}

pub(super) struct SpriteEntry {
    pub(super) revision: u64,
    pub(super) size: (u32, u32),
    pub(super) alpha: SurfaceAlpha,
    pub(super) texture: wgpu::Texture,
    pub(super) quad_binding: Option<wgpu::BindGroup>,
    bytes: u64,
    last_used: u64,
}

impl SpriteCache {
    pub(super) fn attachment_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
        self.clock = 0;
    }

    pub(super) fn remove(&mut self, owner: u64) {
        if let Some(entry) = self.entries.remove(&owner) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        }
    }

    pub(super) fn retain(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        let mut retained = 0u64;
        self.entries.retain(|&owner, entry| {
            let keep = live(owner);
            if keep {
                retained += entry.bytes;
            }
            keep
        });
        self.total_bytes = retained;
    }

    #[cfg(test)]
    pub(in crate::render3d) fn uploads(&self) -> u64 {
        self.uploads
    }

    #[cfg(test)]
    pub(in crate::render3d) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns a cached GPU texture for `(owner, revision)`, uploading `surface`
    /// once on miss or revision change. Returns `Ok(None)` when the image does
    /// not fit within texture limits or the cache byte budget.
    pub(super) fn get_or_upload(
        &mut self,
        gpu: &Gpu,
        owner: u64,
        revision: u64,
        surface: &Surface,
    ) -> Result<Option<&mut SpriteEntry>, RenderError3d> {
        let (width, height) = surface.dimensions();
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max_dim || height > max_dim {
            return Ok(None);
        }
        let entry_bytes = u64::from(width) * u64::from(height) * 4;
        if entry_bytes > MAX_SPRITE_BYTES {
            return Ok(None);
        }

        let hit = self
            .entries
            .get(&owner)
            .is_some_and(|entry| entry.revision == revision && entry.size == (width, height));
        if hit {
            self.clock = self.clock.wrapping_add(1);
            let tick = self.clock;
            if let Some(entry) = self.entries.get_mut(&owner) {
                entry.last_used = tick;
            }
        } else {
            // Drop stale revision/dimensions without mutating the old texture in-place
            // so any command already recorded in the active CommandEncoder stays intact.
            self.remove(owner);
            self.evict_for(entry_bytes);

            let alpha = self.encode_rgba(surface)?;
            let texture = gpu.checked(|| {
                target::texture(
                    gpu,
                    (width, height),
                    1,
                    COLOR,
                    wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    "Kilox resident static sprite",
                )
            })?;
            gpu.queue.write_texture(
                texture.as_image_copy(),
                &self.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                target::extent((width, height)),
            );

            self.clock = self.clock.wrapping_add(1);
            self.total_bytes += entry_bytes;
            #[cfg(test)]
            {
                self.uploads += 1;
            }
            self.entries.insert(
                owner,
                SpriteEntry {
                    revision,
                    size: (width, height),
                    alpha,
                    texture,
                    quad_binding: None,
                    bytes: entry_bytes,
                    last_used: self.clock,
                },
            );
        }
        Ok(self.entries.get_mut(&owner))
    }

    fn evict_for(&mut self, incoming_bytes: u64) {
        while self.entries.len() >= MAX_SPRITE_ENTRIES
            || self.total_bytes.saturating_add(incoming_bytes) > MAX_SPRITE_BYTES
        {
            let Some((&victim, _)) = self
                .entries
                .iter()
                .min_by_key(|(&owner, entry)| (entry.last_used, owner))
            else {
                break;
            };
            self.remove(victim);
        }
    }

    fn encode_rgba(&mut self, surface: &Surface) -> Result<SurfaceAlpha, RenderError3d> {
        let pixels = surface.pixels();
        self.bytes.clear();
        geometry::reserve(&mut self.bytes, pixels.len() * 4)?;
        if surface.alpha_class() == SurfaceAlpha::Opaque {
            for &pixel in pixels {
                self.bytes.extend_from_slice(&target::rgba(pixel));
            }
            return Ok(SurfaceAlpha::Opaque);
        }
        let mut has_zero = false;
        let mut has_fractional = false;
        for &pixel in pixels {
            let rgba = target::rgba(pixel);
            let a = rgba[3];
            has_zero |= a == 0;
            has_fractional |= a != 0 && a != 255;
            self.bytes.extend_from_slice(&rgba);
        }
        Ok(if has_fractional {
            SurfaceAlpha::Translucent
        } else if has_zero {
            SurfaceAlpha::BinaryAlpha
        } else {
            SurfaceAlpha::Opaque
        })
    }
}
