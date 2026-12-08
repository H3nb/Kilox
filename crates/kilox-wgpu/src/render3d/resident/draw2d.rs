// SPDX-License-Identifier: GPL-3.0-only
//! Prepare logical LCDUI commands for the HD resident compositor.

use kilox_host::{
    draw2d::Region, DrawCommand2d, FontSpec, ImageTransform2d, Point, Rect, RenderError3d, Shape2d,
    Surface, Viewport3d,
};

use super::super::{
    geometry::{self, Area},
    target::{self, Attachments, COLOR},
    Gpu,
};
use super::{
    composite::Composite,
    fills::Fills,
    text_atlas::{Text, TextOutcome, TextRun},
};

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

const BLIT_SHELF_MIN: u32 = 1024;

#[derive(Default)]
struct Blit {
    texture: Option<wgpu::Texture>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_row_h: u32,
    bytes: Vec<u8>,
}

pub(super) struct Image<'a> {
    area: Area,
    image: &'a Surface,
    source: Rect,
    transform: u32,
    origin: Point,
}

impl Blit {
    fn reset_shelf(&mut self) {
        self.shelf_x = 0;
        self.shelf_y = 0;
        self.shelf_row_h = 0;
    }

    fn try_upload(
        &mut self,
        gpu: &Gpu,
        image: &Image<'_>,
    ) -> Result<Option<(u32, u32, bool)>, RenderError3d> {
        let Rect {
            origin,
            width,
            height,
        } = image.source;
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let base_dim = BLIT_SHELF_MIN.min(max_dim);
        let need_w = width.max(base_dim);
        let need_h = height.max(base_dim);
        let needs_alloc = self
            .texture
            .as_ref()
            .is_none_or(|tex| tex.width() < width || tex.height() < height);
        if needs_alloc {
            if self.shelf_x != 0 || self.shelf_y != 0 || self.shelf_row_h != 0 {
                return Ok(None);
            }
            let alloc_w = self
                .texture
                .as_ref()
                .map_or(need_w, |t| t.width().max(need_w));
            let alloc_h = self
                .texture
                .as_ref()
                .map_or(need_h, |t| t.height().max(need_h));
            self.texture = Some(gpu.checked(|| {
                target::texture(
                    gpu,
                    (alloc_w, alloc_h),
                    1,
                    COLOR,
                    wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    "Kilox resident image source",
                )
            })?);
        }
        let texture = self.texture.as_ref().ok_or(RenderError3d::BackendFailure)?;
        let (tex_w, tex_h) = (texture.width(), texture.height());
        let (ox, oy, next_row_h) = if self.shelf_x + width > tex_w {
            (0, self.shelf_y + self.shelf_row_h, height)
        } else {
            (self.shelf_x, self.shelf_y, self.shelf_row_h.max(height))
        };
        if oy + height > tex_h {
            return Ok(None);
        }
        self.shelf_x = ox + width;
        self.shelf_y = oy;
        self.shelf_row_h = next_row_h;

        self.bytes.clear();
        geometry::reserve(&mut self.bytes, width as usize * height as usize * 4)?;
        let stride = image.image.dimensions().0 as usize;
        let mut translucent = false;
        for y in origin.y as usize..origin.y as usize + height as usize {
            let start = y * stride + origin.x as usize;
            for &pixel in &image.image.pixels()[start..start + width as usize] {
                let rgba = target::rgba(pixel);
                translucent |= rgba[3] != 0 && rgba[3] != 255;
                self.bytes.extend_from_slice(&rgba);
            }
        }
        let mut copy = texture.as_image_copy();
        copy.origin = wgpu::Origin3d { x: ox, y: oy, z: 0 };
        gpu.queue.write_texture(
            copy,
            &self.bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            target::extent((width, height)),
        );
        Ok(Some((ox, oy, translucent)))
    }
}

