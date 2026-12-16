// SPDX-License-Identifier: GPL-3.0-only
//! Prepare logical LCDUI commands for the HD resident compositor.

use kilox_host::{
    DrawCommand2d, FontSpec, ImageTransform2d, Point, Rect, RenderError3d, Viewport3d,
};

use super::super::{
    geometry::{self, Area},
    target::Attachments,
    Gpu,
};
use super::{
    composite::Composite,
    fills::Fills,
    text_atlas::{Text, TextOutcome, TextRun},
};

mod blit;
mod polygon;
mod quads;
mod shapes;
mod sprite_cache;

use blit::{prepare_blit, submit_image, Blit, Image};
use polygon::{prepare_polygon, Polygon2d};
use quads::Quads;
use shapes::shape_command;
pub(super) use shapes::Bounds;
use sprite_cache::SpriteCache;

pub(super) enum SubmitOutcome {
    Drawn,
    Fallback,
    NeedsFlush,
}

#[derive(Default)]
pub(super) struct Draw2d {
    pub(super) fills: Fills,
    quads: Quads,
    blit: Blit,
    sprites: SpriteCache,
    text: Option<Text>,
    polygon: Option<Polygon2d>,
}

pub(super) enum Prepared<'a> {
    Empty,
    Shape {
        area: Area,
        params: [u32; 16],
    },
    Image(Image<'a>),
    Text {
        area: Area,
        units: &'a [u16],
        font: FontSpec,
        origin: Point,
        color: u32,
    },
    Polygon {
        area: Area,
        vertices: &'a [Point],
        translation: Point,
        color: u32,
        filled: bool,
    },
}

impl<'a> Prepared<'a> {
    pub(super) fn new(
        size: (u32, u32),
        command: DrawCommand2d<'a>,
    ) -> Result<Option<Self>, RenderError3d> {
        let clip = match command {
            DrawCommand2d::Shape { clip, .. }
            | DrawCommand2d::BlitSurface { clip, .. }
            | DrawCommand2d::DrawText { clip, .. }
            | DrawCommand2d::Polygon { clip, .. } => clip,
            _ => return Ok(None),
        };
        let Some(area) = geometry::area(size, clip, Viewport3d::full(size.0, size.1), None) else {
            return Ok(Some(Self::Empty));
        };
        Ok(match command {
            DrawCommand2d::Shape {
                shape,
                translation,
                color,
                stroke_dotted,
                ..
            } => shape_command(area, shape, translation, color, stroke_dotted),
            DrawCommand2d::BlitSurface {
                image,
                source,
                transform,
                top_left,
                cache_key,
                ..
            } => return prepare_blit(area, image, source, transform, top_left, cache_key),
            DrawCommand2d::DrawText {
                units,
                font,
                top_left,
                color,
                ..
            } => Some(if units.is_empty() || color >> 24 == 0 {
                Self::Empty
            } else {
                Self::Text {
                    area,
                    units,
                    font,
                    origin: top_left,
                    color,
                }
            }),
            DrawCommand2d::Polygon {
                vertices,
                filled,
                translation,
                color,
                ..
            } => prepare_polygon(area, vertices, filled, translation, color),
            _ => None,
        })
    }
}

impl Draw2d {
    pub(super) fn attachment_bytes(&self) -> u64 {
        self.blit.texture.as_ref().map_or(0, |texture| {
            u64::from(texture.width()) * u64::from(texture.height()) * 4
        }) + self.sprites.attachment_bytes()
            + self.text.as_ref().map_or(0, Text::attachment_bytes)
    }

    pub(super) fn has_pending_batches(&self) -> bool {
        !self.fills.is_empty() || self.quads.has_pending()
    }

    pub(super) fn discard_pending_batches(&mut self) {
        self.fills.discard();
        self.quads.discard_pending();
    }

