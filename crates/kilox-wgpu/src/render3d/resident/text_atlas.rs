// SPDX-License-Identifier: GPL-3.0-only
//! Bounded resident text atlas with dynamic-offset batching and scale-invariant HD layout.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use kilox_graphics::graphics::text::{BitmapFont, GlyphLayout, OutlineFace};
use kilox_host::{FontFace2d, FontSpec, Point, RenderError3d};

use super::super::{
    geometry::{self, Area},
    target::{Attachments, COLOR},
    Gpu,
};
use super::{
    composite::{snapshot, Composite},
    draw2d::Bounds,
};

const MIN_PAGE: u32 = 512;
const MAX_PAGE: u32 = 2048;
const PAGES: usize = 4;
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
        self.run_instances.clear();
        for unit in run.units {
            // Allow glyphs with negative left bearings just past the right clip edge.
            if x >= right + 16 {
                break;
            }
            let glyph = bitmap.glyph_layout(*unit);
            let advance = i64::from(glyph.advance());
            let end = x + advance;
            if end + 16 > left && advance > 0 {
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

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        previous: &wgpu::Texture,
        area: Area,
        color: u32,
        underline: i32,
    ) -> Result<(), RenderError3d> {
        if self
            .binding
            .as_ref()
            .is_none_or(|(texture, _)| texture != previous)
        {
            let group = gpu.checked(|| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Kilox glyph atlas sources"),
                    layout: &self.bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.params,
                                offset: 0,
                                size: NonZeroU64::new(64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.atlas.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(
                                &previous.create_view(&Default::default()),
                            ),
                        },
                    ],
                })
            })?;
            self.binding = Some((previous.clone(), group));
        }
        let first_instance = (self.batch_instances.len() / INSTANCE_BYTES) as u32;
        let count = (self.run_instances.len() / INSTANCE_BYTES) as u32;
        geometry::reserve(&mut self.batch_instances, self.run_instances.len())?;
        self.batch_instances.extend_from_slice(&self.run_instances);

        let dynamic_offset = (self.slot_count * RING_STRIDE) as u32;
        let params = [
            (screen.size.physical.0 as f32).to_bits(),
            (screen.size.physical.1 as f32).to_bits(),
            color,
            underline as u32,
            screen.size.scale,
        ];
        let dest = &mut self.params_staging[dynamic_offset as usize..dynamic_offset as usize + 20];
        for (out, word) in dest.as_chunks_mut::<4>().0.iter_mut().zip(params) {
            *out = word.to_le_bytes();
        }
        self.slot_count += 1;

        let (_, group) = self.binding.as_ref().ok_or(RenderError3d::BackendFailure)?;
        snapshot(encoder, screen, previous, area);
        let mut pass = screen.pass(encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[dynamic_offset]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        pass.draw(0..4, first_instance..first_instance + count);
        Ok(())
    }
}

fn desired_page_size(scale: u32, max_dim: u32) -> u32 {
    let target = if scale <= 4 {
        MIN_PAGE
    } else if scale <= 8 {
        1024
    } else {
        MAX_PAGE
    };
    let cap = max_dim.min(MAX_PAGE);
    let mut page = MIN_PAGE.min(cap);
    while page < target && page.saturating_mul(2) <= cap {
        page *= 2;
    }
    page
}

fn physical(origin: i64, scale: u32) -> i32 {
    (origin * i64::from(scale)) as i32
}

#[allow(clippy::too_many_arguments)]
fn push_instance_px(
    bytes: &mut Vec<u8>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    atlas_x: u32,
    atlas_y: u32,
    layer: u32,
) -> Result<(), RenderError3d> {
    geometry::reserve(bytes, INSTANCE_BYTES)?;
    for word in [
        x as u32, y as u32, width, height, atlas_x, atlas_y, layer, 0,
    ] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    unit: u16,
    height: u32,
    style: u8,
    mono: bool,
    logical_height: u8,
}

#[derive(Clone, Copy)]
struct Slot {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    left_px: i32,
    layer: u32,
}

#[derive(Clone, Copy, Default)]
struct Page {
    x: u32,
    y: u32,
    row_height: u32,
    last_use: u64,
}

impl Page {
    fn place(&mut self, page_size: u32, (w, h): (u32, u32)) -> Option<(u32, u32)> {
        if w > page_size || h > page_size {
            return None;
        }
        let (x, y, row_height) = if self.x + w > page_size {
            (0, self.y + self.row_height, 0)
        } else {
            (self.x, self.y, self.row_height)
        };
        if y + h > page_size {
            return None;
        }
        self.x = x + w;
        self.y = y;
        self.row_height = row_height.max(h);
        Some((x, y))
    }
}

