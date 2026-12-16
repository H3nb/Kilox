// SPDX-License-Identifier: GPL-3.0-only
//! Single-pass HD GPU polygon fill (even-odd) and closed outline with dynamic-offset batching.

use std::num::NonZeroU64;

use kilox_host::{Point, RenderError3d};

use super::super::super::{
    geometry::Area,
    target::{Attachments, COLOR},
    Gpu,
};
use super::super::composite::{snapshot, Composite};
use super::shapes::Bounds;
use super::{Prepared, SubmitOutcome};

pub(super) const MAX_GPU_POLYGON_VERTICES: usize = 254;
const RING_STRIDE: usize = 2048;
const RING_SLOTS: usize = 64;
const RING_BYTES: usize = RING_STRIDE * RING_SLOTS;

pub(super) fn prepare_polygon<'a>(
    clip: Area,
    vertices: &'a [Point],
    filled: bool,
    translation: Point,
    color: u32,
) -> Option<Prepared<'a>> {
    let min_points = if filled { 3 } else { 1 };
    if color >> 24 == 0 || vertices.len() < min_points {
        return Some(Prepared::Empty);
    }
    if vertices.len() > MAX_GPU_POLYGON_VERTICES {
        return None;
    }
    let dx = i64::from(translation.x);
    let dy = i64::from(translation.y);
    let mut left = i64::MAX;
    let mut top = i64::MAX;
    let mut right = i64::MIN;
    let mut bottom = i64::MIN;
    for &p in vertices {
        let x = i64::from(p.x) + dx;
        let y = i64::from(p.y) + dy;
        if x.abs() > 8192 || y.abs() > 8192 {
            return None;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    let bounds = Bounds::from_size((left, top), right - left + 1, bottom - top + 1);
    let Some(area) = bounds.clip(clip) else {
        return Some(Prepared::Empty);
    };
    Some(Prepared::Polygon {
        area,
        vertices,
        translation,
        color,
        filled,
    })
}

pub(super) struct Polygon2d {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    params_staging: Vec<u8>,
    slot_count: usize,
    binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl Polygon2d {
    pub(super) fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
        let (pipeline, bind_group_layout, params) = gpu.checked(|| {
            let shader = gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Kilox HD 2D polygon"),
                    source: wgpu::ShaderSource::Wgsl(
                        concat!(
                            include_str!("../source_over.wgsl"),
                            include_str!("../shapes.wgsl"),
                            include_str!("polygon.wgsl"),
                        )
                        .into(),
                    ),
                });
            let bind_group_layout =
                gpu.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("Kilox HD 2D polygon layout"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: true,
                                    min_binding_size: NonZeroU64::new(RING_STRIDE as u64),
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: false,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                        ],
                    });
            let pipeline_layout =
                gpu.device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("Kilox HD 2D polygon pipeline layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    });
            let pipeline = gpu
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Kilox HD 2D polygon"),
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
                label: Some("Kilox HD 2D polygon parameters ring"),
                size: RING_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            (pipeline, bind_group_layout, params)
        })?;
        Ok(Self {
            pipeline,
            bind_group_layout,
            params,
            params_staging: vec![0u8; RING_BYTES],
            slot_count: 0,
            binding: None,
        })
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if self.slot_count > 0 {
            let len = self.slot_count * RING_STRIDE;
            gpu.queue
                .write_buffer(&self.params, 0, &self.params_staging[..len]);
            self.slot_count = 0;
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.slot_count = 0;
        self.binding = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &Attachments,
        composite: &mut Composite,
        area: Area,
        vertices: &[Point],
        translation: Point,
        color: u32,
        filled: bool,
    ) -> Result<SubmitOutcome, RenderError3d> {
        if self.slot_count >= RING_SLOTS {
            return Ok(SubmitOutcome::NeedsFlush);
        }
        let offset = self.slot_count * RING_STRIDE;
        let slot = &mut self.params_staging[offset..offset + RING_STRIDE];
        let header = [
            target.size.scale,
            color,
            u32::from(filled),
            vertices.len() as u32,
        ];
        for (i, word) in header.into_iter().enumerate() {
            slot[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        let dx = f64::from(translation.x) + 0.5;
        let dy = f64::from(translation.y) + 0.5;
        for (i, &p) in vertices.iter().enumerate() {
            let base = 16 + i * 8;
            let x = (f64::from(p.x) + dx) as f32;
            let y = (f64::from(p.y) + dy) as f32;
            slot[base..base + 4].copy_from_slice(&x.to_le_bytes());
            slot[base + 4..base + 8].copy_from_slice(&y.to_le_bytes());
        }
        self.slot_count += 1;

        let previous = composite.destination(gpu, target.size)?;
        let scissor = target.size.scissor(area);
        if color >> 24 < 255 {
            snapshot(encoder, target, previous, scissor);
        }
        let needs_rebind = self
            .binding
            .as_ref()
            .is_none_or(|(tex, _)| *tex != *previous);
        if needs_rebind {
            let group = gpu.checked(|| {
                let prev_view = previous.create_view(&wgpu::TextureViewDescriptor::default());
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Kilox HD 2D polygon binding"),
                    layout: &self.bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.params,
                                offset: 0,
                                size: NonZeroU64::new(RING_STRIDE as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&prev_view),
                        },
                    ],
                })
            })?;
            self.binding = Some((previous.clone(), group));
        }
        let (_, bind_group) = self.binding.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Kilox HD 2D polygon"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[offset as u32]);
        pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
        pass.draw(0..3, 0..1);
        Ok(SubmitOutcome::Drawn)
    }
}
