// SPDX-License-Identifier: GPL-3.0-only
//! Straight-ARGB composition into the resident GPU screen with dynamic-offset batching.

use std::num::NonZeroU64;

use kilox_host::{RenderError3d, Surface};

use super::super::{
    geometry::{self, Area},
    scale::RasterSize,
    target::{self, Attachments, COLOR},
    Gpu,
};

const RING_STRIDE: usize = 256;
const RING_SLOTS: usize = 256;
const RING_BYTES: usize = RING_STRIDE * RING_SLOTS;

pub(super) struct Composite {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    params_staging: Vec<u8>,
    slot_count: usize,
    scratch: Option<Scratch>,
    source_cache: Option<(wgpu::Texture, wgpu::BindGroup)>,
    bytes: Vec<u8>,
}

pub(super) struct Scratch {
    overlay: wgpu::Texture,
    previous: wgpu::Texture,
    previous_view: wgpu::TextureView,
    binding: wgpu::BindGroup,
}

impl Composite {
    pub(super) fn new(gpu: &Gpu) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox screen compositing"),
                source: wgpu::ShaderSource::Wgsl(
                    concat!(
                        include_str!("source_over.wgsl"),
                        include_str!("shapes.wgsl"),
                        include_str!("../resident.wgsl"),
                    )
                    .into(),
                ),
            });
        let bind_group_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Kilox screen composite layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: true,
                                min_binding_size: NonZeroU64::new(64),
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                    ],
                });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Kilox screen composite pipeline layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox screen compositing"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox screen composite parameters ring"),
            size: RING_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            bind_group_layout,
            params,
            params_staging: vec![0u8; RING_BYTES],
            slot_count: 0,
            scratch: None,
            source_cache: None,
            bytes: Vec::new(),
        }
    }

    // A bind group owns its texture view even after the pool drops the owner.
    pub(super) fn forget_source(&mut self, texture: &wgpu::Texture) {
        if self
            .source_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == texture)
        {
            self.source_cache = None;
        }
    }

    #[cfg(test)]
    pub(super) fn has_cached_source(&self) -> bool {
        self.source_cache.is_some()
    }

    pub(super) fn needs_flush(&self) -> bool {
        self.slot_count >= RING_SLOTS
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if self.slot_count > 0 {
            let len = self.slot_count * RING_STRIDE;
            gpu.queue
                .write_buffer(&self.params, 0, &self.params_staging[..len]);
            self.slot_count = 0;
        }
    }

    fn alloc_slot(&mut self, params: [u32; 16]) -> Result<u32, RenderError3d> {
        if self.slot_count >= RING_SLOTS {
            return Err(RenderError3d::BackendFailure);
        }
        let offset = self.slot_count * RING_STRIDE;
        let dest = &mut self.params_staging[offset..offset + 64];
        for (out, word) in dest.as_chunks_mut::<4>().0.iter_mut().zip(params) {
            *out = word.to_le_bytes();
        }
        self.slot_count += 1;
        Ok(offset as u32)
    }

    fn binding_with_views(
        &self,
        gpu: &Gpu,
        source_view: &wgpu::TextureView,
        previous_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox screen composite sources"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 0,
                        size: NonZeroU64::new(64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(previous_view),
                },
            ],
        })
    }

    fn scratch(&mut self, gpu: &Gpu, size: RasterSize) -> Result<(), RenderError3d> {
        let needs_grow = self.scratch.as_ref().is_none_or(|scratch| {
            scratch.overlay.width() < size.logical.0
                || scratch.overlay.height() < size.logical.1
                || scratch.previous.width() < size.physical.0
                || scratch.previous.height() < size.physical.1
        });
        if needs_grow {
            let logical = self.scratch.as_ref().map_or(size.logical, |s| {
                (
                    s.overlay.width().max(size.logical.0),
                    s.overlay.height().max(size.logical.1),
                )
            });
            let physical = self.scratch.as_ref().map_or(size.physical, |s| {
                (
                    s.previous.width().max(size.physical.0),
                    s.previous.height().max(size.physical.1),
                )
            });
            self.source_cache = None;
            self.scratch = Some(gpu.checked(|| {
                let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
                let overlay =
                    target::texture(gpu, logical, 1, COLOR, usage, "Kilox screen overlay");
                let previous = target::texture(
                    gpu,
                    physical,
                    1,
                    COLOR,
                    usage | wgpu::TextureUsages::COPY_SRC,
                    "Kilox screen source-over destination",
                );
                let overlay_view = overlay.create_view(&Default::default());
                let previous_view = previous.create_view(&Default::default());
                let binding = self.binding_with_views(gpu, &overlay_view, &previous_view);
                Scratch {
                    overlay,
                    previous,
                    previous_view,
                    binding,
                }
            })?);
        }
        Ok(())
    }

    pub(super) fn attachment_bytes(&self) -> u64 {
        self.scratch.as_ref().map_or(0, |scratch| {
            [&scratch.overlay, &scratch.previous]
                .into_iter()
                .map(|texture| u64::from(texture.width()) * u64::from(texture.height()) * 4)
                .sum()
        })
    }

    pub(super) fn destination(
        &mut self,
        gpu: &Gpu,
        size: RasterSize,
    ) -> Result<&wgpu::Texture, RenderError3d> {
        self.scratch(gpu, size)?;
        Ok(&self
            .scratch
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?
            .previous)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn command(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        logical: Area,
        source: Option<&wgpu::Texture>,
        translucent: bool,
        params: [u32; 16],
    ) -> Result<(), RenderError3d> {
        self.scratch(gpu, screen.size)?;
        let offset = self.alloc_slot(params)?;
        let area = screen.size.scissor(logical);
        if let Some(source_tex) = source {
            let needs_rebind = self
                .source_cache
                .as_ref()
                .is_none_or(|(cached, _)| *cached != *source_tex);
            if needs_rebind {
                let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
                let group = gpu.checked(|| {
                    let src_view = source_tex.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: 0,
                        mip_level_count: Some(1),
                        ..Default::default()
                    });
                    self.binding_with_views(gpu, &src_view, &scratch.previous_view)
                })?;
                self.source_cache = Some((source_tex.clone(), group));
            }
        }
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let binding = if source.is_some() {
            &self
                .source_cache
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?
                .1
        } else {
            &scratch.binding
        };
        if translucent {
            snapshot(encoder, screen, &scratch.previous, area);
        }
        self.paint_recorded(encoder, screen, area, binding, offset);
        Ok(())
    }

    pub(super) fn layer(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        layer: &Surface,
        area: Area,
        replace: bool,
    ) -> Result<(), RenderError3d> {
        self.scratch(gpu, screen.size)?;
        self.bytes.clear();
        geometry::reserve(
            &mut self.bytes,
            area.width as usize * area.height as usize * 4,
        )?;
        let mut translucent = false;
        let stride = layer.dimensions().0 as usize;
        for y in area.y..area.y + area.height {
            let start = y as usize * stride + area.x as usize;
            for &pixel in &layer.pixels()[start..start + area.width as usize] {
                let rgba = target::rgba(pixel);
                translucent |= rgba[3] > 0 && rgba[3] < 255;
                self.bytes.extend_from_slice(&rgba);
            }
        }
        let physical = screen.size.scissor(area);
        let offset = self.alloc_slot(words([screen.size.scale, u32::from(replace), 0, 0]))?;
        self.upload_pending(gpu);
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| {
            gpu.queue.write_texture(
                image_copy(&scratch.overlay, area),
                &self.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(area.width * 4),
                    rows_per_image: Some(area.height),
                },
                target::extent((area.width, area.height)),
            );
            let mut encoder = gpu.encoder();
            if translucent && !replace {
                snapshot(&mut encoder, screen, &scratch.previous, physical);
            }
            self.paint_recorded(&mut encoder, screen, physical, &scratch.binding, offset);
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    pub(super) fn clear(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        area: Area,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d> {
        let physical = screen.size.scissor(area);
        self.scratch(gpu, screen.size)?;
        let offset = self.alloc_slot(words([1, 3, color, mask]))?;
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        if mask != u32::MAX {
            snapshot(encoder, screen, &scratch.previous, physical);
        }
        self.paint_recorded(encoder, screen, physical, &scratch.binding, offset);
        Ok(())
    }

    pub(super) fn opaque_copy(
        &mut self,
        gpu: &Gpu,
        source: &Attachments,
        screen: &Attachments,
    ) -> Result<(), RenderError3d> {
        let offset = self.alloc_slot(words([1, 2, 0, 0]))?;
        self.upload_pending(gpu);
        gpu.checked(|| {
            let src_view = source.color.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: 0,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let binding = self.binding_with_views(gpu, &src_view, &src_view);
            let mut encoder = gpu.encoder();
            self.paint_recorded(
                &mut encoder,
                screen,
                full(screen.size.physical),
                &binding,
                offset,
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    fn paint_recorded(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        area: Area,
        binding: &wgpu::BindGroup,
        dynamic_offset: u32,
    ) {
        let mut pass = screen.color_pass(encoder, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, binding, &[dynamic_offset]);
        pass.draw(0..3, 0..1);
    }
}

fn words(head: [u32; 4]) -> [u32; 16] {
    let mut params = [0; 16];
    params[..4].copy_from_slice(&head);
    params
}

pub(super) fn snapshot(
    encoder: &mut wgpu::CommandEncoder,
    screen: &Attachments,
    previous: &wgpu::Texture,
    area: Area,
) {
    encoder.copy_texture_to_texture(
        image_copy(&screen.color, area),
        image_copy(previous, area),
        target::extent((area.width, area.height)),
    );
}

fn full((width, height): (u32, u32)) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn image_copy(texture: &wgpu::Texture, area: Area) -> wgpu::TexelCopyTextureInfo<'_> {
    let mut copy = texture.as_image_copy();
    copy.origin = wgpu::Origin3d {
        x: area.x,
        y: area.y,
        z: 0,
    };
    copy
}
