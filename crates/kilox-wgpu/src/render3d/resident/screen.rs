// SPDX-License-Identifier: GPL-3.0-only
//! Resident screen state, publication handle, and texture-copy helpers.

use std::sync::{Arc, Mutex};

use kilox_host::RenderError3d;

use super::{
    super::{geometry::Area, mipmap::MipmapGenerator, target::Attachments, Gpu, TransferStats3d},
    composite::Composite,
    draw2d::Draw2d,
    offscreen::OffscreenPool,
};

/// Presentation handle for the last completed frame on the renderer's device.
/// The frontend submits presentation on the same queue as the VM.
#[derive(Clone, Default)]
pub struct PublishedScreen {
    pub(super) latest: Arc<Mutex<Option<PublishedFrame>>>,
    pub(super) warnings: Arc<super::offscreen::PoolWarnings>,
}

pub(super) struct PublishedFrame {
    pub(super) color: wgpu::Texture,
    pub(super) transfers: TransferStats3d,
    pub(super) attachment_bytes: u64,
}

impl PublishedScreen {
    /// Returns each offscreen capacity warning once across all clones of this handle.
    pub fn take_offscreen_warning(&self) -> Option<String> {
        self.warnings.take()
    }

    pub fn transfer_stats(&self) -> Result<Option<TransferStats3d>, RenderError3d> {
        self.latest
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.transfers))
    }

    pub fn texture(&self) -> Result<Option<wgpu::Texture>, RenderError3d> {
        self.latest
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.color.clone()))
    }

    /// Logical bytes of live 3D targets and resident compositor textures at
    /// publication. Excludes driver padding, swapchain and transfer staging.
    pub fn attachment_bytes(&self) -> Result<Option<u64>, RenderError3d> {
        self.latest
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.attachment_bytes))
    }
}

pub(in crate::render3d) struct Screen {
    pub(super) frame: PublishedScreen,
    pub(in crate::render3d) working: Option<Attachments>,
    pub(super) published: Option<Attachments>,
    pub(super) seeded: bool,
    pub(super) depth_owner: Option<u64>,
    pub(super) center_read: bool,
    pub(super) published_center: bool,
    pub(super) composite: Composite,
    pub(super) draw2d: Draw2d,
    pub(super) offscreen: OffscreenPool,
    pub(super) batch_owner: Option<u64>,
    pub(super) fills_used: bool,
    pub(super) encoder: Option<wgpu::CommandEncoder>,
    pub(super) mipmaps: MipmapGenerator,
}

impl Screen {
    pub fn invalidate(&mut self) {
        self.draw2d.invalidate();
        self.batch_owner = None;
        self.fills_used = false;
        self.encoder = None;
        self.offscreen.retain(&mut self.composite, &mut |_| false);
        self.mipmaps.invalidate();
        self.seeded = false;
        self.depth_owner = None;
        self.published = None;
        if let Ok(mut frame) = self.frame.latest.lock() {
            *frame = None;
        }
    }

    pub(in crate::render3d) fn retain_sprites(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.draw2d.retain_sprites(live);
    }

    #[cfg(test)]
    pub(in crate::render3d) fn sprite_cache_uploads(&self) -> u64 {
        self.draw2d.sprite_cache_uploads()
    }

    #[cfg(test)]
    pub(in crate::render3d) fn sprite_cache_len(&self) -> usize {
        self.draw2d.sprite_cache_len()
    }

    #[cfg(test)]
    pub(in crate::render3d) fn quad_passes_recorded(&self) -> u64 {
        self.draw2d.quad_passes_recorded()
    }
}

fn rgba_material_bytes(texture: &wgpu::Texture) -> u64 {
    u64::from(texture.width()) * u64::from(texture.height()) * 4
}

pub(super) fn attachment_bytes(target: &Attachments) -> u64 {
    rgba_material_bytes(&target.color) + target.depth.as_ref().map_or(0, rgba_material_bytes)
}

pub(super) fn copy_color_into(
    encoder: &mut wgpu::CommandEncoder,
    source: &Attachments,
    dest: &Attachments,
) {
    encoder.copy_texture_to_texture(
        source.color.as_image_copy(),
        dest.color.as_image_copy(),
        source.color.size(),
    );
}

pub(super) fn copy_color(
    gpu: &Gpu,
    source: &Attachments,
    dest: &Attachments,
) -> Result<(), RenderError3d> {
    gpu.checked(|| {
        let mut encoder = gpu.encoder();
        copy_color_into(&mut encoder, source, dest);
        gpu.queue.submit([encoder.finish()]);
    })?;
    Ok(())
}

pub(super) fn copy_region_into(
    encoder: &mut wgpu::CommandEncoder,
    source: &Attachments,
    dest: &Attachments,
    logical: Area,
) {
    let physical = dest.size.scissor(logical);
    let mut src = source.color.as_image_copy();
    src.origin = wgpu::Origin3d {
        x: physical.x,
        y: physical.y,
        z: 0,
    };
    let mut dst = dest.color.as_image_copy();
    dst.origin = wgpu::Origin3d {
        x: physical.x,
        y: physical.y,
        z: 0,
    };
    encoder.copy_texture_to_texture(
        src,
        dst,
        wgpu::Extent3d {
            width: physical.width,
            height: physical.height,
            depth_or_array_layers: 1,
        },
    );
}