struct Atlas {
    page_size: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    fonts: [FontRef<'static>; 6],
    entries: HashMap<Key, Slot>,
    pages: [Page; PAGES],
    pixels: Vec<u8>,
    clock: u64,
}

impl Atlas {
    fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
        let fonts = load_embedded_outlines()?;
        let page_size = MIN_PAGE.min(gpu.device.limits().max_texture_dimension_2d);
        let (texture, view) = create_atlas_texture(gpu, page_size)?;
        Ok(Self {
            page_size,
            texture,
            view,
            fonts,
            entries: HashMap::new(),
            pages: [Page::default(); PAGES],
            pixels: Vec::new(),
            clock: 0,
        })
    }

    fn ensure_page_size(&mut self, gpu: &Gpu, needed: u32) -> Result<bool, RenderError3d> {
        if needed <= self.page_size {
            return Ok(false);
        }
        let (texture, view) = create_atlas_texture(gpu, needed)?;
        self.page_size = needed;
        self.texture = texture;
        self.view = view;
        self.entries.clear();
        self.pages = [Page::default(); PAGES];
        Ok(true)
    }

    fn glyph(
        &mut self,
        gpu: &Gpu,
        key: Key,
        glyph: GlyphLayout,
        height: u32,
        pinned: &mut u8,
    ) -> Result<Option<Slot>, RenderError3d> {
        self.clock = self.clock.wrapping_add(1);
        let slot = if let Some(&slot) = self.entries.get(&key) {
            slot
        } else {
            let (width, left_px) = self.bake(key, glyph, height)?;
            if width == 0 {
                let empty = Slot {
                    x: 0,
                    y: 0,
                    width: 0,
                    height,
                    left_px: 0,
                    layer: 0,
                };
                self.entries
                    .try_reserve(1)
                    .map_err(|_| RenderError3d::AllocationFailed)?;
                self.entries.insert(key, empty);
                return Ok(Some(empty));
            }
            let Some(mut slot) = self.allocate((width, height), *pinned) else {
                return Ok(None);
            };
            slot.width = width;
            slot.height = height;
            slot.left_px = left_px;
            self.entries
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: slot.x,
                        y: slot.y,
                        z: slot.layer,
                    },
                    ..self.texture.as_image_copy()
                },
                &self.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.entries.insert(key, slot);
            slot
        };
        if slot.width != 0 {
            self.pages[slot.layer as usize].last_use = self.clock;
            *pinned |= 1 << slot.layer;
        }
        Ok(Some(slot))
    }

    fn allocate(&mut self, size: (u32, u32), pinned: u8) -> Option<Slot> {
        for (layer, page) in self.pages.iter_mut().enumerate() {
            if let Some((x, y)) = page.place(self.page_size, size) {
                return Some(Slot {
                    x,
                    y,
                    width: size.0,
                    height: size.1,
                    left_px: 0,
                    layer: layer as u32,
                });
            }
        }
        // Previously issued commands are already ordered on the shared queue.
        // An unsubmitted batch must keep every page it references intact.
        let (layer, page) = self
            .pages
            .iter_mut()
            .enumerate()
            .filter(|(layer, _)| pinned & (1 << layer) == 0)
            .min_by_key(|(_, page)| page.last_use)?;
        self.entries
            .retain(|_, slot| slot.width == 0 || slot.layer != layer as u32);
        *page = Page::default();
        let (x, y) = page.place(self.page_size, size)?;
        Some(Slot {
            x,
            y,
            width: size.0,
            height: size.1,
            left_px: 0,
            layer: layer as u32,
        })
    }

    fn bake(
        &mut self,
        key: Key,
        layout: GlyphLayout,
        height: u32,
    ) -> Result<(u32, i32), RenderError3d> {
        let scale = height / u32::from(key.logical_height);
        let Some(face) = layout.outline_face() else {
            let width = layout.advance() * scale;
            if width > self.page_size {
                return Ok((width, 0));
            }
            self.pixels.clear();
            let len = width as usize * height as usize;
            geometry::reserve(&mut self.pixels, len)?;
            self.pixels.resize(len, 0);
            for (row, output) in self.pixels.chunks_exact_mut(width as usize).enumerate() {
                let mask = layout.row_mask(row as u32 / scale);
                for (x, pixel) in output.iter_mut().enumerate() {
                    *pixel = if mask & (1 << (x as u32 / scale)) == 0 {
                        0
                    } else {
                        255
                    };
                }
            }
            return Ok((width, 0));
        };
        let (font_index, shear) = match face {
            OutlineFace::SansRegular => (0, false),
            OutlineFace::SansBold => (1, false),
            OutlineFace::SansItalic => (2, false),
            OutlineFace::SansBoldItalic => (3, false),
            OutlineFace::MonoRegular => (4, false),
            OutlineFace::MonoBold => (5, false),
            OutlineFace::MonoItalic => (4, true),
            OutlineFace::MonoBoldItalic => (5, true),
        };
        let font = &self.fonts[font_index];
        let unit = char::from_u32(u32::from(key.unit)).ok_or(RenderError3d::BackendFailure)?;
        let em = font.units_per_em().ok_or(RenderError3d::BackendFailure)?;
        let line = BitmapFont::with_appearance(key.logical_height, key.mono, key.style);
        let ppem = line.ppem() * scale;
        let baseline = line.baseline() * scale;
        let id = font.glyph_id(unit);
        let px_scale = PxScale::from(ppem as f32 * font.height_unscaled() / em);
        // Optically center each glyph within its integer-rounded MIDP advance cell
        // so inter-letter rhythm stays even at high scales without changing logical metrics.
        let ideal_advance = font.as_scaled(px_scale).h_advance(id);
        let cell_advance = (layout.advance() * scale) as f32;
        let center_shift =
            ((cell_advance - ideal_advance) * 0.5).clamp(-(scale as f32), scale as f32);
        let glyph = id.with_scale_and_position(px_scale, point(center_shift, baseline as f32));
        let Some(outline) = font.outline_glyph(glyph) else {
            return Ok((0, 0));
        };
        let bounds = outline.px_bounds();
        let left_px = bounds.min.x.floor() as i32;
        let top_px = bounds.min.y.floor() as i32;
        let raw_width = (bounds.max.x.ceil() as i32 - left_px).max(0) as u32;
        let max_shear = if shear {
            height.saturating_sub(1) / 5
        } else {
            0
        };
        let width = raw_width + max_shear;
        if width == 0 || width > self.page_size {
            return Ok((width, left_px));
        }
        self.pixels.clear();
        let len = width as usize * height as usize;
        geometry::reserve(&mut self.pixels, len)?;
        self.pixels.resize(len, 0);
        outline.draw(|gx, gy, coverage| {
            let py = top_px + gy as i32;
            if (0..height as i32).contains(&py) {
                let row_shear = if shear {
                    ((height.saturating_sub(1) - py as u32) / 5) as i32
                } else {
                    0
                };
                let px = gx as i32 + row_shear;
                if (0..width as i32).contains(&px) {
                    let value = (coverage * 255.0).round() as u8;
                    let slot = &mut self.pixels[py as usize * width as usize + px as usize];
                    *slot = (*slot).max(value);
                }
            }
        });
        Ok((width, left_px))
    }
}

