// SPDX-License-Identifier: GPL-3.0-only
//! Bounded resident text atlas with dynamic-offset batching and scale-invariant HD layout.

mod atlas;
mod unifont;

use std::num::NonZeroU64;

use kilox_graphics::graphics::text::BitmapFont;
use kilox_host::{FontFace2d, FontSpec, Point, RenderError3d};

use super::super::{
    geometry::Area,
    target::{Attachments, COLOR},
    Gpu,
};
use super::{composite::Composite, draw2d::Bounds};

pub(crate) use self::atlas::load_embedded_outline_slices;
use self::atlas::{desired_page_size, physical, push_instance_px, Atlas, Key, PAGES};

const INSTANCE_BYTES: usize = 32;
const INITIAL_INSTANCE_CAP: usize = 4096 * INSTANCE_BYTES;
const RING_STRIDE: usize = 256;
const RING_SLOTS: usize = 128;
const RING_BYTES: usize = RING_STRIDE * RING_SLOTS;
const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Sint32x4, 1 => Uint32x4];

pub(super) struct TextRun<'a> {
    pub area: Area,
    pub units: &'a [u16],
    pub font: FontSpec,
    pub origin: Point,
    pub color: u32,
}

pub(super) enum TextOutcome {
    Drawn,
    Fallback,
    NeedsFlush,
}

pub(super) struct Text {
    atlas: Atlas,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    params_staging: Vec<u8>,
    slot_count: usize,
    pinned_batch: u8,
    binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
    run_instances: Vec<u8>,
    batch_instances: Vec<u8>,
    instance_buffer: wgpu::Buffer,
}

