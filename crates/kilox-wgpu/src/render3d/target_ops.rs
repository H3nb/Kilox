// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;

use kilox_host::{BackgroundRepeat, Clear3d, RenderError3d, Viewport3d};

use super::{
    geometry::Area,
    target::{self, Attachments, Transfers, COLOR, DEPTH},
    Gpu,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PassKind {
    Color,
    Depth,
    ColorDepth,
    Background,
    DepthSeed,
}

#[derive(Default)]
struct ImageSlot(Option<(wgpu::Texture, wgpu::BindGroup)>);

pub(super) struct TargetOps {
    uniform: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    dummy: wgpu::BindGroup,
    pipelines: HashMap<(PassKind, bool), wgpu::RenderPipeline>,
    background: ImageSlot,
    depth_seed: ImageSlot,
}

impl ImageSlot {
    fn get(
        &mut self,
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> Result<&(wgpu::Texture, wgpu::BindGroup), RenderError3d> {
        if self
            .0
            .as_ref()
            .is_none_or(|(image, _)| image.size() != target::extent(size))
        {
            self.0 = Some(gpu.checked(|| {
                let image = target::texture(
                    gpu,
                    size,
                    1,
                    format,
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    "Kilox 3D clear source",
                );
                let group = bind(gpu, layout, uniform, &image);
                (image, group)
            })?);
        }
        self.0.as_ref().ok_or(RenderError3d::BackendFailure)
    }
}

impl TargetOps {
    pub fn new(gpu: &Gpu) -> Self {
        let uniform = gpu.uniform("Kilox clear parameters");
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox auxiliary draw inputs"),
                entries: &[
                    super::uniform_entry(),
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        count: None,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    },
                ],
            });
        let dummy = target::texture(
            gpu,
            (1, 1),
            1,
            COLOR,
            wgpu::TextureUsages::TEXTURE_BINDING,
            "Kilox dummy clear source",
        );
        let dummy = bind(gpu, &layout, &uniform, &dummy);
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Kilox auxiliary pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox auxiliary 3D WGSL"),
                source: wgpu::ShaderSource::Wgsl(include_str!("target_ops.wgsl").into()),
            });
        Self {
            uniform,
            layout,
            pipeline_layout,
            dummy,
            shader,
            pipelines: HashMap::new(),
            background: ImageSlot::default(),
            depth_seed: ImageSlot::default(),
        }
    }

    pub fn clear(
        &mut self,
        gpu: &Gpu,
        transfers: &mut Transfers,
        target: &Attachments,
        clear: Clear3d<'_>,
        viewport: Viewport3d,
        area: Area,
    ) -> Result<(), RenderError3d> {
        let has_depth = target.depth.is_some();
        let depth = clear.depth.filter(|_| has_depth);
        let kind = match (clear.color, depth) {
            (Some(_), Some(_)) => Some(PassKind::ColorDepth),
            (Some(_), None) => Some(PassKind::Color),
            (None, Some(_)) => Some(PassKind::Depth),
            (None, None) => None,
        };
        if depth.is_some_and(|d| d.is_nan()) {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        if let Some(kind) = kind {
            let mut params = [0.0; 16];
            let rgba = target::rgba(clear.color.unwrap_or_default()).map(|c| f32::from(c) / 255.0);
            params[..4].copy_from_slice(&rgba);
            params[12] = depth.unwrap_or_default().clamp(0.0, 1.0);
            let pipeline = self.pipeline(gpu, kind, has_depth)?;
            gpu.checked(|| {
                gpu.write_words(&self.uniform, params.map(f32::to_bits));
                paint(gpu, target, area, &pipeline, &self.dummy);
            })?;
        }
        if let Some(bg) = clear
            .background_image
            .filter(|bg| bg.crop_width > 0 && bg.crop_height > 0)
        {
            let size = bg.image.dimensions();
            target::check_size(gpu, size)?;
            let pipeline = self.pipeline(gpu, PassKind::Background, has_depth)?;
            let (texture, group) =
                self.background
                    .get(gpu, &self.layout, &self.uniform, size, COLOR)?;
            let mut params = [0.0; 16];
            params[4..8].copy_from_slice(&[
                viewport.x as f32,
                viewport.y as f32,
                viewport.width as f32,
                viewport.height as f32,
            ]);
            params[8..12].copy_from_slice(&[
                bg.crop_x as f32,
                bg.crop_y as f32,
                bg.crop_width as f32,
                bg.crop_height as f32,
            ]);
            params[13] = u8::from(bg.mode_x == BackgroundRepeat::Repeat).into();
            params[15] = target.size.scale as f32;
            params[14] = u8::from(bg.mode_y == BackgroundRepeat::Repeat).into();
            gpu.checked(|| {
                transfers.upload_color(gpu, texture, bg.image)?;
                gpu.write_words(&self.uniform, params.map(f32::to_bits));
                paint(gpu, target, area, &pipeline, group);
                Ok(())
            })??;
        }
        Ok(())
    }

    pub fn seed(
        &mut self,
        gpu: &Gpu,
        transfers: &mut Transfers,
        target: &Attachments,
        depth: &[u32],
    ) -> Result<(), RenderError3d> {
        let pipeline = self.pipeline(gpu, PassKind::DepthSeed, true)?;
        let size = target.size.logical;
        let (texture, group) = self.depth_seed.get(
            gpu,
            &self.layout,
            &self.uniform,
            size,
            wgpu::TextureFormat::R32Float,
        )?;
        gpu.checked(|| {
            transfers.upload_depth(gpu, texture, size, depth)?;
            let mut params = [0; 16];
            params[15] = (target.size.scale as f32).to_bits();
            gpu.write_words(&self.uniform, params);
            paint(
                gpu,
                target,
                Area {
                    x: 0,
                    y: 0,
                    width: target.size.physical.0,
                    height: target.size.physical.1,
                },
                &pipeline,
                group,
            );
            Ok(())
        })?
    }

    fn pipeline(
        &mut self,
        gpu: &Gpu,
        kind: PassKind,
        depth: bool,
    ) -> Result<wgpu::RenderPipeline, RenderError3d> {
        if let Some(pipeline) = self.pipelines.get(&(kind, depth)) {
            return Ok(pipeline.clone());
        }
        self.pipelines
            .try_reserve(1)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        let (entry, color, write_depth) = match kind {
            PassKind::Color => ("color", true, false),
            PassKind::Depth => ("color_depth", false, true),
            PassKind::ColorDepth => ("color_depth", true, true),
            PassKind::Background => ("background", true, false),
            PassKind::DepthSeed => ("depth_seed", false, true),
        };
        let pipeline = gpu.checked(|| {
            gpu.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Kilox auxiliary 3D pipeline"),
                    layout: Some(&self.pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &self.shader,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: depth.then_some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(write_depth),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &self.shader,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: COLOR,
                            blend: None,
                            write_mask: if color {
                                wgpu::ColorWrites::ALL
                            } else {
                                wgpu::ColorWrites::empty()
                            },
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
        })?;
        self.pipelines.insert((kind, depth), pipeline.clone());
        Ok(pipeline)
    }
}

fn bind(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    image: &wgpu::Texture,
) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Kilox clear inputs"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &image.create_view(&Default::default()),
                ),
            },
        ],
    })
}

fn paint(
    gpu: &Gpu,
    target: &Attachments,
    area: Area,
    pipeline: &wgpu::RenderPipeline,
    inputs: &wgpu::BindGroup,
) {
    let mut encoder = gpu.encoder();
    {
        let mut pass = target.pass(&mut encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, inputs, &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.queue.submit([encoder.finish()]);
}
