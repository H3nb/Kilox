// SPDX-License-Identifier: GPL-3.0-only
//! Routes high-level LCDUI painting to either the HD resident screen or a CPU surface.

use super::super::{font::FontSpec, screen_raster::SurfaceBlit, ui::UiState};
#[cfg(test)]
use super::layout::map_text_error;
use crate::graphics::text::BitmapFont;
#[cfg(test)]
use crate::graphics::Graphics;
use crate::graphics::{GraphicsState, ImageAnchor, ImageTransform, Region};
use crate::profile::vm::NativeFault;
use crate::profile::ExecutionError;
use crate::surface::{Point, Surface};
use kilox_host::{Renderer3d, Shape2d};

pub(in crate::profile::midp_ui) enum ScreenTarget<'a> {
    #[cfg(test)]
    Cpu(&'a mut Surface),
    Resident {
        ui: &'a mut UiState,
        renderer: Option<&'a mut (dyn Renderer3d + Send + 'static)>,
    },
}

fn host_error(error: NativeFault) -> ExecutionError {
    match error {
        NativeFault::Host(error) => error,
        _ => ExecutionError::InvalidHeapState,
    }
}

impl ScreenTarget<'_> {
    pub(in crate::profile::midp_ui) fn surface(&self) -> &Surface {
        match self {
            #[cfg(test)]
            Self::Cpu(surface) => surface,
            Self::Resident { ui, .. } => &ui.screen,
        }
    }

    pub(in crate::profile::midp_ui) fn dimensions(&self) -> (u32, u32) {
        self.surface().dimensions()
    }

    pub(in crate::profile::midp_ui) fn fill_rect(
        &mut self,
        state: &mut GraphicsState,
        region: Region,
    ) -> Result<(), ExecutionError> {
        match self {
            #[cfg(test)]
            Self::Cpu(surface) => {
                // The initial background fill makes a fresh transparent surface opaque.
                Graphics::bind_screen_layer(surface, state)
                    .map_err(|_| ExecutionError::InvalidHeapState)?
                    .fill_rect(region);
                Ok(())
            }
            Self::Resident { ui, renderer } => ui
                .draw_screen_shape(
                    renderer.as_deref_mut(),
                    state,
                    Shape2d::FillRect(region),
                    None,
                )
                .map_err(host_error),
        }
    }

    pub(in crate::profile::midp_ui) fn draw_rect(
        &mut self,
        state: &mut GraphicsState,
        region: Region,
    ) -> Result<(), ExecutionError> {
        match self {
            #[cfg(test)]
            Self::Cpu(surface) => {
                Graphics::bind(surface, state)
                    .map_err(|_| ExecutionError::InvalidHeapState)?
                    .draw_rect(region);
                Ok(())
            }
            Self::Resident { ui, renderer } => ui
                .draw_screen_shape(
                    renderer.as_deref_mut(),
                    state,
                    Shape2d::DrawRect(region),
                    None,
                )
                .map_err(host_error),
        }
    }

    pub(in crate::profile::midp_ui) fn draw_text(
        &mut self,
        state: &mut GraphicsState,
        font: BitmapFont,
        units: &[u16],
        origin: Point,
    ) -> Result<(), ExecutionError> {
        match self {
            #[cfg(test)]
            Self::Cpu(surface) => Graphics::bind(surface, state)
                .map_err(|_| ExecutionError::InvalidHeapState)?
                .draw_text(font, units, origin, 0)
                .map_err(map_text_error),
            Self::Resident { ui, renderer } => {
                let spec = FontSpec::default().screen_font(font);
                ui.draw_screen_text(
                    renderer.as_deref_mut(),
                    state,
                    (font, spec),
                    units,
                    origin,
                    0,
                )
                .map_err(host_error)
            }
        }
    }

    pub(in crate::profile::midp_ui) fn draw_region(
        &mut self,
        state: &mut GraphicsState,
        image: &Surface,
        region: Region,
        origin: Point,
    ) -> Result<(), ExecutionError> {
        match self {
            #[cfg(test)]
            Self::Cpu(surface) => Graphics::bind(surface, state)
                .map_err(|_| ExecutionError::InvalidHeapState)?
                .draw_region(
                    image,
                    region,
                    ImageTransform::None,
                    origin,
                    ImageAnchor::TOP_LEFT,
                )
                .map_err(|_| ExecutionError::InvalidHeapState),
            Self::Resident { ui, renderer } => ui
                .draw_screen_blit(
                    renderer.as_deref_mut(),
                    state,
                    SurfaceBlit {
                        image,
                        region,
                        transform: ImageTransform::None,
                        destination: origin,
                        anchor: ImageAnchor::TOP_LEFT,
                        cache_key: None,
                    },
                )
                .map_err(host_error),
        }
    }
}
