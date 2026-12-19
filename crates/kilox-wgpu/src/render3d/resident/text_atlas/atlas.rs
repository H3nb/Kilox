// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use kilox_graphics::graphics::text::{BitmapFont, GlyphLayout, OutlineFace};
use kilox_host::RenderError3d;

use super::super::super::{
    geometry::{self, Area},
    target::Attachments,
    Gpu,
};
use super::super::composite::snapshot;
use super::{Text, INSTANCE_BYTES, RING_STRIDE};

const MIN_PAGE: u32 = 512;
const MAX_PAGE: u32 = 2048;
pub(super) const PAGES: usize = 4;

pub(super) fn desired_page_size(scale: u32, max_dim: u32) -> u32 {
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

pub(super) fn physical(origin: i64, scale: u32) -> i32 {
    (origin * i64::from(scale)) as i32
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_instance_px(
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
pub(super) struct Key {
    pub(super) unit: u16,
    pub(super) height: u32,
    pub(super) style: u8,
    pub(super) mono: bool,
    pub(super) logical_height: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) left_px: i32,
    pub(super) layer: u32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Page {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) row_height: u32,
    pub(super) last_use: u64,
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

pub(super) struct Atlas {
    pub(super) page_size: u32,
    pub(super) texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) fonts: [FontRef<'static>; 6],
    pub(super) entries: HashMap<Key, Slot>,
    pub(super) pages: [Page; PAGES],
    pub(super) pixels: Vec<u8>,
    pub(super) clock: u64,
}

impl Atlas {
    pub(super) fn new(gpu: &Gpu) -> Result<Self, RenderError3d> {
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

    pub(super) fn ensure_page_size(
        &mut self,
        gpu: &Gpu,
        needed: u32,
    ) -> Result<bool, RenderError3d> {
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

    pub(super) fn glyph(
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

    pub(super) fn allocate(&mut self, size: (u32, u32), pinned: u8) -> Option<Slot> {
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

    pub(super) fn bake(
        &mut self,
        key: Key,
        layout: GlyphLayout,
        height: u32,
    ) -> Result<(u32, i32), RenderError3d> {
        let scale = height / u32::from(key.logical_height);
        let Some(face) = layout.outline_face() else {
            return self.bake_unifont(key, layout, scale);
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

    fn bake_unifont(
        &mut self,
        key: Key,
        layout: GlyphLayout,
        scale: u32,
    ) -> Result<(u32, i32), RenderError3d> {
        let width = layout.advance() * scale;
        if width == 0 || width > self.page_size {
            return Ok((width, 0));
        }
        let bitmap = layout
            .unifont_bitmap()
            .ok_or(RenderError3d::BackendFailure)?;
        self.pixels.clear();
        let len = width as usize * key.height as usize;
        geometry::reserve(&mut self.pixels, len)?;
        self.pixels.resize(len, 0);
        let logical_height = u32::from(key.logical_height);
        let ink_width = bitmap.width() * logical_height / bitmap.height();
        let inset = if key.mono {
            (logical_height - ink_width) / 2
        } else {
            0
        };
        let bold = if key.style & 1 != 0 { scale } else { 0 };
        for (row, output) in self.pixels.chunks_exact_mut(width as usize).enumerate() {
            if scale == 1 {
                let mask = layout.row_mask_wide(row as u32);
                for (x, pixel) in output.iter_mut().enumerate() {
                    *pixel = if x < 128 && mask & (1u128 << x) != 0 {
                        255
                    } else {
                        0
                    };
                }
                continue;
            }
            let logical_row = row as u32 / scale;
            let shear = if key.style & 2 != 0 {
                (logical_height - 1 - logical_row) / 6
            } else {
                0
            };
            let left = (inset + shear) * scale;
            let scaled_width = ink_width * scale;
            let mask = bitmap.row_mask(row as u32 * bitmap.height() / key.height);
            // A logical-pixel bold offset is a dilation so narrow native strokes stay connected.
            let mut end = 0;
            for x in 0..scaled_width + bold {
                if x < scaled_width && mask & (1u16 << (x * bitmap.width() / scaled_width)) != 0 {
                    end = x + bold + 1;
                }
                if x < end {
                    output[(left + x) as usize] = 255;
                }
            }
        }
        Ok((width, 0))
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

pub(super) fn load_embedded_outlines(
) -> Result<[FontRef<'static>; OUTLINE_FACE_COUNT], RenderError3d> {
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

impl Text {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(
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
        let mut pass = screen.color_pass(encoder, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[dynamic_offset]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        pass.draw(0..4, first_instance..first_instance + count);
        Ok(())
    }
}
