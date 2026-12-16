// SPDX-License-Identifier: GPL-3.0-only
//! Ordered CPU-rasterized screen layers and explicit pixel observation.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::collections::BTreeSet;

use kilox_graphics::graphics::{source_over, Graphics, GraphicsState};
use kilox_host::{render3d::ResidentScreen, Point, Rect, Renderer3d, Surface};

use super::{lcdui::graphics_error, ui::UiState};
use crate::profile::vm::{
    object_index, ExecutionError, IntMachine, ObjectBody, ObjectId, ObjectRecord, SchedulerMachine,
};

pub(crate) mod draw2d;
pub(crate) mod offscreen_hd;
pub(super) use draw2d::raster_shape;
pub(crate) use draw2d::SurfaceBlit;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ScreenRaster {
    layer: Option<Surface>,
    pending_layer: Option<Surface>,
    pending_area: Option<Rect>,
    pub(crate) offscreen_layer: Option<Surface>,
    pub(crate) cpu_stale: bool,
    pub(crate) depth_owner: Option<ObjectId>,
    pending_publish: bool,
    pub(crate) published_gpu: bool,
    pub(crate) hd_images: BTreeSet<ObjectId>,
}

impl ScreenRaster {
    pub(crate) fn reset_for_resize(&mut self) {
        self.layer = None;
        self.pending_layer = None;
        self.pending_area = None;
        self.offscreen_layer = None;
        self.cpu_stale = false;
        self.pending_publish = false;
        self.published_gpu = false;
    }
}

impl UiState {
    pub(super) fn with_screen_layer<T, E: From<ExecutionError>>(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        clip: Rect,
        rasterize: impl FnOnce(&mut Surface, bool) -> Result<T, E>,
    ) -> Result<T, E> {
        let Some(screen) = renderer.and_then(Renderer3d::resident_screen) else {
            return rasterize(&mut self.screen, false);
        };
        let size = self.screen.dimensions();
        let layer = match &mut self.raster.layer {
            Some(layer) => layer,
            slot @ None => slot.insert(
                Surface::new(size.0, size.1, 0).map_err(|_| ExecutionError::AllocationFailed)?,
            ),
        };
        let result = rasterize(layer, true);
        if let Some(area) = layer_bounds(layer, clip) {
            let queued = if result.is_ok() {
                self.queue_layer(screen, area)
            } else {
                Ok(())
            };
            if let Some(layer) = &mut self.raster.layer {
                layer.fill(area, 0);
            }
            queued?;
            if result.is_ok() {
                self.mark_screen_rendered();
            }
        }
        result
    }

    fn queue_layer(
        &mut self,
        screen: &mut dyn ResidentScreen,
        area: Rect,
    ) -> Result<(), ExecutionError> {
        let size = self.screen.dimensions();
        if self.raster.pending_layer.is_none() {
            self.raster.pending_layer = Some(
                Surface::new(size.0, size.1, 0).map_err(|_| ExecutionError::AllocationFailed)?,
            );
        }
        let layer = self
            .raster
            .layer
            .as_ref()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let pending = self
            .raster
            .pending_layer
            .as_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let fractional = |pixel: u32| {
            let alpha = pixel >> 24;
            alpha != 0 && alpha != 255
        };
        let rows = || {
            (0..area.height as usize).map(|y| {
                let start = (area.origin.y as usize + y) * size.0 as usize + area.origin.x as usize;
                start..start + area.width as usize
            })
        };
        // Two fractional layers over an unknown destination must round
        // separately. Disjoint pixels, replacement and opaque destinations
        // can be folded without changing the byte result.
        if self.raster.pending_area.is_some()
            && rows().any(|row| {
                layer.pixels()[row.clone()]
                    .iter()
                    .zip(&pending.pixels()[row])
                    .any(|(&src, &dst)| fractional(src) && fractional(dst))
            })
        {
            if let Some(previous) = self.raster.pending_area {
                screen.compose(&self.screen, pending, previous)?;
                pending.fill(previous, 0);
                self.raster.pending_area = None;
            }
        }
        for row in rows() {
            let input = &layer.pixels()[row.clone()];
            for (&pixel, out) in input
                .iter()
                .zip(&mut pending.pixels_mut_preserving_opacity()[row])
            {
                *out = source_over(pixel, *out);
            }
        }
        self.raster.pending_area = Some(
            self.raster
                .pending_area
                .map_or(area, |previous| union(previous, area)),
        );
        Ok(())
    }

