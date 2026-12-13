// SPDX-License-Identifier: GPL-3.0-only
//! GPU attachments and the explicit transfer boundaries of Renderer3d.

use std::{sync::mpsc, time::Duration};

use kilox_host::{RenderError3d, Surface, MAX_PIXELS};

use super::{
    geometry::reserve,
    rescale::{Bindings, Rescale},
    scale::RasterSize,
    Gpu, TransferStats3d,
};

pub(super) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(super) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub(super) fn check_size(gpu: &Gpu, size: (u32, u32)) -> Result<(), RenderError3d> {
    let (w, h) = size;
    let max = gpu.device.limits().max_texture_dimension_2d;
    if w == 0 || h == 0 || w > max || h > max || u64::from(w) * u64::from(h) > MAX_PIXELS as u64 {
        return Err(RenderError3d::InvalidDimensions);
    }
    Ok(())
}

pub(super) fn extent((width, height): (u32, u32)) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

pub(super) fn texture(
    gpu: &Gpu,
    size: (u32, u32),
    levels: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    label: &str,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: extent(size),
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) fn write(
    gpu: &Gpu,
    dest: &wgpu::Texture,
    size: (u32, u32),
    mip_level: u32,
    bytes: &[u8],
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: dest,
            mip_level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: Some(size.1),
        },
        extent(size),
    );
}

pub(super) fn rgba(pixel: u32) -> [u8; 4] {
    let [a, r, g, b] = pixel.to_be_bytes();
    [r, g, b, a]
}

pub(super) struct Attachments {
    pub color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    pub depth: Option<wgpu::Texture>,
    pub depth_view: Option<wgpu::TextureView>,
    pub size: RasterSize,
    pub bindings: Option<Bindings>,
}

impl Attachments {
    pub fn new(gpu: &Gpu, size: RasterSize, depth: bool, rescale: Option<&Rescale>) -> Self {
        Self::new_with_mips(gpu, size, depth, 1, rescale)
    }

