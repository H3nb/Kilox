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
mod shapes;

use blit::{transform_code, Blit, Image};
pub(super) use shapes::Bounds;
use shapes::{command_words, shape_command};

pub(super) enum SubmitOutcome {
    Drawn,
    Fallback,
    NeedsFlush,
}

#[derive(Default)]
pub(super) struct Draw2d {
    pub(super) fills: Fills,
    blit: Blit,
    text: Option<Text>,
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
}

impl<'a> Prepared<'a> {
    pub(super) fn new(
        size: (u32, u32),
        command: DrawCommand2d<'a>,
    ) -> Result<Option<Self>, RenderError3d> {
        let clip = match command {
            DrawCommand2d::Shape { clip, .. }
            | DrawCommand2d::BlitSurface { clip, .. }
            | DrawCommand2d::DrawText { clip, .. } => clip,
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
                ..
            } => {
                let Some(transform) = transform_code(transform) else {
                    return Ok(None);
                };
                if source.origin.x < 0
                    || source.origin.y < 0
                    || i64::from(source.origin.x) + i64::from(source.width)
                        > i64::from(image.dimensions().0)
                    || i64::from(source.origin.y) + i64::from(source.height)
                        > i64::from(image.dimensions().1)
                {
                    return Err(RenderError3d::TargetMismatch);
                }
                let (width, height) = if transform % 2 == 0 {
                    (source.width, source.height)
                } else {
                    (source.height, source.width)
                };
                let bounds = Bounds::from_size(
                    (i64::from(top_left.x), i64::from(top_left.y)),
                    i64::from(width),
                    i64::from(height),
                );
                Some(bounds.clip(area).map_or(Self::Empty, |area| {
                    Self::Image(Image {
                        area,
                        image,
                        source,
                        transform,
                        origin: top_left,
                    })
                }))
            }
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
            _ => None,
        })
    }
}

impl Draw2d {
    pub(super) fn attachment_bytes(&self) -> u64 {
        self.blit.texture.as_ref().map_or(0, |texture| {
            u64::from(texture.width()) * u64::from(texture.height()) * 4
        }) + self.text.as_ref().map_or(0, Text::attachment_bytes)
    }

    pub(super) fn upload_pending(&mut self, gpu: &Gpu) {
        if let Some(text) = &mut self.text {
            text.upload_pending(gpu);
        }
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
                let max = gpu.device.limits().max_texture_dimension_2d;
                if image.source.width > max || image.source.height > max {
                    return Ok(SubmitOutcome::Fallback);
                }
                if composite.needs_flush() {
                    return Ok(SubmitOutcome::NeedsFlush);
                }
                let Some((ox, oy, translucent)) = self.blit.try_upload(gpu, image)? else {
                    return Ok(SubmitOutcome::NeedsFlush);
                };
                let mut params = command_words(
                    12,
                    image.transform,
                    0,
                    [
                        image.origin.x as f32,
                        image.origin.y as f32,
                        image.source.width as f32,
                        image.source.height as f32,
                    ],
                    [ox as f32, oy as f32, 0.0, 0.0],
                );
                params[0] = working.size.scale;
                composite.command(
                    gpu,
                    encoder,
                    working,
                    image.area,
                    self.blit.texture.as_ref(),
                    translucent,
                    params,
                )?;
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
        let Some(code) = transform_code(transform) else {
            return Ok(SubmitOutcome::Fallback);
        };
        if source_rect.origin.x < 0
            || source_rect.origin.y < 0
            || i64::from(source_rect.origin.x) + i64::from(source_rect.width)
                > i64::from(source_logical.0)
            || i64::from(source_rect.origin.y) + i64::from(source_rect.height)
                > i64::from(source_logical.1)
        {
            return Err(RenderError3d::TargetMismatch);
        }
        let Some(clip_area) = geometry::area(
            dest.size.logical,
            clip,
            Viewport3d::full(dest.size.logical.0, dest.size.logical.1),
            None,
        ) else {
            return Ok(SubmitOutcome::Drawn);
        };
        let (dw, dh) = if code % 2 == 0 {
            (source_rect.width, source_rect.height)
        } else {
            (source_rect.height, source_rect.width)
        };
        let Some(area) = Bounds::from_size(
            (i64::from(top_left.x), i64::from(top_left.y)),
            i64::from(dw),
            i64::from(dh),
        )
        .clip(clip_area) else {
            return Ok(SubmitOutcome::Drawn);
        };
        if composite.needs_flush() {
            return Ok(SubmitOutcome::NeedsFlush);
        }
        let mut params = command_words(
            13,
            code,
            0,
            [
                top_left.x as f32,
                top_left.y as f32,
                source_rect.width as f32,
                source_rect.height as f32,
            ],
            [
                source_rect.origin.x as f32,
                source_rect.origin.y as f32,
                0.0,
                0.0,
            ],
        );
        params[0] = dest.size.scale;
        composite.command(gpu, encoder, dest, area, Some(source_tex), true, params)?;
        Ok(SubmitOutcome::Drawn)
    }
}
