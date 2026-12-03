// SPDX-License-Identifier: GPL-3.0-only
//! Bounded resident text atlas. Bitmap and outline glyphs share logical cells.

use std::collections::HashMap;

use ab_glyph::{point, Font, FontRef, PxScale};
use kilox_graphics::graphics::text::{BitmapFont, GlyphLayout};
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

const PAGE: u32 = 512;
const PAGES: usize = 4;
const INSTANCE_BYTES: usize = 32;
const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Sint32x4, 1 => Uint32x4];

pub(super) struct TextRun<'a> {
    pub area: Area,
    pub units: &'a [u16],
    pub font: FontSpec,
    pub origin: Point,
    pub color: u32,
}

pub(super) struct Text {
    atlas: Atlas,
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
    instances: Vec<u8>,
    instance_buffer: Option<wgpu::Buffer>,
}

impl Text {
    pub(super) fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
        let atlas = Atlas::new(gpu)?;
        let (pipeline, params) = gpu.checked(|| {
            let shader = gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Kilox HD text"),
                    source: wgpu::ShaderSource::Wgsl(
                        concat!(include_str!("source_over.wgsl"), include_str!("text.wgsl")).into(),
                    ),
                });
            let pipeline = gpu
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Kilox HD text"),
                    layout: None,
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
            (pipeline, gpu.uniform("Kilox HD text parameters"))
        })?;
        Ok(Self {
            atlas,
            pipeline,
            params,
            binding: None,
            instances: Vec::new(),
            instance_buffer: None,
        })
    }

    pub(super) fn attachment_bytes(&self) -> u64 {
        u64::from(PAGE) * u64::from(PAGE) * PAGES as u64
    }

    pub(super) fn draw(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        composite: &mut Composite,
        run: TextRun<'_>,
    ) -> Result<bool, RenderError3d> {
        let style = u8::from(run.font.bold) | (u8::from(run.font.italic) << 1);
        let mono = match run.font.face {
            FontFace2d::Monospace => true,
            FontFace2d::System | FontFace2d::Proportional => false,
            _ => return Ok(false),
        };
        let bitmap = BitmapFont::with_appearance(run.font.height, mono, style);
        if bitmap.height() != u32::from(run.font.height)
            || bitmap.baseline() != u32::from(run.font.baseline)
        {
            return Ok(false);
        }
        let scale = screen.size.scale;
        let height = bitmap.height() * scale;
        let y = i64::from(run.origin.y);
        let top = i64::from(run.area.y);
        let bottom = top + i64::from(run.area.height);
        if y >= bottom || y + i64::from(bitmap.height()) <= top {
            return Ok(true);
        }
        if height > PAGE {
            return Ok(false);
        }
        let left = i64::from(run.area.x);
        let right = left + i64::from(run.area.width);
        let mut x = i64::from(run.origin.x);
        let mut pinned = 0;
        let mut any_visible = false;
        self.instances.clear();
        for unit in run.units {
            if x >= right {
                break;
            }
            let glyph = bitmap.glyph_layout(*unit);
            let end = x + i64::from(glyph.advance());
            if end > left && end > x {
                let width = glyph.advance() * scale;
                if width > PAGE {
                    return Ok(false);
                }
                let key = Key {
                    unit: glyph.code_unit(),
                    height,
                    style,
                    mono,
                    logical_height: run.font.height,
                };
                let Some(slot) = self
                    .atlas
                    .glyph(gpu, key, glyph, (width, height), &mut pinned)?
                else {
                    return Ok(false);
                };
                push_instance(&mut self.instances, x, y, width, height, scale, slot)?;
                any_visible = true;
            }
            x = end;
        }
        if !any_visible {
            return Ok(true);
        }
        let Some(area) = Bounds::from_size(
            (i64::from(run.origin.x), y),
            x - i64::from(run.origin.x),
            i64::from(bitmap.height()),
        )
        .clip(run.area) else {
            return Ok(true);
        };
        let underline = if run.font.underlined {
            let base = y + i64::from(bitmap.baseline());
            push_instance(
                &mut self.instances,
                i64::from(area.x),
                base,
                area.width * scale,
                scale,
                scale,
                Slot {
                    x: 0,
                    y: 0,
                    layer: u32::MAX,
                },
            )?;
            physical(base, scale)
        } else {
            // No physical row can overlap the disabled underline.
            -(scale as i32)
        };
        let previous = composite.destination(gpu, screen.size)?;
        self.render(
            gpu,
            screen,
            previous,
            screen.size.scissor(area),
            run.color,
            underline,
        )?;
        Ok(true)
    }

    fn render(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        previous: &wgpu::Texture,
        area: Area,
        color: u32,
        underline: i32,
    ) -> Result<(), RenderError3d> {
        if self
            .instance_buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size() < self.instances.len() as u64)
        {
            self.instance_buffer = Some(gpu.checked(|| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Kilox HD glyph quads"),
                    size: self.instances.len().next_power_of_two() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?);
        }
        if self
            .binding
            .as_ref()
            .is_none_or(|(texture, _)| texture != previous)
        {
            let group = gpu.checked(|| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Kilox glyph atlas sources"),
                    layout: &self.pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.params.as_entire_binding(),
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
        let (_, group) = self.binding.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let buffer = self
            .instance_buffer
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let count = (self.instances.len() / INSTANCE_BYTES) as u32;
        let mut params = [0; 16];
        params[..5].copy_from_slice(&[
            (screen.size.physical.0 as f32).to_bits(),
            (screen.size.physical.1 as f32).to_bits(),
            color,
            underline as u32,
            screen.size.scale,
        ]);
        gpu.checked(|| {
            gpu.write_words(&self.params, params);
            gpu.queue.write_buffer(buffer, 0, &self.instances);
            let mut encoder = gpu.encoder();
            snapshot(&mut encoder, screen, previous, area);
            let mut pass = screen.pass(&mut encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
            pass.set_scissor_rect(area.x, area.y, area.width, area.height);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..count);
            drop(pass);
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }
}

fn physical(origin: i64, scale: u32) -> i32 {
    (origin * i64::from(scale)) as i32
}

fn push_instance(
    bytes: &mut Vec<u8>,
    x: i64,
    y: i64,
    width: u32,
    height: u32,
    scale: u32,
    slot: Slot,
) -> Result<(), RenderError3d> {
    geometry::reserve(bytes, INSTANCE_BYTES)?;
    for word in [
        physical(x, scale) as u32,
        physical(y, scale) as u32,
        width,
        height,
        slot.x,
        slot.y,
        slot.layer,
        0,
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
    fn place(&mut self, (w, h): (u32, u32)) -> Option<(u32, u32)> {
        let (x, y, row_height) = if self.x + w > PAGE {
            (0, self.y + self.row_height, 0)
        } else {
            (self.x, self.y, self.row_height)
        };
        if y + h > PAGE {
            return None;
        }
        self.x = x + w;
        self.y = y;
        self.row_height = row_height.max(h);
        Some((x, y))
    }
}

struct Atlas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    fonts: [FontRef<'static>; 4],
    entries: HashMap<Key, Slot>,
    pages: [Page; PAGES],
    pixels: Vec<u8>,
    clock: u64,
}

impl Atlas {
    fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
        let fonts = [
            load_font(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/dejavu-sans-condensed-2.37/DejaVuSansCondensed.ttf")))?,
            load_font(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/dejavu-sans-condensed-2.37/DejaVuSansCondensed-Bold.ttf")))?,
            load_font(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/dejavu-sans-condensed-2.37/DejaVuSansCondensed-Oblique.ttf")))?,
            load_font(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/dejavu-sans-condensed-2.37/DejaVuSansCondensed-BoldOblique.ttf")))?,
        ];
        let (texture, view) = gpu.checked(|| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Kilox R8 glyph atlas"),
                size: wgpu::Extent3d {
                    width: PAGE,
                    height: PAGE,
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
        })?;
        Ok(Self {
            texture,
            view,
            fonts,
            entries: HashMap::new(),
            pages: [Page::default(); PAGES],
            pixels: Vec::new(),
            clock: 0,
        })
    }

    fn glyph(
        &mut self,
        gpu: &Gpu,
        key: Key,
        glyph: GlyphLayout,
        size: (u32, u32),
        pinned: &mut u8,
    ) -> Result<Option<Slot>, RenderError3d> {
        self.clock = self.clock.wrapping_add(1);
        let slot = if let Some(&slot) = self.entries.get(&key) {
            slot
        } else {
            let Some(slot) = self.allocate(size, *pinned) else {
                return Ok(None);
            };
            self.bake(key, glyph, size)?;
            self.entries
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
            gpu.checked(|| {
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
                        bytes_per_row: Some(size.0),
                        rows_per_image: Some(size.1),
                    },
                    wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                )
            })?;
            self.entries.insert(key, slot);
            slot
        };
        self.pages[slot.layer as usize].last_use = self.clock;
        *pinned |= 1 << slot.layer;
        Ok(Some(slot))
    }

    fn allocate(&mut self, size: (u32, u32), pinned: u8) -> Option<Slot> {
        for (layer, page) in self.pages.iter_mut().enumerate() {
            if let Some((x, y)) = page.place(size) {
                return Some(Slot {
                    x,
                    y,
                    layer: layer as u32,
                });
            }
        }
        // Previously issued commands are already ordered on the shared queue.
        // An unsubmitted run must keep every page it references intact.
        let (layer, page) = self
            .pages
            .iter_mut()
            .enumerate()
            .filter(|(layer, _)| pinned & (1 << layer) == 0)
            .min_by_key(|(_, page)| page.last_use)?;
        self.entries.retain(|_, slot| slot.layer != layer as u32);
        *page = Page::default();
        let (x, y) = page.place(size)?;
        Some(Slot {
            x,
            y,
            layer: layer as u32,
        })
    }

    fn bake(
        &mut self,
        key: Key,
        layout: GlyphLayout,
        (width, height): (u32, u32),
    ) -> Result<(), RenderError3d> {
        self.pixels.clear();
        let len = width as usize * height as usize;
        geometry::reserve(&mut self.pixels, len)?;
        self.pixels.resize(len, 0);
        let scale = height / u32::from(key.logical_height);
        if !layout.dejavu_outline() {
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
            return Ok(());
        }
        let font = &self.fonts[usize::from(key.style)];
        let unit = char::from_u32(u32::from(key.unit)).ok_or(RenderError3d::BackendFailure)?;
        let em = font.units_per_em().ok_or(RenderError3d::BackendFailure)?;
        // Stage 2 fits the em inside the line box and aligns its baseline
        // with Unifont. ab_glyph's scale uses ascent minus descent, not em.
        let line = BitmapFont::with_appearance(key.logical_height, false, key.style);
        let ppem = line.baseline() * scale;
        let id = font.glyph_id(unit);
        let glyph = id.with_scale_and_position(
            PxScale::from(ppem as f32 * font.height_unscaled() / em),
            point(0.0, ppem as f32),
        );
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            let left = (bounds.min.x as i32).max(0);
            let top = bounds.min.y as i32;
            outline.draw(|x, y, coverage| {
                let x = left + x as i32;
                let y = top + y as i32;
                if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                    self.pixels[y as usize * width as usize + x as usize] =
                        (coverage * 255.0).round() as u8;
                }
            });
        }
        Ok(())
    }
}

fn load_font(data: &'static [u8]) -> Result<FontRef<'static>, RenderError3d> {
    FontRef::try_from_slice(data).map_err(|_| RenderError3d::BackendFailure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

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
        let key = |unit| Key {
            unit,
            height: 32,
            style: 0,
            mono: false,
            logical_height: 16,
        };
        for layer in 0..PAGES as u32 {
            let slot = atlas.allocate((PAGE, PAGE), 0).unwrap();
            assert_eq!(slot.layer, layer);
            atlas.pages[layer as usize].last_use = u64::from(layer);
            atlas.entries.insert(key(layer as u16), slot);
        }
        assert!(atlas.allocate((PAGE, PAGE), 0b1111).is_none());
        assert_eq!(atlas.entries.len(), PAGES);
        let slot = atlas.allocate((PAGE, PAGE), 0b0001).unwrap();
        assert_eq!(slot.layer, 1);
        assert!(atlas.entries.contains_key(&key(0)));
        assert!(!atlas.entries.contains_key(&key(1)));
        let slot = atlas.allocate((PAGE, PAGE), 0b0010).unwrap();
        assert_eq!(slot.layer, 0);
        assert!(!atlas.entries.contains_key(&key(0)));
    }
}