impl Text {
    pub(super) fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
        let atlas = Atlas::new(gpu)?;
        let (pipeline, bind_group_layout, params, instance_buffer) = gpu.checked(|| {
            let shader = gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Kilox HD text"),
                    source: wgpu::ShaderSource::Wgsl(
                        concat!(include_str!("source_over.wgsl"), include_str!("text.wgsl")).into(),
                    ),
                });
            let bind_group_layout =
                gpu.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("Kilox HD text layout"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: true,
                                    min_binding_size: NonZeroU64::new(64),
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
                                    view_dimension: wgpu::TextureViewDimension::D2Array,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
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
                        label: Some("Kilox HD text pipeline layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    });
            let pipeline = gpu
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Kilox HD text"),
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
            let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Kilox HD text parameters ring"),
                size: RING_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let instance_buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Kilox HD glyph quads"),
                size: INITIAL_INSTANCE_CAP as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            (pipeline, bind_group_layout, params, instance_buffer)
        })?;
        Ok(Self {
            atlas,
            pipeline,
            bind_group_layout,
            params,
            params_staging: vec![0u8; RING_BYTES],
            slot_count: 0,
            pinned_batch: 0,
            binding: None,
            run_instances: Vec::new(),
            batch_instances: Vec::new(),
            instance_buffer,
        })
    }

    pub(super) fn attachment_bytes(&self) -> u64 {
        u64::from(self.atlas.page_size) * u64::from(self.atlas.page_size) * PAGES as u64
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if self.slot_count > 0 {
            let params_len = self.slot_count * RING_STRIDE;
            gpu.queue
                .write_buffer(&self.params, 0, &self.params_staging[..params_len]);
            if !self.batch_instances.is_empty() {
                gpu.queue
                    .write_buffer(&self.instance_buffer, 0, &self.batch_instances);
            }
            self.slot_count = 0;
            self.pinned_batch = 0;
            self.batch_instances.clear();
        }
    }

    pub(super) fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        composite: &mut Composite,
        run: TextRun<'_>,
    ) -> Result<TextOutcome, RenderError3d> {
        let style = u8::from(run.font.bold) | (u8::from(run.font.italic) << 1);
        let mono = match run.font.face {
            FontFace2d::Monospace => true,
            FontFace2d::System | FontFace2d::Proportional => false,
            _ => return Ok(TextOutcome::Fallback),
        };
        let bitmap = BitmapFont::with_appearance(run.font.height, mono, style);
        if bitmap.height() != u32::from(run.font.height)
            || bitmap.baseline() != u32::from(run.font.baseline)
        {
            return Ok(TextOutcome::Fallback);
        }
        let scale = screen.size.scale;
        let height = bitmap.height() * scale;
        let y = i64::from(run.origin.y);
        let top = i64::from(run.area.y);
        let bottom = top + i64::from(run.area.height);
        if y >= bottom || y + i64::from(bitmap.height()) <= top {
            return Ok(TextOutcome::Drawn);
        }
        if self.slot_count >= RING_SLOTS {
            return Ok(TextOutcome::NeedsFlush);
        }
        let needed_page = desired_page_size(scale, gpu.device.limits().max_texture_dimension_2d);
        if needed_page > self.atlas.page_size {
            if self.slot_count > 0 {
                return Ok(TextOutcome::NeedsFlush);
            }
            if self.atlas.ensure_page_size(gpu, needed_page)? {
                self.binding = None;
            }
        }
        if height > self.atlas.page_size {
            return Ok(TextOutcome::Fallback);
        }
        let clip_phys = screen.size.scissor(run.area);
        let clip_left = clip_phys.x as i64;
        let clip_right = clip_left + i64::from(clip_phys.width);
        let clip_top = clip_phys.y as i64;
        let clip_bottom = clip_top + i64::from(clip_phys.height);

        let left = i64::from(run.area.x);
        let right = left + i64::from(run.area.width);
        let mut x = i64::from(run.origin.x);
        let mut pinned = self.pinned_batch;
        let mut min_phys_x = i64::MAX;
        let mut max_phys_x = i64::MIN;
        let phys_y = physical(y, scale);
        let margin = i64::from(bitmap.height()).max(16);
        self.run_instances.clear();
        for unit in run.units {
            // Allow glyphs with negative left bearings just past the right clip edge.
            if x >= right + margin {
                break;
            }
            let glyph = bitmap.glyph_layout(*unit);
            let advance = i64::from(glyph.advance());
            let end = x + advance;
            if end + margin > left && advance > 0 {
                let key = Key {
                    unit: glyph.code_unit(),
                    height,
                    style,
                    mono,
                    logical_height: run.font.height,
                };
                let Some(slot) = self.atlas.glyph(gpu, key, glyph, height, &mut pinned)? else {
                    return Ok(if self.slot_count > 0 {
                        TextOutcome::NeedsFlush
                    } else {
                        TextOutcome::Fallback
                    });
                };
                if slot.width != 0 {
                    let qx = physical(x, scale) + slot.left_px;
                    let qx64 = i64::from(qx);
                    let qend64 = qx64 + i64::from(slot.width);
                    if qend64 > clip_left && qx64 < clip_right {
                        push_instance_px(
                            &mut self.run_instances,
                            qx,
                            phys_y,
                            slot.width,
                            slot.height,
                            slot.x,
                            slot.y,
                            slot.layer,
                        )?;
                        min_phys_x = min_phys_x.min(qx64);
                        max_phys_x = max_phys_x.max(qend64);
                    }
                }
            }
            x = end;
        }
        let underline = if run.font.underlined {
            let line_area = Bounds::from_size(
                (i64::from(run.origin.x), y),
                x - i64::from(run.origin.x),
                i64::from(bitmap.height()),
            )
            .clip(run.area);
            if let Some(line_area) = line_area {
                let u_area = screen.size.scissor(line_area);
                let base = y + i64::from(bitmap.baseline());
                let base_px = physical(base, scale);
                push_instance_px(
                    &mut self.run_instances,
                    u_area.x as i32,
                    base_px,
                    u_area.width,
                    scale,
                    0,
                    0,
                    u32::MAX,
                )?;
                min_phys_x = min_phys_x.min(i64::from(u_area.x));
                max_phys_x = max_phys_x.max(i64::from(u_area.x) + i64::from(u_area.width));
                base_px
            } else {
                -(scale as i32)
            }
        } else {
            // No physical row can overlap the disabled underline.
            -(scale as i32)
        };
        if self.run_instances.is_empty() || min_phys_x >= max_phys_x {
            return Ok(TextOutcome::Drawn);
        }
        let sc_x0 = min_phys_x.max(clip_left);
        let sc_x1 = max_phys_x.min(clip_right);
        let sc_y0 = i64::from(phys_y).max(clip_top);
        let sc_y1 = (i64::from(phys_y) + i64::from(height)).min(clip_bottom);
        if sc_x0 >= sc_x1 || sc_y0 >= sc_y1 {
            return Ok(TextOutcome::Drawn);
        }
        let total_needed = self.batch_instances.len() + self.run_instances.len();
        if total_needed as u64 > self.instance_buffer.size() {
            if self.slot_count > 0 {
                return Ok(TextOutcome::NeedsFlush);
            }
            self.instance_buffer = gpu.checked(|| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Kilox HD glyph quads"),
                    size: total_needed.next_power_of_two() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?;
        }
        let scissor = Area {
            x: sc_x0 as u32,
            y: sc_y0 as u32,
            width: (sc_x1 - sc_x0) as u32,
            height: (sc_y1 - sc_y0) as u32,
        };
        self.pinned_batch = pinned;
        let previous = composite.destination(gpu, screen.size)?;
        self.record(
            gpu, encoder, screen, previous, scissor, run.color, underline,
        )?;
        Ok(TextOutcome::Drawn)
    }
}