    pub(crate) fn flush_screen_layer(
        &mut self,
        screen: &mut dyn ResidentScreen,
    ) -> Result<(), ExecutionError> {
        if let Some(area) = self.raster.pending_area {
            let pending = self
                .raster
                .pending_layer
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            screen.compose(&self.screen, pending, area)?;
            pending.fill(area, 0);
            self.raster.pending_area = None;
        }
        Ok(())
    }

    pub(crate) fn draw_screen<T, E>(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
        state: &mut GraphicsState,
        draw: impl FnOnce(Graphics<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<ExecutionError> + From<crate::profile::vm::NativeFault>,
    {
        self.with_screen_layer(renderer, state.physical_clip(), |surface, layer| {
            let graphics = if layer {
                Graphics::bind_screen_layer(surface, state)
            } else {
                Graphics::bind_screen(surface, state)
            };
            draw(graphics.map_err(graphics_error)?)
        })
    }

    pub(crate) fn mark_screen_rendered(&mut self) {
        self.raster.cpu_stale = true;
        self.raster.pending_publish = true;
    }

    pub(crate) fn read_screen(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
    ) -> Result<(), ExecutionError> {
        if self.raster.cpu_stale {
            let screen = renderer
                .and_then(Renderer3d::resident_screen)
                .ok_or(ExecutionError::InvalidHeapState)?;
            self.flush_screen_layer(screen)?;
            if !screen.read(&mut self.screen, false)? {
                return Err(ExecutionError::InvalidHeapState);
            }
            self.raster.cpu_stale = false;
        }
        Ok(())
    }

    pub(crate) fn cpu_write(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
    ) -> Result<(), ExecutionError> {
        if let Some(screen) = renderer.and_then(Renderer3d::resident_screen) {
            if self.raster.cpu_stale {
                self.flush_screen_layer(screen)?;
                if !screen.read(&mut self.screen, false)? {
                    return Err(ExecutionError::InvalidHeapState);
                }
                self.raster.cpu_stale = false;
            }
            screen.invalidate_color();
            self.raster.pending_publish = true;
        }
        Ok(())
    }

    pub(crate) fn publish_raster(
        &mut self,
        renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
    ) -> Result<(), ExecutionError> {
        if self.raster.pending_publish {
            if let Some(screen) = renderer.and_then(Renderer3d::resident_screen) {
                self.flush_screen_layer(screen)?;
                screen.publish(&self.screen)?;
                self.raster.published_gpu = true;
            }
            self.raster.pending_publish = false;
        }
        Ok(())
    }
}

/// Materializes the saved depth owner only when switching or exporting state.
pub(crate) fn sync_depth_owner(
    renderer: &mut dyn kilox_host::render3d::ResidentScreen,
    objects: &mut [ObjectRecord],
    owner: &mut Option<ObjectId>,
) -> Result<(), ExecutionError> {
    if let Some(id) = *owner {
        if let Some(index) = object_index(objects, id) {
            let ObjectBody::FloatArray(depth) = &mut objects[index].body else {
                return Err(ExecutionError::InvalidHeapState);
            };
            renderer.read_depth(id.0, depth)?;
        }
        *owner = None;
    }
    Ok(())
}

pub(crate) trait ScreenSyncExt {
    fn sync_screen(&mut self) -> Result<(), ExecutionError>;
}

impl ScreenSyncExt for IntMachine {
    fn sync_screen(&mut self) -> Result<(), ExecutionError> {
        if let Some(profile) = self.profile.midp_mut() {
            if let Some(ui) = profile.ui.as_mut() {
                let renderer = profile.renderer_3d.as_deref_mut();
                ui.read_screen(renderer)?;
            }
        }
        Ok(())
    }
}

pub trait PresentationExt {
    fn sync_ui_surface(&mut self) -> Result<(), ExecutionError>;
    fn read_presented_ui_surface(&mut self) -> Result<Option<&Surface>, ExecutionError>;
}

impl PresentationExt for SchedulerMachine {
    fn sync_ui_surface(&mut self) -> Result<(), ExecutionError> {
        self.engine.sync_screen()?;
        self.engine.sync_all_hd_images()?;
        if let Some(profile) = self.engine.profile.midp_mut() {
            if let Some(ui) = profile.ui.as_mut() {
                if let Some(screen) = profile
                    .renderer_3d
                    .as_deref_mut()
                    .and_then(Renderer3d::resident_screen)
                {
                    sync_depth_owner(screen, &mut self.engine.objects, &mut ui.raster.depth_owner)?;
                }
            }
        }
        Ok(())
    }
    fn read_presented_ui_surface(&mut self) -> Result<Option<&Surface>, ExecutionError> {
        let Some(profile) = self.engine.profile.midp_mut() else {
            return Ok(None);
        };
        let Some(ui) = profile.ui.as_mut() else {
            return Ok(None);
        };
        if ui.raster.published_gpu {
            let screen = profile
                .renderer_3d
                .as_deref_mut()
                .and_then(Renderer3d::resident_screen)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let (width, height) = ui.screen.dimensions();
            let previous = match &mut ui.last_completed_screen {
                Some(previous) => previous,
                slot @ None => slot.insert(
                    Surface::new(width, height, 0).map_err(|_| ExecutionError::AllocationFailed)?,
                ),
            };
            if !screen.read(previous, true)? {
                return Err(ExecutionError::InvalidHeapState);
            }
            return Ok(Some(previous));
        }
        Ok(if ui.is_painting() {
            ui.last_completed_screen.as_ref()
        } else {
            Some(&ui.screen)
        })
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let right = (a.origin.x as u32 + a.width).max(b.origin.x as u32 + b.width);
    let bottom = (a.origin.y as u32 + a.height).max(b.origin.y as u32 + b.height);
    Rect {
        origin: Point { x, y },
        width: right - x as u32,
        height: bottom - y as u32,
    }
}

pub(super) fn layer_bounds(layer: &Surface, clip: Rect) -> Option<Rect> {
    let stride = layer.dimensions().0 as usize;
    let x = clip.origin.x as usize;
    let right = x.saturating_add(clip.width as usize).min(stride);
    let y = clip.origin.y as usize;
    let bottom = y
        .saturating_add(clip.height as usize)
        .min(layer.dimensions().1 as usize);
    if x >= right || y >= bottom {
        return None;
    }
    let mut bounds = [right, bottom, x, y];
    for row in y..bottom {
        let span = &layer.pixels()[row * stride + x..row * stride + right];
        if let Some(first) = span.iter().position(|pixel| pixel >> 24 != 0) {
            let last = span.iter().rposition(|pixel| pixel >> 24 != 0)?;
            bounds[0] = bounds[0].min(x + first);
            bounds[1] = bounds[1].min(row);
            bounds[2] = bounds[2].max(x + last + 1);
            bounds[3] = row + 1;
        }
    }
    (bounds[0] < bounds[2]).then(|| Rect {
        origin: Point {
            x: bounds[0] as i32,
            y: bounds[1] as i32,
        },
        width: (bounds[2] - bounds[0]) as u32,
        height: (bounds[3] - bounds[1]) as u32,
    })
}