    pub(super) fn flush_quads_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &Attachments,
    ) -> Result<bool, RenderError3d> {
        self.quads.flush_into(gpu, encoder, target)
    }

    #[cfg(test)]
    pub(super) fn sprite_cache_uploads(&self) -> u64 {
        self.sprites.uploads()
    }

    #[cfg(test)]
    pub(super) fn sprite_cache_len(&self) -> usize {
        self.sprites.len()
    }

    #[cfg(test)]
    pub(super) fn quad_passes_recorded(&self) -> u64 {
        self.quads.passes_recorded()
    }

    pub(super) fn retain_sprites(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.sprites.retain(live);
    }

    pub(super) fn remove_sprite(&mut self, owner: u64) {
        self.sprites.remove(owner);
    }

    pub(super) fn invalidate(&mut self) {
        self.fills.discard();
        self.quads.invalidate();
        self.sprites.clear();
        self.blit.reset_shelf();
        if let Some(polygon) = &mut self.polygon {
            polygon.invalidate();
        }
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if let Some(text) = &mut self.text {
            text.upload_pending(gpu);
        }
        if let Some(polygon) = &mut self.polygon {
            polygon.upload_pending(gpu);
        }
        self.quads.upload_pending(gpu);
        self.blit.reset_shelf();
    }

    pub(super) fn submit(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        working: &Attachments,
        composite: &mut Composite,
        fills_used: &mut bool,
        command: &Prepared<'_>,
    ) -> Result<SubmitOutcome, RenderError3d> {
        if let Prepared::Shape { area, params } = command {
            if params[1] == 4 && params[2] >> 24 == 255 {
                if self.quads.has_pending() {
                    self.quads.flush_into(gpu, encoder, working)?;
                }
                if *fills_used && self.fills.is_empty() {
                    return Ok(SubmitOutcome::NeedsFlush);
                }
                self.fills.queue(gpu, working, *area, params[2])?;
                return Ok(SubmitOutcome::Drawn);
            }
        }
        if !self.fills.is_empty() {
            if *fills_used {
                return Ok(SubmitOutcome::NeedsFlush);
            }
            if self.fills.flush_into(gpu, encoder, working)? {
                *fills_used = true;
            }
        }
        if !matches!(command, Prepared::Image(_)) && self.quads.has_pending() {
            self.quads.flush_into(gpu, encoder, working)?;
        }
        match command {
            Prepared::Empty => {}
            Prepared::Shape { area, params } => {
                if composite.needs_flush() {
                    return Ok(SubmitOutcome::NeedsFlush);
                }
                let mut params = *params;
                params[0] = working.size.scale;
                composite.command(
                    gpu,
                    encoder,
                    working,
                    *area,
                    None,
                    params[2] >> 24 < 255,
                    params,
                )?;
            }
            Prepared::Image(image) => {
                return submit_image(
                    gpu,
                    encoder,
                    working,
                    composite,
                    &mut self.blit,
                    &mut self.sprites,
                    &mut self.quads,
                    image,
                );
            }
            Prepared::Text {
                area,
                units,
                font,
                origin,
                color,
            } => {
                if self.text.is_none() {
                    self.text = Some(Text::new(gpu)?);
                }
                let text = self.text.as_mut().ok_or(RenderError3d::BackendFailure)?;
                return Ok(
                    match text.draw(
                        gpu,
                        encoder,
                        working,
                        composite,
                        TextRun {
                            area: *area,
                            units,
                            font: *font,
                            origin: *origin,
                            color: *color,
                        },
                    )? {
                        TextOutcome::Drawn => SubmitOutcome::Drawn,
                        TextOutcome::Fallback => SubmitOutcome::Fallback,
                        TextOutcome::NeedsFlush => SubmitOutcome::NeedsFlush,
                    },
                );
            }
            Prepared::Polygon {
                area,
                vertices,
                translation,
                color,
                filled,
            } => {
                if self.polygon.is_none() {
                    self.polygon = Some(Polygon2d::new(gpu)?);
                }
                let polygon = self.polygon.as_mut().ok_or(RenderError3d::BackendFailure)?;
                return polygon.draw(
                    gpu,
                    encoder,
                    working,
                    composite,
                    *area,
                    vertices,
                    *translation,
                    *color,
                    *filled,
                );
            }
        }
        Ok(SubmitOutcome::Drawn)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn blit_hd(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        dest: &Attachments,
        composite: &mut Composite,
        source_tex: &wgpu::Texture,
        source_logical: (u32, u32),
        source_rect: Rect,
        transform: ImageTransform2d,
        top_left: Point,
        clip: Rect,
    ) -> Result<SubmitOutcome, RenderError3d> {
        blit::blit_hd(
            gpu,
            encoder,
            dest,
            composite,
            source_tex,
            source_logical,
            source_rect,
            transform,
            top_left,
            clip,
        )
    }
}
