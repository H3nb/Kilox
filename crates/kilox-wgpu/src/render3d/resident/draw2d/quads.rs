// SPDX-License-Identifier: GPL-3.0-only
//! Instanced quad batching for consecutive Opaque / BinaryAlpha 2D blits.

use std::num::NonZeroU64;

use kilox_host::{Point, RenderError3d};

use super::super::super::{
    geometry::{self, Area},
    target::{Attachments, COLOR},
    Gpu,
};

const INSTANCE_BYTES: usize = 48;
const MAX_INSTANCES: usize = 4096;
const UNIFORM_STRIDE: usize = 256;
const MAX_SLOTS: usize = 256;
const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Uint32x4, 1 => Sint32x4, 2 => Uint32x4];

pub(super) struct QuadInstance {
    pub(super) area: Area,
    pub(super) origin: Point,
    pub(super) src_size: (u32, u32),
    pub(super) src_offset: (u32, u32),
    pub(super) transform: u32,
}

#[derive(Default)]
pub(super) struct Quads {
    render: Option<QuadRender>,
    staging: Vec<u8>,
    flushed_instances: usize,
    uniform_staging: Vec<u8>,
    slot_count: usize,
    active_source: Option<(wgpu::Texture, wgpu::BindGroup)>,
    shelf_binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
    #[cfg(test)]
    passes_recorded: u64,
}

struct QuadRender {
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    uniform_binding: wgpu::BindGroup,
    instances: wgpu::Buffer,
}

impl Quads {
    pub(super) fn has_pending(&self) -> bool {
        self.total_instances() > self.flushed_instances
    }

    pub(super) fn is_full(&self) -> bool {
        self.total_instances() >= MAX_INSTANCES
            || (!self.has_pending() && self.slot_count >= MAX_SLOTS)
    }

    fn total_instances(&self) -> usize {
        self.staging.len() / INSTANCE_BYTES
    }

    #[cfg(test)]
    pub(in crate::render3d) fn passes_recorded(&self) -> u64 {
        self.passes_recorded
    }

    pub(super) fn discard_pending(&mut self) {
        self.staging
            .truncate(self.flushed_instances * INSTANCE_BYTES);
        self.active_source = None;
    }

    pub(super) fn invalidate(&mut self) {
        self.staging.clear();
        self.flushed_instances = 0;
        self.slot_count = 0;
        self.active_source = None;
        self.shelf_binding = None;
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if self.flushed_instances > 0 {
            if let Some(render) = &self.render {
                let inst_len = self.flushed_instances * INSTANCE_BYTES;
                gpu.queue
                    .write_buffer(&render.instances, 0, &self.staging[..inst_len]);
                let uni_len = self.slot_count * UNIFORM_STRIDE;
                gpu.queue
                    .write_buffer(&render.uniforms, 0, &self.uniform_staging[..uni_len]);
            }
            self.staging.clear();
            self.flushed_instances = 0;
            self.slot_count = 0;
            self.active_source = None;
        }
    }