    pub fn new_with_mips(
        gpu: &Gpu,
        size: RasterSize,
        depth: bool,
        mip_levels: u32,
        rescale: Option<&Rescale>,
    ) -> Self {
        use wgpu::TextureUsages as U;
        // Fixed-function blending uses encoded byte values. The presenter
        // can sample those same bytes through an sRGB view for display.
        let color = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Kilox 3D color"),
            size: extent(size.physical),
            mip_level_count: mip_levels.max(1),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: U::RENDER_ATTACHMENT | U::COPY_SRC | U::COPY_DST | U::TEXTURE_BINDING,
            view_formats: &[crate::SOURCE_FORMAT],
        });
        let depth = depth.then(|| {
            texture(
                gpu,
                size.physical,
                1,
                DEPTH,
                U::RENDER_ATTACHMENT | U::COPY_SRC | U::TEXTURE_BINDING,
                "Kilox 3D depth",
            )
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let depth_view = depth
            .as_ref()
            .map(|tex| tex.create_view(&Default::default()));
        let bindings = rescale.map(|resolve| resolve.bind(gpu, &color_view, depth_view.as_ref()));
        Self {
            color,
            color_view,
            depth,
            depth_view,
            size,
            bindings,
        }
    }

    pub fn attach_depth(
        &mut self,
        gpu: &Gpu,
        rescale: Option<&Rescale>,
    ) -> Result<(), RenderError3d> {
        if self.depth.is_some() {
            return Ok(());
        }
        use wgpu::TextureUsages as U;
        let (depth, depth_view, bindings) = gpu.checked(|| {
            let depth = texture(
                gpu,
                self.size.physical,
                1,
                DEPTH,
                U::RENDER_ATTACHMENT | U::COPY_SRC | U::TEXTURE_BINDING,
                "Kilox 3D depth",
            );
            let depth_view = depth.create_view(&Default::default());
            let bindings =
                rescale.map(|resolve| resolve.bind(gpu, &self.color_view, Some(&depth_view)));
            (depth, depth_view, bindings)
        })?;
        self.depth = Some(depth);
        self.depth_view = Some(depth_view);
        if bindings.is_some() {
            self.bindings = bindings;
        }
        Ok(())
    }

    pub fn matches(&self, size: RasterSize, depth: bool) -> bool {
        self.size == size && self.depth.is_some() == depth
    }

    pub fn pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
        color: wgpu::LoadOp<wgpu::Color>,
        depth: wgpu::LoadOp<f32>,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Kilox 3D pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: self.depth_view.as_ref().map(|view| {
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: depth,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }
            }),
            ..Default::default()
        })
    }

    pub fn color_pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
        color: wgpu::LoadOp<wgpu::Color>,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Kilox color pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        })
    }

    pub fn color_only_pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
    ) -> wgpu::RenderPass<'a> {
        self.color_pass(encoder, wgpu::LoadOp::Clear(wgpu::Color::BLACK))
    }

    pub fn initialize(&self, gpu: &Gpu, supplied_color: bool) {
        let mut encoder = gpu.encoder();
        {
            let _pass = self.pass(
                &mut encoder,
                if supplied_color {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                },
                wgpu::LoadOp::Clear(1.0),
            );
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

#[derive(Default)]
pub(super) struct Transfers {
    bytes: Vec<u8>,
    readback: Option<wgpu::Buffer>,
}

impl Transfers {
    pub fn upload_color(
        &mut self,
        gpu: &Gpu,
        dest: &wgpu::Texture,
        src: &Surface,
    ) -> Result<(), RenderError3d> {
        self.bytes.clear();
        reserve(&mut self.bytes, src.pixels().len() * 4)?;
        for &pixel in src.pixels() {
            self.bytes.extend_from_slice(&rgba(pixel));
        }
        write(gpu, dest, src.dimensions(), 0, &self.bytes);
        Ok(())
    }

    pub fn upload_depth(
        &mut self,
        gpu: &Gpu,
        dest: &wgpu::Texture,
        size: (u32, u32),
        src: &[u32],
    ) -> Result<(), RenderError3d> {
        let len = (size.0 * size.1) as usize;
        if src.len() > len {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        self.bytes.clear();
        reserve(&mut self.bytes, len * 4)?;
        for &bits in src {
            if !(0.0..=1.0).contains(&f32::from_bits(bits)) {
                return Err(RenderError3d::DepthAttachmentMismatch);
            }
            self.bytes.extend_from_slice(&bits.to_le_bytes());
        }
        for _ in src.len()..len {
            self.bytes.extend_from_slice(&1.0f32.to_le_bytes());
        }
        write(gpu, dest, size, 0, &self.bytes);
        Ok(())
    }

    pub fn resolve(
        &mut self,
        gpu: &Gpu,
        src: &Attachments,
        output: &mut Surface,
        depth: Option<&mut [u32]>,
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        self.read(gpu, src, Some(output), depth, stats)
    }

    pub fn read_depth(
        &mut self,
        gpu: &Gpu,
        src: &Attachments,
        depth: &mut [u32],
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        self.read(gpu, src, None, Some(depth), stats)
    }

    fn read(
        &mut self,
        gpu: &Gpu,
        src: &Attachments,
        output: Option<&mut Surface>,
        depth: Option<&mut [u32]>,
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        let (width, height) = src.size.physical;
        if output
            .as_ref()
            .is_some_and(|out| out.dimensions() != (width, height))
        {
            return Err(RenderError3d::TargetMismatch);
        }
        if depth.as_ref().is_some_and(|values| {
            values.len() > width as usize * height as usize
                || !values.len().is_multiple_of(width as usize)
        }) {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let plane = u64::from(row) * u64::from(height);
        let depth_texture = if depth.is_some() {
            Some(
                src.depth
                    .as_ref()
                    .ok_or(RenderError3d::DepthAttachmentMismatch)?,
            )
        } else {
            None
        };
        let depth_offset = if output.is_some() { plane } else { 0 };
        let len = depth_offset + if depth_texture.is_some() { plane } else { 0 };
        if len > gpu.device.limits().max_buffer_size {
            return Err(RenderError3d::AllocationFailed);
        }
        let staging = match self.readback.take() {
            Some(buffer) if buffer.size() >= len => buffer,
            _ => gpu.checked(|| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Kilox logical 3D readback"),
                    size: len,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?,
        };
        // Validate the copy before touching the destination. In particular, a
        // downlevel adapter without depth copies must leave CPU attachments intact.
        let submission = gpu.checked(|| {
            let mut encoder = gpu.encoder();
            let mut copy = |texture, aspect, offset| {
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        aspect,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &staging,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset,
                            bytes_per_row: Some(row),
                            rows_per_image: Some(height),
                        },
                    },
                    extent(src.size.physical),
                )
            };
            if output.is_some() {
                copy(&src.color, wgpu::TextureAspect::All, 0);
            }
            if let Some(texture) = depth_texture {
                copy(texture, wgpu::TextureAspect::DepthOnly, depth_offset);
            }
            gpu.queue.submit([encoder.finish()])
        })?;
        let (tx, rx) = mpsc::channel();
        let slice = staging.slice(..len);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        gpu.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(|_| RenderError3d::BackendFailure)?;
        rx.try_recv()
            .map_err(|_| RenderError3d::BackendFailure)?
            .map_err(|_| RenderError3d::BackendFailure)?;
        gpu.check_live()?;
        {
            let mapped = slice.get_mapped_range();
            let width = width as usize;
            if let Some(output) = output {
                for (dst, bytes) in output
                    .pixels_mut()
                    .chunks_exact_mut(width)
                    .zip(mapped[..plane as usize].chunks_exact(row as usize))
                {
                    for (dest, &[r, g, b, a]) in dst.iter_mut().zip(bytes.as_chunks::<4>().0) {
                        *dest = u32::from_be_bytes([a, r, g, b]);
                    }
                }
                output.recompute_alpha_class();
                stats.color_readbacks += 1;
            }
            if let Some(depth) = depth {
                for (dst, bytes) in depth
                    .chunks_exact_mut(width)
                    .zip(mapped[depth_offset as usize..].chunks_exact(row as usize))
                {
                    for (dest, &texel) in dst.iter_mut().zip(bytes.as_chunks::<4>().0) {
                        *dest = u32::from_le_bytes(texel);
                    }
                }
                stats.depth_readbacks += 1;
            }
        }
        staging.unmap();
        self.readback = Some(staging);
        Ok(())
    }
}
