// SPDX-License-Identifier: GPL-3.0-only
//! Batched fixed-function 3D draw recording and submission.

mod pipeline;
mod ring;

use std::collections::HashMap;

use kilox_host::{DrawBatch3d, PipelineState3d, RenderError3d};

use self::{
    pipeline::{make_pipeline, Key},
    ring::DrawRing,
};
use super::{
    geometry::{self, topology, Area, Geometry},
    target::Attachments,
    textures::Textures,
    uniform, Gpu, TransferStats3d,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DrawOwner {
    #[default]
    None,
    Active,
    ResidentWorking,
}

struct RecordedDraw {
    pipeline: Key,
    uniform_offset: u32,
    first_vertex: u32,
    vertex_count: u32,
    min_depth: f32,
    max_depth: f32,
    scissor: Area,
    texture0: wgpu::BindGroup,
    texture1: wgpu::BindGroup,
}

pub(super) struct Draw {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    ring: DrawRing,
    pipelines: HashMap<Key, wgpu::RenderPipeline>,
    geometry: Geometry,
    pending: Vec<RecordedDraw>,
    owner: DrawOwner,
    queue_submits: u64,
}

impl Draw {
    pub fn new(gpu: &Gpu, textures: &Textures) -> Self {
        let uniform_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Kilox fixed-function uniforms"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: wgpu::BufferSize::new(uniform::UNIFORM_SIZE as u64),
                        },
                        ..super::uniform_entry()
                    }],
                });
        let ring = DrawRing::new(gpu, &uniform_layout);
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Kilox fixed-function pipeline layout"),
                bind_group_layouts: &[
                    Some(&uniform_layout),
                    Some(&textures.layout),
                    Some(&textures.layout),
                ],
                immediate_size: 0,
            });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox fixed-function WGSL"),
                source: wgpu::ShaderSource::Wgsl(
                    concat!(
                        include_str!("lighting.wgsl"),
                        "\n",
                        include_str!("fixed_function.wgsl")
                    )
                    .into(),
                ),
            });
        Self {
            shader,
            layout,
            ring,
            pipelines: HashMap::new(),
            geometry: Geometry::default(),
            pending: Vec::new(),
            owner: DrawOwner::None,
            queue_submits: 0,
        }
    }

    pub fn owner(&self) -> DrawOwner {
        self.owner
    }

    pub fn queue_submits(&self) -> u64 {
        self.queue_submits
    }

    pub fn discard(&mut self) {
        self.pending.clear();
        self.ring.clear();
        self.owner = DrawOwner::None;
    }

    pub fn flush_if(
        &mut self,
        owner: DrawOwner,
        gpu: &Gpu,
        target: &Attachments,
    ) -> Result<(), RenderError3d> {
        if self.owner == owner {
            self.flush(gpu, target)
        } else {
            Ok(())
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrow disjoint renderer resources for either target"
    )]
    pub fn record(
        &mut self,
        owner: DrawOwner,
        gpu: &Gpu,
        textures: &Textures,
        target: &Attachments,
        area: Area,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        if self.owner != DrawOwner::None && self.owner != owner {
            return Err(RenderError3d::BackendFailure);
        }
        let max_bytes = gpu.device.limits().max_buffer_size;
        let vertex_count = self.geometry.assemble(
            state,
            batch,
            target.size.logical,
            target.size.scale,
            max_bytes,
        )?;
        if vertex_count == 0 {
            return Ok(());
        }
        let (texture0, model0) = textures.binding(state.textures[0])?;
        let (texture1, model1) = textures.binding(state.textures[1])?;
        let topology = topology(batch.primitive);
        let key = Key::new(state, target.depth.is_some(), topology, target.size.scale);
        if !self.pipelines.contains_key(&key) {
            self.pipelines
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
            let pipeline = gpu.checked(|| make_pipeline(gpu, &self.layout, &self.shader, key))?;
            self.pipelines.insert(key, pipeline);
            stats.draw_pipeline_creations += 1;
        }
        if self
            .ring
            .needs_flush(self.geometry.bytes.len(), vertex_count, max_bytes)
        {
            self.flush(gpu, target)?;
        }
        geometry::reserve(&mut self.pending, 1)?;
        let encoded = uniform::encode(state, [model0, model1], topology, target.size.scale);
        let (uniform_offset, first_vertex) = self.ring.stage(&encoded, &self.geometry.bytes)?;
        let vp = state.viewport;
        self.pending.push(RecordedDraw {
            pipeline: key,
            uniform_offset,
            first_vertex,
            vertex_count,
            min_depth: vp.min_depth.min(vp.max_depth),
            max_depth: vp.min_depth.max(vp.max_depth),
            scissor: target.size.scissor(area),
            texture0: texture0.clone(),
            texture1: texture1.clone(),
        });
        self.owner = owner;
        stats.draw_submissions += 1;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrow disjoint renderer resources for immediate target"
    )]
    pub fn render_immediate(
        &mut self,
        gpu: &Gpu,
        textures: &Textures,
        target: &Attachments,
        area: Area,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        self.record(
            DrawOwner::None,
            gpu,
            textures,
            target,
            area,
            state,
            batch,
            stats,
        )?;
        self.flush(gpu, target)
    }

    pub fn flush(&mut self, gpu: &Gpu, target: &Attachments) -> Result<(), RenderError3d> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if let Err(error) = self.ring.ensure_vertices(gpu) {
            self.discard();
            return Err(error);
        }
        let result = gpu.checked(|| -> Result<(), RenderError3d> {
            let (vertices, total_vertex_bytes) = self.ring.upload_and_vertices(gpu)?;
            let mut encoder = gpu.encoder();
            {
                let mut pass = target.pass(&mut encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
                pass.set_vertex_buffer(0, vertices.slice(..total_vertex_bytes));
                let mut current_pipeline = None;
                for cmd in &self.pending {
                    if current_pipeline != Some(cmd.pipeline) {
                        let pipeline = self
                            .pipelines
                            .get(&cmd.pipeline)
                            .ok_or(RenderError3d::BackendFailure)?;
                        pass.set_pipeline(pipeline);
                        current_pipeline = Some(cmd.pipeline);
                    }
                    pass.set_viewport(
                        0.0,
                        0.0,
                        target.size.physical.0 as f32,
                        target.size.physical.1 as f32,
                        cmd.min_depth,
                        cmd.max_depth,
                    );
                    pass.set_scissor_rect(
                        cmd.scissor.x,
                        cmd.scissor.y,
                        cmd.scissor.width,
                        cmd.scissor.height,
                    );
                    pass.set_bind_group(0, self.ring.inputs(), &[cmd.uniform_offset]);
                    pass.set_bind_group(1, &cmd.texture0, &[]);
                    pass.set_bind_group(2, &cmd.texture1, &[]);
                    pass.draw(cmd.first_vertex..cmd.first_vertex + cmd.vertex_count, 0..1);
                }
            }
            gpu.queue.submit([encoder.finish()]);
            Ok(())
        });
        self.discard();
        result??;
        self.queue_submits += 1;
        Ok(())
    }
}