fn transform_code(transform: ImageTransform2d) -> Option<u32> {
    Some(match transform {
        ImageTransform2d::Identity => 0,
        ImageTransform2d::Rotate90 => 1,
        ImageTransform2d::Rotate180 => 2,
        ImageTransform2d::Rotate270 => 3,
        ImageTransform2d::Mirror => 4,
        ImageTransform2d::MirrorRotate90 => 5,
        ImageTransform2d::MirrorRotate180 => 6,
        ImageTransform2d::MirrorRotate270 => 7,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Bounds {
    pub(super) fn from_size((left, top): (i64, i64), width: i64, height: i64) -> Self {
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    fn enclosing(vertices: &[(i64, i64)]) -> Self {
        let mut left = i64::MAX;
        let mut top = i64::MAX;
        let mut right = i64::MIN;
        let mut bottom = i64::MIN;
        for &(x, y) in vertices {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        Self {
            left,
            top,
            right: right + 1,
            bottom: bottom + 1,
        }
    }

    pub(super) fn clip(self, clip: Area) -> Option<Area> {
        let x = self.left.max(i64::from(clip.x));
        let y = self.top.max(i64::from(clip.y));
        let right = self.right.min(i64::from(clip.x) + i64::from(clip.width));
        let bottom = self.bottom.min(i64::from(clip.y) + i64::from(clip.height));
        (x < right && y < bottom).then(|| Area {
            x: x as u32,
            y: y as u32,
            width: (right - x) as u32,
            height: (bottom - y) as u32,
        })
    }

    fn words(self) -> [f32; 4] {
        [
            self.left as f32,
            self.top as f32,
            (self.right - self.left) as f32,
            (self.bottom - self.top) as f32,
        ]
    }

    fn precise(self) -> bool {
        // Keep subpixels exactly representable even when the guest translates
        // very large coordinates. The integer CPU rasterizer handles far geometry.
        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(|v| v.abs() <= 8192)
    }
}

fn box_bounds(region: Region, translation: Point, inclusive: bool) -> Bounds {
    let extra = i64::from(inclusive);
    Bounds::from_size(
        (
            i64::from(region.x) + i64::from(translation.x),
            i64::from(region.y) + i64::from(translation.y),
        ),
        i64::from(region.width) + extra,
        i64::from(region.height) + extra,
    )
}

fn shape_command<'a>(
    clip: Area,
    shape: Shape2d,
    tr: Point,
    color: u32,
    dotted: bool,
) -> Option<Prepared<'a>> {
    if color >> 24 == 0 {
        return Some(Prepared::Empty);
    }
    let zero = [0.0; 4];
    let (bounds, mode, flags, box_params, detail) = match shape {
        Shape2d::FillRect(region) | Shape2d::DrawRect(region) => {
            let stroke = matches!(shape, Shape2d::DrawRect(_));
            let bounds = box_bounds(region, tr, stroke);
            (
                bounds,
                4 + u32::from(stroke),
                u32::from(dotted),
                bounds.words(),
                zero,
            )
        }
        Shape2d::DrawLine { from, to } => {
            let points = translated([from, to], tr);
            (
                Bounds::enclosing(&points),
                6,
                u32::from(dotted),
                line_words(points),
                zero,
            )
        }
        Shape2d::FillTriangle(points) | Shape2d::DrawTriangle(points) => {
            let [a, b, c] = translated(points, tr);
            (
                Bounds::enclosing(&[a, b, c]),
                7,
                u32::from(matches!(shape, Shape2d::FillTriangle(_))),
                line_words([a, b]),
                [c.0 as f32 + 0.5, c.1 as f32 + 0.5, 0.0, 0.0],
            )
        }
        Shape2d::FillRoundRect {
            region,
            arc_width,
            arc_height,
        }
        | Shape2d::DrawRoundRect {
            region,
            arc_width,
            arc_height,
        } => {
            let stroke = matches!(shape, Shape2d::DrawRoundRect { .. });
            let bounds = box_bounds(region, tr, stroke);
            let rx = arc_width.max(0).min(region.width.max(0));
            let ry = arc_height.max(0).min(region.height.max(0));
            if rx == 0 || ry == 0 {
                (
                    bounds,
                    4 + u32::from(stroke),
                    u32::from(dotted),
                    bounds.words(),
                    zero,
                )
            } else {
                if stroke && dotted {
                    return None;
                }
                (
                    bounds,
                    8 + u32::from(stroke),
                    0,
                    bounds.words(),
                    [rx as f32 * 0.5, ry as f32 * 0.5, 0.0, 0.0],
                )
            }
        }
        Shape2d::FillArc {
            region,
            start_angle,
            arc_angle,
        }
        | Shape2d::DrawArc {
            region,
            start_angle,
            arc_angle,
        } => {
            if arc_angle == 0 {
                return Some(Prepared::Empty);
            }
            let stroke = matches!(shape, Shape2d::DrawArc { .. });
            if stroke
                && (dotted
                    || region.width == 0
                    || region.height == 0
                    || arc_angle.unsigned_abs() < 360)
            {
                // Preserve the CPU's explicit endpoints and dotted phase for partial outlines.
                return None;
            }
            let bounds = box_bounds(region, tr, stroke);
            let (flags, rays) = sector(start_angle, arc_angle);
            (bounds, 10 + u32::from(stroke), flags, bounds.words(), rays)
        }
        _ => return None,
    };
    let Some(area) = bounds.clip(clip) else {
        return Some(Prepared::Empty);
    };
    if mode != 4 && !bounds.precise() {
        return None;
    }
    Some(Prepared::Shape {
        area,
        params: command_words(mode, flags, color, box_params, detail),
    })
}

fn command_words(
    mode: u32,
    flags: u32,
    color: u32,
    bounds: [f32; 4],
    detail: [f32; 4],
) -> [u32; 16] {
    let mut params = [0; 16];
    params[..4].copy_from_slice(&[0, mode, color, flags]);
    params[4..8].copy_from_slice(&bounds.map(f32::to_bits));
    params[8..12].copy_from_slice(&detail.map(f32::to_bits));
    params
}

fn translated<const N: usize>(vertices: [Point; N], tr: Point) -> [(i64, i64); N] {
    vertices.map(|point| {
        (
            i64::from(point.x) + i64::from(tr.x),
            i64::from(point.y) + i64::from(tr.y),
        )
    })
}

fn line_words([a, b]: [(i64, i64); 2]) -> [f32; 4] {
    [
        a.0 as f32 + 0.5,
        a.1 as f32 + 0.5,
        b.0 as f32 + 0.5,
        b.1 as f32 + 0.5,
    ]
}

fn sector(start: i32, sweep: i32) -> (u32, [f32; 4]) {
    if sweep.unsigned_abs() >= 360 {
        return (0, [0.0; 4]);
    }
    let start = i64::from(start);
    let end = start + i64::from(sweep);
    let ray = |angle: i64| match angle.rem_euclid(360) {
        0 => [1.0, 0.0],
        90 => [0.0, 1.0],
        180 => [-1.0, 0.0],
        270 => [0.0, -1.0],
        degrees => {
            let (sin, cos) = (degrees as f64).to_radians().sin_cos();
            [cos as f32, sin as f32]
        }
    };
    let [a, b] = ray(start.min(end));
    let [c, d] = ray(start.max(end));
    (1 + u32::from(sweep.unsigned_abs() > 180), [a, b, c, d])
}
