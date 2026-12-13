// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-function render pipeline key and creation helpers.

use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, PipelineState3d, Winding,
};

use super::super::{
    geometry::STRIDE,
    target::{COLOR, DEPTH},
    Gpu,
};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) struct Key {
    topology: wgpu::PrimitiveTopology,
    shader_depth: bool,
    depth: Option<(wgpu::CompareFunction, bool)>,
    front_face: wgpu::FrontFace,
    cull: Option<wgpu::Face>,
    mask: wgpu::ColorWrites,
    blend: Option<wgpu::BlendState>,
}

impl Key {
    pub(super) fn new(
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

pub(super) fn make_pipeline(
    gpu: &Gpu,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    key: Key,
) -> wgpu::RenderPipeline {
    const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
        3 => Float32x3, 4 => Float32x3, 5 => Float32x3
    ];
    let pipeline = gpu
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Kilox fixed-function pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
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
                module: shader,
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
        });
    // Probe pipeline validity inside the active error scope so a destroyed
    // device fails pipeline creation immediately instead of caching an invalid
    // handle until batch flush.
    let _ = pipeline.get_bind_group_layout(0);
    pipeline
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