    pub(super) fn texture_bind_group(
        &mut self,
        gpu: &Gpu,
        texture: &wgpu::Texture,
    ) -> Result<wgpu::BindGroup, RenderError3d> {
        self.ensure_render(gpu)?;
        let render = self.render.as_ref().ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| create_texture_bind_group(gpu, &render.texture_layout, texture))
    }

    pub(super) fn shelf_bind_group(
        &mut self,
        gpu: &Gpu,
        texture: &wgpu::Texture,
    ) -> Result<wgpu::BindGroup, RenderError3d> {
        let needs_rebind = self
            .shelf_binding
            .as_ref()
            .is_none_or(|(cached, _)| *cached != *texture);
        if needs_rebind {
            let binding = self.texture_bind_group(gpu, texture)?;
            self.shelf_binding = Some((texture.clone(), binding));
        }
        Ok(self
            .shelf_binding
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?
            .1
            .clone())
    }

    /// Queues one Opaque/BinaryAlpha quad. Flushes a prior batch in `encoder` if
    /// `source_tex` changes. Returns `Ok(false)` when staging or uniform slots
    /// are exhausted and the caller must submit the active command encoder.
    pub(super) fn queue(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        source_tex: &wgpu::Texture,
        source_binding: &wgpu::BindGroup,
        quad: QuadInstance,
    ) -> Result<bool, RenderError3d> {
        if self.has_pending() {
            let same_source = self
                .active_source
                .as_ref()
                .is_some_and(|(cached, _)| *cached == *source_tex);
            if same_source {
                if self.total_instances() >= MAX_INSTANCES {
                    return Ok(false);
                }
            } else {
                self.flush_into(gpu, encoder, screen)?;
            }
        }
        if !self.has_pending() {
            if self.slot_count >= MAX_SLOTS || self.total_instances() >= MAX_INSTANCES {
                return Ok(false);
            }
            self.active_source = Some((source_tex.clone(), source_binding.clone()));
        }
        let phys = screen.size.scissor(quad.area);
        geometry::reserve(&mut self.staging, INSTANCE_BYTES)?;
        let words: [u32; 12] = [
            phys.x,
            phys.y,
            phys.width,
            phys.height,
            quad.origin.x as u32,
            quad.origin.y as u32,
            quad.src_size.0,
            quad.src_size.1,
            quad.src_offset.0,
            quad.src_offset.1,
            quad.transform,
            0,
        ];
        for word in words {
            self.staging.extend_from_slice(&word.to_le_bytes());
        }
        Ok(true)
    }

    pub(in crate::render3d::resident) fn flush_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
    ) -> Result<bool, RenderError3d> {
        if !self.has_pending() {
            return Ok(false);
        }
        self.ensure_render(gpu)?;
        let start = self.flushed_instances as u32;
        let end = self.total_instances() as u32;
        let offset = self.alloc_uniform_slot(screen)?;
        let (_, binding) = self
            .active_source
            .take()
            .ok_or(RenderError3d::BackendFailure)?;
        let render = self.render.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let mut pass = screen.color_pass(encoder, wgpu::LoadOp::Load);
        pass.set_pipeline(&render.pipeline);
        pass.set_bind_group(0, &render.uniform_binding, &[offset]);
        pass.set_bind_group(1, &binding, &[]);
        pass.set_vertex_buffer(0, render.instances.slice(..));
        pass.draw(0..4, start..end);
        drop(pass);
        self.flushed_instances = end as usize;
        #[cfg(test)]
        {
            self.passes_recorded += 1;
        }
        Ok(true)
    }

    fn ensure_render(&mut self, gpu: &Gpu) -> Result<(), RenderError3d> {
        if self.render.is_none() {
            self.render = Some(gpu.checked(|| QuadRender::new(gpu))?);
        }
        Ok(())
    }

    fn alloc_uniform_slot(&mut self, screen: &Attachments) -> Result<u32, RenderError3d> {
        if self.slot_count >= MAX_SLOTS {
            return Err(RenderError3d::BackendFailure);
        }
        let offset = self.slot_count * UNIFORM_STRIDE;
        let needed = offset + UNIFORM_STRIDE;
        if self.uniform_staging.len() < needed {
            let grow = needed - self.uniform_staging.len();
            geometry::reserve(&mut self.uniform_staging, grow)?;
            self.uniform_staging.resize(needed, 0);
        }
        let (width, height) = screen.size.physical;
        let words = [
            (width as f32).to_bits(),
            (height as f32).to_bits(),
            screen.size.scale,
            0,
        ];
        let dst = &mut self.uniform_staging[offset..offset + 16];
        for (out, word) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *out = word.to_le_bytes();
        }
        self.slot_count += 1;
        Ok(offset as u32)
    }
}

fn create_texture_bind_group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: 0,
        mip_level_count: Some(1),
        ..Default::default()
    });
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Kilox 2D quad source texture"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    })
}

impl QuadRender {
    fn new(gpu: &Gpu) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox 2D instanced quad batch"),
                source: wgpu::ShaderSource::Wgsl(include_str!("quads.wgsl").into()),
            });
        let uniform_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Kilox 2D quad uniform layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: NonZeroU64::new(16),
                        },
                        count: None,
                    }],
                });
        let texture_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Kilox 2D quad texture layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    }],
                });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Kilox 2D quad pipeline layout"),
                bind_group_layouts: &[Some(&uniform_layout), Some(&texture_layout)],
                immediate_size: 0,
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox 2D instanced quad batch"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    }],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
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
        let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox 2D quad uniform ring"),
            size: (MAX_SLOTS * UNIFORM_STRIDE) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_binding = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox 2D quad uniform binding"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniforms,
                    offset: 0,
                    size: NonZeroU64::new(16),
                }),
            }],
        });
        let instances = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox 2D quad instance buffer"),
            size: (MAX_INSTANCES * INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            texture_layout,
            uniforms,
            uniform_binding,
            instances,
        }
    }
}
