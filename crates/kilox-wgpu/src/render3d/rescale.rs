// SPDX-License-Identifier: GPL-3.0-only
//! GPU seed/resolve between logical storage and HD attachments.

use kilox_host::{RenderError3d, Surface};

use super::{
    scale::RasterSize,
    target::{Attachments, Transfers, COLOR, DEPTH},
    Gpu,
};

pub(super) struct Bindings {
    color: wgpu::BindGroup,
    depth: Option<wgpu::BindGroup>,
}

pub(super) struct Rescale {
    uniform: wgpu::Buffer,
    color_layout: wgpu::BindGroupLayout,
    depth_layout: wgpu::BindGroupLayout,
    seed: wgpu::RenderPipeline,
    box_color: wgpu::RenderPipeline,
    center_color: wgpu::RenderPipeline,
    center_pair: wgpu::RenderPipeline,
    logical_target: Option<Attachments>,
}

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

impl Rescale {
    pub fn new(gpu: &Gpu) -> Self {
        let uniform = gpu.uniform("Kilox 3D scale");
        let color_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox rescale color"),
                entries: &[
                    super::uniform_entry(),
                    texture_entry(1, wgpu::TextureSampleType::Float { filterable: false }),
                ],
            });
        let depth_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox rescale depth"),
                entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
            });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox HD 3D WGSL"),
                source: wgpu::ShaderSource::Wgsl(include_str!("rescale.wgsl").into()),
            });
        let pipeline = |entry, depth| {
            let layouts = [Some(&color_layout), Some(&depth_layout)];
            let layout = gpu
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("Kilox rescale pipeline layout"),
                    bind_group_layouts: &layouts[..if depth { 2 } else { 1 }],
                    immediate_size: 0,
                });
            gpu.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: depth.then_some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: COLOR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
        };
        let seed = pipeline("seed_color", false);
        let box_color = pipeline("box_color", false);
        let center_color = pipeline("center_color", false);
        let center_pair = pipeline("center_pair", true);
        Self {
            uniform,
            color_layout,
            depth_layout,
            seed,
            box_color,
            center_color,
            center_pair,
            logical_target: None,
        }
    }

    pub fn bind(
        &self,
        gpu: &Gpu,
        color: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
    ) -> Bindings {
        let color = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox rescale color input"),
            layout: &self.color_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(color),
                },
            ],
        });
        let depth = depth.map(|view| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Kilox rescale depth input"),
                layout: &self.depth_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                }],
            })
        });
        Bindings { color, depth }
    }

    fn prepare_logical(
        &mut self,
        gpu: &Gpu,
        size: RasterSize,
        depth: bool,
    ) -> Result<(), RenderError3d> {
        let size = RasterSize::logical(size.logical);
        if self
            .logical_target
            .as_ref()
            .is_none_or(|target| !target.matches(size, depth))
        {
            self.logical_target = None;
            self.logical_target =
                Some(gpu.checked(|| Attachments::new(gpu, size, depth, Some(self)))?);
        }
        Ok(())
    }

    pub fn upload_color(
        &mut self,
        gpu: &Gpu,
        transfers: &mut Transfers,
        dest: &Attachments,
        src: &Surface,
        resolve_depth: bool,
    ) -> Result<(), RenderError3d> {
        self.prepare_logical(gpu, dest.size, resolve_depth)?;
        let logical = self
            .logical_target
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let bindings = logical
            .bindings
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| {
            transfers.upload_color(gpu, &logical.color, src)?;
            self.submit(gpu, dest, bindings, &self.seed, dest.size.scale, None);
            Ok(())
        })?
    }

    /// Bound screens box-average color when released. Immediate draws return
    /// the color and depth from the same representative sample so successive
    /// calls never seed a depth value paired with an average of other fragments.
    pub fn reduce(
        &mut self,
        gpu: &Gpu,
        src: &Attachments,
        immediate: bool,
        depth: bool,
    ) -> Result<&Attachments, RenderError3d> {
        self.prepare_logical(gpu, src.size, depth)?;
        let dest = self
            .logical_target
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let bindings = src.bindings.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let depth_group = if depth {
            Some(
                bindings
                    .depth
                    .as_ref()
                    .ok_or(RenderError3d::DepthAttachmentMismatch)?,
            )
        } else {
            None
        };
        let pipeline = if depth {
            &self.center_pair
        } else if immediate {
            &self.center_color
        } else {
            &self.box_color
        };
        gpu.checked(|| self.submit(gpu, dest, bindings, pipeline, src.size.scale, depth_group))?;
        Ok(dest)
    }

    pub fn invalidate(&mut self) {
        self.logical_target = None;
    }

    fn submit(
        &self,
        gpu: &Gpu,
        target: &Attachments,
        bindings: &Bindings,
        pipeline: &wgpu::RenderPipeline,
        scale: u32,
        depth: Option<&wgpu::BindGroup>,
    ) {
        let mut words = [0; 16];
        words[0] = scale;
        gpu.write_words(&self.uniform, words);
        let mut encoder = gpu.encoder();
        {
            let mut pass = if depth.is_some() {
                target.pass(
                    &mut encoder,
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    wgpu::LoadOp::Clear(1.0),
                )
            } else {
                target.color_only_pass(&mut encoder)
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings.color, &[]);
            if let Some(depth) = depth {
                pass.set_bind_group(1, depth, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
