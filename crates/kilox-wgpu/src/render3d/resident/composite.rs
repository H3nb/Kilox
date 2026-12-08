// SPDX-License-Identifier: GPL-3.0-only
//! Straight-ARGB composition into the resident GPU screen.

use kilox_host::{RenderError3d, Surface};

use super::super::{
    geometry::{self, Area},
    scale::RasterSize,
    target::{self, Attachments, COLOR},
    Gpu,
};

pub(super) struct Composite {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    scratch: Option<Scratch>,
    bytes: Vec<u8>,
}

pub(super) struct Scratch {
    overlay: wgpu::Texture,
    previous: wgpu::Texture,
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
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox screen compositing"),
                layout: None,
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
        Self {
            pipeline,
            params: gpu.uniform("Kilox screen composite parameters"),
            scratch: None,
            bytes: Vec::new(),
        }
    }

    fn binding(
        &self,
        gpu: &Gpu,
        source: &wgpu::Texture,
        previous: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox screen composite sources"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &source.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &previous.create_view(&Default::default()),
                    ),
                },
            ],
        })
    }

    fn scratch(&mut self, gpu: &Gpu, size: RasterSize) -> Result<&Scratch, RenderError3d> {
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
            self.scratch = Some(gpu.checked(|| {
                let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
                let overlay =
                    target::texture(gpu, logical, 1, COLOR, usage, "Kilox screen overlay");
                let previous = target::texture(
                    gpu,
                    physical,
                    1,
                    COLOR,
                    usage,
                    "Kilox screen source-over destination",
                );
                let binding = self.binding(gpu, &overlay, &previous);
                Scratch {
                    overlay,
                    previous,
                    binding,
                }
            })?);
        }
        self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)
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
        Ok(&self.scratch(gpu, size)?.previous)
    }

    pub(super) fn command(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        logical: Area,
        source: Option<&wgpu::Texture>,
        translucent: bool,
        params: [u32; 16],
    ) -> Result<(), RenderError3d> {
        self.scratch(gpu, screen.size)?;
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let area = screen.size.scissor(logical);
        gpu.checked(|| {
            let binding = source.map(|texture| self.binding(gpu, texture, &scratch.previous));
            let mut encoder = gpu.encoder();
            if translucent {
                snapshot(&mut encoder, screen, &scratch.previous, area);
            }
            self.paint(
                gpu,
                &mut encoder,
                screen,
                area,
                binding.as_ref().unwrap_or(&scratch.binding),
                params,
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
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
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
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
            self.paint(
                gpu,
                &mut encoder,
                screen,
                physical,
                &scratch.binding,
                words([screen.size.scale, u32::from(replace), 0, 0]),
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    pub(super) fn clear(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        area: Area,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d> {
        let physical = screen.size.scissor(area);
        self.scratch(gpu, screen.size)?;
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| {
            let mut encoder = gpu.encoder();
            if mask != u32::MAX {
                snapshot(&mut encoder, screen, &scratch.previous, physical);
            }
            self.paint(
                gpu,
                &mut encoder,
                screen,
                physical,
                &scratch.binding,
                words([1, 3, color, mask]),
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    pub(super) fn opaque_copy(
        &self,
        gpu: &Gpu,
        source: &Attachments,
        screen: &Attachments,
    ) -> Result<(), RenderError3d> {
        gpu.checked(|| {
            let binding = self.binding(gpu, &source.color, &source.color);
            let mut encoder = gpu.encoder();
            self.paint(
                gpu,
                &mut encoder,
                screen,
                full(screen.size.physical),
                &binding,
                words([1, 2, 0, 0]),
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    fn paint(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        area: Area,
        binding: &wgpu::BindGroup,
        params: [u32; 16],
    ) {
        gpu.write_words(&self.params, params);
        let mut pass = screen.pass(encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, binding, &[]);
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
    wgpu::TexelCopyTextureInfo {
        origin: wgpu::Origin3d {
            x: area.x,
            y: area.y,
            z: 0,
        },
        ..texture.as_image_copy()
    }
}
