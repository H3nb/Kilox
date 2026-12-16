// SPDX-License-Identifier: GPL-3.0-only
use crate::profile::vm::NativeFault;
use kilox_graphics::graphics::{
    text::BitmapFont, Graphics, GraphicsState, ImageAnchor, ImageTransform, Region, StrokeStyle,
};
use kilox_host::{DrawCommand2d, FontSpec, Point, Renderer3d, Shape2d, Surface};

use super::super::{font::text_error, lcdui::graphics_error, ui::UiState};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::ExecutionError;

pub(crate) struct SurfaceBlit<'a> {
    pub image: &'a Surface,
    pub region: Region,
    pub transform: ImageTransform,
    pub destination: Point,
    pub anchor: ImageAnchor,
    pub cache_key: Option<(u64, u64)>,
}

impl<'a> SurfaceBlit<'a> {
    pub fn image(
        image: &'a Surface,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Self {
        let (width, height) = image.dimensions();
        Self {
            image,
            transform,
            destination,
            anchor,
            region: Region {
                x: 0,
                y: 0,
                width: width as i32,
                height: height as i32,
            },
            cache_key: None,
        }
    }

    pub fn with_cache_key(mut self, cache_key: Option<(u64, u64)>) -> Self {
        self.cache_key = cache_key;
        self
    }

    pub fn draw(&self, graphics: &mut Graphics<'_>) -> Result<(), NativeFault> {
        graphics
            .draw_region(
                self.image,
                self.region,
                self.transform,
                self.destination,
                self.anchor,
            )
            .map_err(graphics_error)
    }
}

impl UiState {
    fn draw_screen_2d<'a>(
        &mut self,
        mut renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        command: impl FnOnce(&GraphicsState) -> Result<Option<DrawCommand2d<'a>>, NativeFault>,
        rasterize: impl FnOnce(Graphics<'_>) -> Result<(), NativeFault>,
    ) -> Result<(), NativeFault> {
        if let Some(screen) = renderer
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        {
            if let Some(command) = command(state)? {
                self.flush_screen_layer(screen)?;
                if screen.submit_2d(&self.screen, &command)? {
                    self.mark_screen_rendered();
                    return Ok(());
                }
            }
        }
        self.draw_screen(renderer, state, rasterize)
    }

    pub(crate) fn draw_screen_shape(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        shape: Shape2d,
        triangle_color: Option<u32>,
    ) -> Result<(), NativeFault> {
        self.draw_screen_2d(
            renderer,
            state,
            |state| {
                Ok(Some(DrawCommand2d::Shape {
                    shape,
                    translation: state.translation(),
                    clip: state.physical_clip(),
                    color: triangle_color.unwrap_or_else(|| argb(state)),
                    stroke_dotted: triangle_color.is_none()
                        && state.stroke_style() == StrokeStyle::Dotted,
                }))
            },
            |mut graphics| raster_shape(&mut graphics, shape, triangle_color).map_err(Into::into),
        )
    }

    pub(crate) fn draw_screen_polygon(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        vertices: &[Point],
        filled: bool,
        argb: u32,
    ) -> Result<(), NativeFault> {
        self.draw_screen_2d(
            renderer,
            state,
            |state| {
                Ok(Some(DrawCommand2d::Polygon {
                    vertices,
                    filled,
                    translation: state.translation(),
                    clip: state.physical_clip(),
                    color: argb,
                }))
            },
            |mut graphics| {
                let res = if filled {
                    graphics.fill_nokia_polygon(vertices, argb)
                } else {
                    graphics.draw_nokia_polygon(vertices, argb)
                };
                res.map_err(|err| match err {
                    crate::surface::SurfaceError::AllocationFailed => {
                        ExecutionError::AllocationFailed.into()
                    }
                    _ => NativeFault::Guest(crate::profile::vm::ClassId::IllegalArgumentException),
                })
            },
        )
    }

    pub(crate) fn draw_screen_blit(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        blit: SurfaceBlit<'_>,
    ) -> Result<(), NativeFault> {
        self.draw_screen_2d(
            renderer,
            state,
            |state| {
                let mut command = state
                    .region_command(
                        blit.image,
                        blit.region,
                        blit.transform,
                        blit.destination,
                        blit.anchor,
                    )
                    .map_err(graphics_error)?;
                if let Some(DrawCommand2d::BlitSurface { cache_key, .. }) = &mut command {
                    *cache_key = blit.cache_key;
                }
                Ok(command)
            },
            |mut graphics| blit.draw(&mut graphics),
        )
    }

    pub(crate) fn draw_screen_text(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        (font, spec): (BitmapFont, FontSpec),
        units: &[u16],
        position: Point,
        anchor: i32,
    ) -> Result<(), NativeFault> {
        self.draw_screen_2d(
            renderer,
            state,
            |state| {
                let (x, y) = font
                    .text_origin(units, position, anchor, state.translation())
                    .map_err(text_error)?;
                let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else {
                    return Ok(None);
                };
                Ok(Some(DrawCommand2d::DrawText {
                    units,
                    font: spec,
                    top_left: Point { x, y },
                    clip: state.physical_clip(),
                    color: font.apply_light_alpha(argb(state)),
                }))
            },
            |mut graphics| {
                graphics
                    .draw_text(font, units, position, anchor)
                    .map_err(text_error)
            },
        )
    }
}

fn argb(state: &GraphicsState) -> u32 {
    state.color() | (u32::from(state.alpha()) << 24)
}

pub(crate) fn raster_shape(
    graphics: &mut Graphics<'_>,
    shape: Shape2d,
    triangle_color: Option<u32>,
) -> Result<(), ExecutionError> {
    match shape {
        Shape2d::FillRect(region) => graphics.fill_rect(region),
        Shape2d::DrawRect(region) => graphics.draw_rect(region),
        Shape2d::DrawLine { from, to } => graphics.draw_line(from, to),
        Shape2d::FillRoundRect {
            region,
            arc_width,
            arc_height,
        } => graphics.fill_round_rect(region, arc_width, arc_height),
        Shape2d::DrawRoundRect {
            region,
            arc_width,
            arc_height,
        } => graphics.draw_round_rect(region, arc_width, arc_height),
        Shape2d::FillArc {
            region,
            start_angle,
            arc_angle,
        } => graphics.fill_arc(region, start_angle, arc_angle),
        Shape2d::DrawArc {
            region,
            start_angle,
            arc_angle,
        } => graphics.draw_arc(region, start_angle, arc_angle),
        Shape2d::FillTriangle([a, b, c]) => {
            if let Some(color) = triangle_color {
                graphics.fill_nokia_triangle(a, b, c, color);
            } else {
                graphics.fill_triangle(a, b, c);
            }
        }
        Shape2d::DrawTriangle([a, b, c]) => {
            let color = triangle_color.unwrap_or_else(|| argb(graphics.state()));
            graphics.draw_nokia_triangle(a, b, c, color);
        }
        _ => return Err(ExecutionError::UnsupportedClassOperation),
    }
    Ok(())
}
