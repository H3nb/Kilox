// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;

use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, DrawBatch3d, PipelineState3d,
    RenderError3d, Winding,
};

use super::{
    geometry::{topology, Area, Geometry, STRIDE},
    target::{Attachments, COLOR, DEPTH},
    textures::Textures,
    uniform, Gpu, TransferStats3d,
};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Key {
    topology: wgpu::PrimitiveTopology,
    shader_depth: bool,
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
        let uniform = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox fixed-function state"),
            size: uniform::UNIFORM_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox fixed-function uniforms"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(uniform::UNIFORM_SIZE as u64),
                    },
                    ..super::uniform_entry()
                }],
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
                bind_group_layouts: &[
                    Some(&layout),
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
                    label: Some("Kilox fixed-function geometry"),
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
            gpu.queue.write_buffer(
                &self.uniform,
                0,
                &uniform::encode(state, [model0, model1], topology, target.size.scale),
            );
            gpu.queue.write_buffer(vertices, 0, &self.geometry.bytes);
            let mut encoder = gpu.encoder();
            {
                let mut pass = target.pass(&mut encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
                let vp = state.viewport;
                pass.set_viewport(
                    0.0,
                    0.0,
                    target.size.physical.0 as f32,
                    target.size.physical.1 as f32,
                    vp.min_depth.min(vp.max_depth),
                    vp.min_depth.max(vp.max_depth),
                );
                let area = target.size.scissor(area);
                pass.set_scissor_rect(area.x, area.y, area.width, area.height);
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, vertices.slice(..size));
                pass.set_bind_group(0, &self.inputs, &[]);
                pass.set_bind_group(1, texture0, &[]);
                pass.set_bind_group(2, texture1, &[]);
                pass.draw(0..vertex_count, 0..1);
            }
            gpu.queue.submit([encoder.finish()]);
        })?;
        stats.draw_submissions += 1;
        Ok(())
    }

    fn make_pipeline(&self, gpu: &Gpu, key: Key) -> wgpu::RenderPipeline {
        const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
            3 => Float32x3, 4 => Float32x3, 5 => Float32x3
        ];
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
                    topology: key.topology,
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
                    entry_point: Some(if key.shader_depth { "fs_offset" } else { "fs" }),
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
    fn new(
        state: &PipelineState3d,
        has_depth: bool,
        topology: wgpu::PrimitiveTopology,
        scale: u32,
    ) -> Self {
        let depth = has_depth.then(|| {
            if state.depth_test {
                (depth_compare(state.depth_func), state.depth_write)
            } else {
                (wgpu::CompareFunction::Always, state.depth_write)
            }
        });
        let triangles = topology == wgpu::PrimitiveTopology::TriangleList;
        let shader_depth = has_depth
            && triangles
            && (state.polygon_offset_factor != 0.0 || state.polygon_offset_units != 0.0);
        let cull = match (triangles, state.cull_mode) {
            (true, CullMode::Back) => Some(wgpu::Face::Back),
            (true, CullMode::Front) => Some(wgpu::Face::Front),
            _ => None,
        };
        let uses_winding =
            triangles && (cull.is_some() || (state.lighting_enabled && state.two_sided_lighting));
        let front_face = if uses_winding && state.front_face == Winding::Cw {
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
            topology: if scale > 1 {
                wgpu::PrimitiveTopology::TriangleList
            } else {
                topology
            },
            shader_depth,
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
