// SPDX-License-Identifier: GPL-3.0-only
//! GPU 2x2 box-filter mipmap chain generation for supersampled HD presentation.

use kilox_host::RenderError3d;

use super::{target::COLOR, Gpu};

const SHADER: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Out {
    let p = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0))[i];
    return Out(vec4f(p, 0.0, 1.0), vec2f(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4f {
    return textureSample(src_tex, src_sampler, in.uv);
}
"#;

/// Returns the mip level count for a published screen at `scale` (down to 1x logical).
pub(super) fn level_count(physical: (u32, u32), scale: u32) -> u32 {
    if scale <= 1 {
        return 1;
    }
    let min_dim = physical.0.min(physical.1).max(1);
    let max_mips = min_dim.ilog2() + 1;
    (scale.ilog2() + 1).min(max_mips)
}

struct CachedChain {
    texture: wgpu::Texture,
    passes: Vec<(wgpu::BindGroup, wgpu::TextureView)>,
}

pub(super) struct MipmapGenerator {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    cached: Option<CachedChain>,
}

impl MipmapGenerator {
    pub(super) fn new(gpu: &Gpu) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox HD mipmap downsample"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox HD mipmap pipeline"),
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
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Kilox HD mipmap linear sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            cached: None,
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.cached = None;
    }

    pub(super) fn record(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Result<(), RenderError3d> {
        let levels = texture.mip_level_count();
        if levels <= 1 {
            return Ok(());
        }
        let needs_rebuild = self
            .cached
            .as_ref()
            .is_none_or(|chain| chain.texture != *texture);
        if needs_rebuild {
            let layout = self.pipeline.get_bind_group_layout(0);
            let passes = gpu.checked(|| {
                let mut passes = Vec::with_capacity((levels - 1) as usize);
                for level in 1..levels {
                    let src_view = texture.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level - 1,
                        mip_level_count: Some(1),
                        ..Default::default()
                    });
                    let dst_view = texture.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..Default::default()
                    });
                    let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Kilox mipmap level source"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&src_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.sampler),
                            },
                        ],
                    });
                    passes.push((bind_group, dst_view));
                }
                passes
            })?;
            self.cached = Some(CachedChain {
                texture: texture.clone(),
                passes,
            });
        }
        let chain = self.cached.as_ref().ok_or(RenderError3d::BackendFailure)?;
        for (bind_group, dst_view) in &chain.passes {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Kilox mipmap level pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }
}
