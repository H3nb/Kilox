// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;

use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, DrawBatch3d, FilterMode,
    PipelineState3d, RenderError3d, TexEnvMode, Winding,
};

use super::{
    geometry::{Area, Geometry, STRIDE},
    target::{Attachments, COLOR, DEPTH},
    textures::Textures,
    Gpu, TransferStats3d,
};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Key {
    depth: Option<(wgpu::CompareFunction, bool)>,
    front_face: wgpu::FrontFace,
    cull: Option<wgpu::Face>,
    mask: wgpu::ColorWrites,
    blend: Option<wgpu::BlendState>,
}

pub(super) struct Draw {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    uniform: wgpu::Buffer,
    inputs: wgpu::BindGroup,
    pipelines: HashMap<Key, wgpu::RenderPipeline>,
    vertices: Option<wgpu::Buffer>,
    geometry: Geometry,
}

impl Draw {
    pub fn new(gpu: &Gpu, textures: &Textures) -> Self {
        let uniform = gpu.uniform("Kilox fixed-function state");
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox fixed-function uniforms"),
                entries: &[super::uniform_entry()],
            });
        let inputs = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox fixed-function uniforms"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Kilox fixed-function pipeline layout"),
                bind_group_layouts: &[Some(&layout), Some(&textures.layout)],
                immediate_size: 0,
            });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox fixed-function WGSL"),
                source: wgpu::ShaderSource::Wgsl(include_str!("fixed_function.wgsl").into()),
            });
        Self {
            shader,
            layout,
            uniform,
            inputs,
            pipelines: HashMap::new(),
            vertices: None,
            geometry: Geometry::default(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrow disjoint renderer resources for either target"
    )]
    pub fn render(
        &mut self,
        gpu: &Gpu,
        textures: &Textures,
        target: &Attachments,
        area: Area,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
        stats: &mut TransferStats3d,
    ) -> Result<(), RenderError3d> {
        let max_bytes = gpu.device.limits().max_buffer_size;
        let vertex_count = self
            .geometry
            .assemble(state, batch, target.size, max_bytes)?;
        if vertex_count == 0 {
            return Ok(());
        }
        let (texture, model) = textures.binding(state.textures[0])?;
        let key = Key::new(state, target.depth.is_some());
        if !self.pipelines.contains_key(&key) {
            self.pipelines
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
            let pipeline = gpu.checked(|| self.make_pipeline(gpu, key))?;
            self.pipelines.insert(key, pipeline);
            stats.draw_pipeline_creations += 1;
        }
        let pipeline = self
            .pipelines
            .get(&key)
            .ok_or(RenderError3d::BackendFailure)?;
        let size = self.geometry.bytes.len() as u64;
        if self
            .vertices
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size)
        {
            self.vertices = Some(gpu.checked(|| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Kilox fixed-function triangles"),
                    size: size.next_power_of_two().min(max_bytes) & !3,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?);
        }
        let vertices = self
            .vertices
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| {
            gpu.write_words(&self.uniform, words(state, model));
            gpu.queue.write_buffer(vertices, 0, &self.geometry.bytes);
            let mut encoder = gpu.encoder();
            {
                let mut pass = target.pass(&mut encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
                let vp = state.viewport;
                pass.set_viewport(
                    0.0,
                    0.0,
                    target.size.0 as f32,
                    target.size.1 as f32,
                    vp.min_depth.min(vp.max_depth),
                    vp.min_depth.max(vp.max_depth),
                );
                pass.set_scissor_rect(area.x, area.y, area.width, area.height);
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, vertices.slice(..size));
                pass.set_bind_group(0, &self.inputs, &[]);
                pass.set_bind_group(1, texture, &[]);
                pass.draw(0..vertex_count, 0..1);
            }
            gpu.queue.submit([encoder.finish()]);
        })?;
        stats.draw_submissions += 1;
        Ok(())
    }

    fn make_pipeline(&self, gpu: &Gpu, key: Key) -> wgpu::RenderPipeline {
        const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x3];
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox fixed-function pipeline"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: STRIDE as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    }],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: key.front_face,
                    cull_mode: key.cull,
                    ..Default::default()
                },
                depth_stencil: key.depth.map(|(compare, write)| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: key.blend,
                        write_mask: key.mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

impl Key {
    fn new(state: &PipelineState3d, has_depth: bool) -> Self {
        let depth = has_depth.then(|| {
            if state.depth_test {
                (depth_compare(state.depth_func), state.depth_write)
            } else {
                (wgpu::CompareFunction::Always, state.depth_write)
            }
        });
        let cull = match state.cull_mode {
            CullMode::Back => Some(wgpu::Face::Back),
            CullMode::Front => Some(wgpu::Face::Front),
            _ => None,
        };
        let front_face = if cull.is_some() && state.front_face == Winding::Cw {
            wgpu::FrontFace::Cw
        } else {
            wgpu::FrontFace::Ccw
        };
        let flags = [
            wgpu::ColorWrites::RED,
            wgpu::ColorWrites::GREEN,
            wgpu::ColorWrites::BLUE,
            wgpu::ColorWrites::ALPHA,
        ];
        let mask = flags.into_iter().zip(state.color_write_mask).fold(
            wgpu::ColorWrites::empty(),
            |mask, (flag, enabled)| if enabled { mask | flag } else { mask },
        );
        Self {
            depth,
            cull,
            front_face,
            mask,
            blend: state.blend.map(blend),
        }
    }
}

fn depth_compare(function: CompareFunc) -> wgpu::CompareFunction {
    use wgpu::CompareFunction as C;
    match function {
        CompareFunc::Never => C::Never,
        CompareFunc::Less => C::Less,
        CompareFunc::Equal => C::Equal,
        CompareFunc::Lequal => C::LessEqual,
        CompareFunc::Greater => C::Greater,
        CompareFunc::Notequal => C::NotEqual,
        CompareFunc::Gequal => C::GreaterEqual,
        CompareFunc::Always => C::Always,
    }
}

fn blend(func: BlendFunc) -> wgpu::BlendState {
    let operation = match func.equation {
        BlendEquation::Add => wgpu::BlendOperation::Add,
        BlendEquation::Subtract => wgpu::BlendOperation::Subtract,
        BlendEquation::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
    };
    let component = |src, dst, alpha| wgpu::BlendComponent {
        src_factor: blend_factor(src, alpha),
        dst_factor: blend_factor(dst, alpha),
        operation,
    };
    wgpu::BlendState {
        color: component(func.src_rgb, func.dst_rgb, false),
        alpha: component(func.src_alpha, func.dst_alpha, true),
    }
}

fn blend_factor(factor: BlendFactor, alpha: bool) -> wgpu::BlendFactor {
    use wgpu::BlendFactor as F;
    match factor {
        BlendFactor::Zero => F::Zero,
        BlendFactor::One => F::One,
        BlendFactor::SrcColor => {
            if alpha {
                F::SrcAlpha
            } else {
                F::Src
            }
        }
        BlendFactor::OneMinusSrcColor => {
            if alpha {
                F::OneMinusSrcAlpha
            } else {
                F::OneMinusSrc
            }
        }
        BlendFactor::DstColor => {
            if alpha {
                F::DstAlpha
            } else {
                F::Dst
            }
        }
        BlendFactor::OneMinusDstColor => {
            if alpha {
                F::OneMinusDstAlpha
            } else {
                F::OneMinusDst
            }
        }
        BlendFactor::SrcAlpha => F::SrcAlpha,
        BlendFactor::SrcAlphaSaturate => {
            if alpha {
                F::One
            } else {
                F::SrcAlphaSaturated
            }
        }
        BlendFactor::OneMinusSrcAlpha => F::OneMinusSrcAlpha,
        BlendFactor::DstAlpha => F::DstAlpha,
        BlendFactor::OneMinusDstAlpha => F::OneMinusDstAlpha,
    }
}

fn words(state: &PipelineState3d, model: u32) -> [u32; 16] {
    let mut words = [0; 16];
    if let Some(unit) = state.textures[0] {
        words[..4].copy_from_slice(&unit.env_color.map(f32::to_bits));
        words[4] = filter(unit.min_filter);
        words[5] = filter(unit.mag_filter);
        words[6] = match unit.env_mode {
            TexEnvMode::Modulate => 0,
            TexEnvMode::Decal => 1,
            TexEnvMode::Blend => 2,
            TexEnvMode::Replace => 3,
            TexEnvMode::Add => 4,
        };
        words[7] = model;
        words[11] = 1;
    }
    let (compare, reference) = state.alpha_test.unwrap_or((CompareFunc::Always, 0.0));
    words[8] = u32::from(state.perspective_correction);
    words[9] = match compare {
        CompareFunc::Never => 0,
        CompareFunc::Less => 1,
        CompareFunc::Equal => 2,
        CompareFunc::Lequal => 3,
        CompareFunc::Greater => 4,
        CompareFunc::Notequal => 5,
        CompareFunc::Gequal => 6,
        CompareFunc::Always => 7,
    };
    words[10] = (reference.clamp(0.0, 1.0) * 255.0).round() as u32;
    words
}

fn filter(filter: FilterMode) -> u32 {
    match filter {
        FilterMode::Nearest => 0,
        FilterMode::Linear => 1,
        FilterMode::NearestMipmapNearest => 2,
        FilterMode::LinearMipmapNearest => 3,
        FilterMode::NearestMipmapLinear => 4,
        FilterMode::LinearMipmapLinear => 5,
    }
}