#[cfg(test)]
mod tests {
    use super::atlas::{load_embedded_outlines, Atlas, Key, PAGES};
    use super::*;
    use ab_glyph::{point, Font, PxScale};
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn embedded_subset_outlines_decode_all_six_faces() {
        let fonts = load_embedded_outlines().expect("compressed subset Fira outlines");
        for (idx, font) in fonts.iter().enumerate() {
            assert!(
                font.units_per_em().is_some(),
                "face {idx} missing units_per_em"
            );
            let samples: &[char] = if idx < 4 {
                &['A', 'g', '0', 'é', 'Ω', 'Ж', 'ệ']
            } else {
                &['A', 'g', '0', 'é', 'Ω', 'Ж']
            };
            for &ch in samples {
                let id = font.glyph_id(ch);
                assert_ne!(id.0, 0, "face {idx} missing glyph for {ch:?}");
                let scaled = id.with_scale_and_position(PxScale::from(32.0), point(0.0, 24.0));
                assert!(
                    font.outline_glyph(scaled).is_some(),
                    "face {idx} missing outline for {ch:?}"
                );
            }
        }
    }

    #[test]
    fn desired_page_size_scales_for_high_resolutions_within_device_limits() {
        assert_eq!(desired_page_size(1, 8192), 512);
        assert_eq!(desired_page_size(4, 8192), 512);
        assert_eq!(desired_page_size(6, 8192), 1024);
        assert_eq!(desired_page_size(8, 8192), 1024);
        assert_eq!(desired_page_size(12, 8192), 2048);
        assert_eq!(desired_page_size(16, 8192), 2048);
        assert_eq!(desired_page_size(16, 1024), 1024);
    }

    #[test]
    fn atlas_evicts_the_least_recent_page_except_pages_used_by_current_draw() {
        let Some((_serial, device, queue)) = crate::tests::test_device() else {
            return;
        };
        let gpu = Gpu {
            device,
            queue,
            lost: Arc::new(AtomicBool::new(false)),
        };
        let mut atlas = Atlas::new(&gpu).unwrap();
        let page = atlas.page_size;
        let key = |unit| Key {
            unit,
            height: 32,
            style: 0,
            mono: false,
            logical_height: 16,
        };
        for layer in 0..PAGES as u32 {
            let slot = atlas.allocate((page, page), 0).unwrap();
            assert_eq!(slot.layer, layer);
            atlas.pages[layer as usize].last_use = u64::from(layer);
            atlas.entries.insert(key(layer as u16), slot);
        }
        assert!(atlas.allocate((page, page), 0b1111).is_none());
        assert_eq!(atlas.entries.len(), PAGES);
        let slot = atlas.allocate((page, page), 0b0001).unwrap();
        assert_eq!(slot.layer, 1);
        assert!(atlas.entries.contains_key(&key(0)));
        assert!(!atlas.entries.contains_key(&key(1)));
        let slot = atlas.allocate((page, page), 0b0010).unwrap();
        assert_eq!(slot.layer, 0);
        assert!(!atlas.entries.contains_key(&key(0)));
    }
}
