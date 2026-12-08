// SPDX-License-Identifier: GPL-3.0-only
//! Batch opaque rectangles without a framebuffer upload or per-rect submission.

use kilox_host::RenderError3d;

use super::super::{
    geometry::{self, Area},
    target::{Attachments, COLOR},
    Gpu,
};

const INSTANCE_BYTES: usize = 20;
const BATCH_SIZE: usize = 1024;
const ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Uint32x4, 1 => Uint32];

#[derive(Default)]
pub(super) struct Fills {
    instances: Vec<u8>,
    render: Option<Render>,
}

struct Render {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    binding: wgpu::BindGroup,
    instances: wgpu::Buffer,
}

impl Fills {
    pub(super) fn queue(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        area: Area,
        color: u32,
    ) -> Result<(), RenderError3d> {
        if self.instances.len() == BATCH_SIZE * INSTANCE_BYTES {
            self.flush(gpu, screen)?;
        }
        let area = screen.size.scissor(area);
        geometry::reserve(&mut self.instances, INSTANCE_BYTES)?;
        for word in [area.x, area.y, area.width, area.height, color] {
            self.instances.extend_from_slice(&word.to_le_bytes());
        }
        Ok(())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    pub(super) fn discard(&mut self) {
        self.instances.clear();
    }

    pub(super) fn flush_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
    ) -> Result<bool, RenderError3d> {
        if self.instances.is_empty() {
            return Ok(false);
        }
        if self.render.is_none() {
            self.render = Some(gpu.checked(|| Render::new(gpu))?);
        }
        let render = self.render.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let mut params = [0; 16];
        let (width, height) = screen.size.physical;
        params[..2].copy_from_slice(&[(width as f32).to_bits(), (height as f32).to_bits()]);
        let count = (self.instances.len() / INSTANCE_BYTES) as u32;
        gpu.write_words(&render.params, params);
        gpu.queue
            .write_buffer(&render.instances, 0, &self.instances);
        let mut pass = screen.pass(encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        pass.set_pipeline(&render.pipeline);
        pass.set_bind_group(0, &render.binding, &[]);
        pass.set_vertex_buffer(0, render.instances.slice(..));
        pass.draw(0..4, 0..count);
        drop(pass);
        self.discard();
        Ok(true)
    }

    pub(super) fn flush(&mut self, gpu: &Gpu, screen: &Attachments) -> Result<(), RenderError3d> {
        if self.instances.is_empty() {
            return Ok(());
        }
        let mut encoder = gpu.encoder();
        self.flush_into(gpu, &mut encoder, screen)?;
        gpu.checked(|| {
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }
}

impl Render {
    fn new(gpu: &Gpu) -> Self {
        let params = gpu.uniform("Kilox opaque rectangle viewport");
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox opaque rectangle batch"),
                source: wgpu::ShaderSource::Wgsl(
                    concat!(include_str!("source_over.wgsl"), include_str!("fills.wgsl")).into(),
                ),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox opaque rectangle batch"),
                layout: None,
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
        let binding = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox opaque rectangle viewport"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        let instances = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox opaque rectangle instance buffer"),
            size: (BATCH_SIZE * INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            params,
            binding,
            instances,
        }
    }
}