fn create_atlas_texture(
    gpu: &Gpu,
    page_size: u32,
) -> Result<(wgpu::Texture, wgpu::TextureView), RenderError3d> {
    gpu.checked(|| {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Kilox R8 glyph atlas"),
            size: wgpu::Extent3d {
                width: page_size,
                height: page_size,
                depth_or_array_layers: PAGES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        (texture, view)
    })
}

const OUTLINES_ZLIB: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/fira-4.202/outlines.bin.zlib"
));
const MAX_OUTLINES_BYTES: usize = 2 * 1024 * 1024;
const OUTLINE_FACE_COUNT: usize = 6;

fn load_font(data: &'static [u8]) -> Result<FontRef<'static>, RenderError3d> {
    FontRef::try_from_slice(data).map_err(|_| RenderError3d::BackendFailure)
}

pub(crate) fn load_embedded_outline_slices(
) -> Result<[&'static [u8]; OUTLINE_FACE_COUNT], RenderError3d> {
    static ARCHIVE: OnceLock<Option<Box<[u8]>>> = OnceLock::new();
    let archive = ARCHIVE
        .get_or_init(|| {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                OUTLINES_ZLIB,
                MAX_OUTLINES_BYTES,
            )
            .ok()
            .map(Vec::into_boxed_slice)
        })
        .as_deref()
        .ok_or(RenderError3d::BackendFailure)?;
    let header_len = 8 + OUTLINE_FACE_COUNT * 4;
    if archive.get(..8) != Some(b"KXFTTF01".as_slice()) || archive.len() < header_len {
        return Err(RenderError3d::BackendFailure);
    }
    let mut slices: [&'static [u8]; OUTLINE_FACE_COUNT] = [&[]; OUTLINE_FACE_COUNT];
    let mut cursor = header_len;
    for (index, slot) in slices.iter_mut().enumerate() {
        let len_bytes: [u8; 4] = archive
            .get(8 + index * 4..12 + index * 4)
            .and_then(|s| s.try_into().ok())
            .ok_or(RenderError3d::BackendFailure)?;
        let len = u32::from_le_bytes(len_bytes) as usize;
        let end = cursor
            .checked_add(len)
            .ok_or(RenderError3d::BackendFailure)?;
        *slot = archive
            .get(cursor..end)
            .ok_or(RenderError3d::BackendFailure)?;
        cursor = end;
    }
    if cursor != archive.len() {
        return Err(RenderError3d::BackendFailure);
    }
    Ok(slices)
}

fn load_embedded_outlines() -> Result<[FontRef<'static>; OUTLINE_FACE_COUNT], RenderError3d> {
    let slices = load_embedded_outline_slices()?;
    Ok([
        load_font(slices[0])?,
        load_font(slices[1])?,
        load_font(slices[2])?,
        load_font(slices[3])?,
        load_font(slices[4])?,
        load_font(slices[5])?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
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
