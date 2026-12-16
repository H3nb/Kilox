// SPDX-License-Identifier: GPL-3.0-only
//! Host-resident HD 2D/text mirrors for mutable offscreen images and GameCanvas buffers.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_graphics::graphics::{
    text::BitmapFont, Graphics, GraphicsState, ImageAnchor, ImageTransform, Region,
};
use kilox_host::{DrawCommand2d, FontSpec, Point, Renderer3d, Shape2d, Surface};

use super::super::{font::text_error, lcdui::graphics_error};
use crate::profile::vm::{
    object_index, ExecutionError, IntMachine, NativeFault, ObjectId, ObjectRecord,
};

fn argb(state: &GraphicsState) -> u32 {
    state.color() | (u32::from(state.alpha()) << 24)
}

pub(crate) trait HdImageExt {
    fn is_hd_image(&self, id: ObjectId) -> bool;
    fn sync_hd_image_for_read(&mut self, id: ObjectId) -> Result<(), ExecutionError>;
    fn sync_hd_image_for_cpu_write(&mut self, id: ObjectId) -> Result<(), ExecutionError>;
    fn sync_all_hd_images(&mut self) -> Result<(), ExecutionError>;
    fn try_compose_hd_image_cpu_write(
        &mut self,
        target_id: ObjectId,
        graphics_slot: u32,
        rasterize: impl FnOnce(&mut Graphics<'_>, &mut [ObjectRecord]) -> Result<(), NativeFault>,
    ) -> Result<bool, NativeFault>;
    fn try_compose_hd_image_with_state(
        &mut self,
        target_id: ObjectId,
        state: &mut GraphicsState,
        rasterize: impl FnOnce(&mut Graphics<'_>, &[ObjectRecord]) -> Result<(), NativeFault>,
    ) -> Result<bool, NativeFault>;
    #[allow(clippy::too_many_arguments)]
    fn try_draw_image_text_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        font: (BitmapFont, FontSpec),
        units: &[u16],
        position: Point,
        anchor: i32,
    ) -> Result<bool, NativeFault>;
    fn try_draw_image_shape_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        shape: Shape2d,
        triangle_color: Option<u32>,
    ) -> Result<bool, NativeFault>;
    fn try_draw_image_polygon_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        vertices: &[Point],
        filled: bool,
        argb: u32,
    ) -> Result<bool, NativeFault>;
    #[allow(clippy::too_many_arguments)]
    fn try_draw_image_blit_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        source_index: usize,
        source_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault>;
    #[allow(clippy::too_many_arguments)]
    fn try_draw_screen_hd_blit(
        &mut self,
        source_index: usize,
        source_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault>;
    fn try_copy_image_area_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault>;
}

impl HdImageExt for IntMachine {
    fn is_hd_image(&self, id: ObjectId) -> bool {
        self.profile
            .ui()
            .is_some_and(|ui| ui.raster.hd_images.contains(&id))
    }
    fn sync_hd_image_for_read(&mut self, id: ObjectId) -> Result<(), ExecutionError> {
        if !self.is_hd_image(id) {
            return Ok(());
        }
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(());
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
        else {
            if let Some(ui) = profile.ui.as_mut() {
                ui.raster.hd_images.remove(&id);
            }
            return Ok(());
        };
        if let Some(index) = object_index(&self.objects, id) {
            if let Some((crate::profile::vm::TAG_IMAGE, slot)) =
                crate::profile::vm::profile_handle(&self.objects[index].body)
            {
                if let Some(image) = profile.arena.image_mut(slot) {
                    if let Some(surface) = image.render_surface() {
                        let _ = screen.read_offscreen(id.0, surface)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn sync_hd_image_for_cpu_write(&mut self, id: ObjectId) -> Result<(), ExecutionError> {
        if !self.is_hd_image(id) {
            return Ok(());
        }
        self.sync_hd_image_for_read(id)?;
        if let Some(screen) = self
            .profile
            .renderer_3d_mut()
            .map(|renderer| &mut **renderer)
            .and_then(Renderer3d::resident_screen)
        {
            screen.invalidate_offscreen(id.0);
        }
        if let Some(ui) = self.profile.ui_mut() {
            ui.raster.hd_images.remove(&id);
        }
        Ok(())
    }
    fn sync_all_hd_images(&mut self) -> Result<(), ExecutionError> {
        let ids: Vec<ObjectId> = self
            .profile
            .ui()
            .map(|ui| ui.raster.hd_images.iter().copied().collect())
            .unwrap_or_default();
        for id in ids {
            self.sync_hd_image_for_read(id)?;
        }
        Ok(())
    }
    fn try_compose_hd_image_cpu_write(
        &mut self,
        target_id: ObjectId,
        graphics_slot: u32,
        rasterize: impl FnOnce(&mut Graphics<'_>, &mut [ObjectRecord]) -> Result<(), NativeFault>,
    ) -> Result<bool, NativeFault> {
        if !self.is_hd_image(target_id) {
            return Ok(false);
        }
        let Some(target_idx) = object_index(&self.objects, target_id) else {
            return Ok(false);
        };
        let Some((crate::profile::vm::TAG_IMAGE, image_slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_idx].body)
        else {
            return Ok(false);
        };
        let IntMachine {
            objects, profile, ..
        } = self;
        let Some(profile) = profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
        else {
            return Ok(false);
        };
        let Some(ui) = profile.ui.as_mut() else {
            return Ok(false);
        };
        let Some((state, image)) = profile
            .arena
            .bind_graphics_state_and_image(graphics_slot, image_slot)
        else {
            return Ok(false);
        };
        let size = image.surface().dimensions();
        let layer = match &mut ui.raster.offscreen_layer {
            Some(layer) if layer.dimensions() == size => layer,
            slot => slot.insert(
                Surface::new(size.0, size.1, 0).map_err(|_| ExecutionError::AllocationFailed)?,
            ),
        };
        let clip = state.physical_clip();
        let result = {
            let mut graphics = Graphics::bind_screen_layer(layer, state).map_err(graphics_error)?;
            rasterize(&mut graphics, objects)
        };
        let area = super::layer_bounds(layer, clip);
        let composed = if result.is_ok() {
            if let Some(area) = area {
                screen
                    .compose_offscreen(target_id.0, image.surface(), layer, area)
                    .map_err(ExecutionError::from)
            } else {
                Ok(())
            }
        } else {
            Ok(())
        };
        if let Some(area) = area {
            layer.fill(area, 0);
        } else if result.is_err() {
            layer.pixels_mut().fill(0);
        }
        result?;
        composed?;
        Ok(true)
    }
    fn try_compose_hd_image_with_state(
        &mut self,
        target_id: ObjectId,
        state: &mut GraphicsState,
        rasterize: impl FnOnce(&mut Graphics<'_>, &[ObjectRecord]) -> Result<(), NativeFault>,
    ) -> Result<bool, NativeFault> {
        if !self.is_hd_image(target_id) {
            return Ok(false);
        }
        let Some(target_idx) = object_index(&self.objects, target_id) else {
            return Ok(false);
        };
        let Some((crate::profile::vm::TAG_IMAGE, image_slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_idx].body)
        else {
            return Ok(false);
        };
        let IntMachine {
            objects, profile, ..
        } = self;
        let Some(profile) = profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
        else {
            return Ok(false);
        };
        let Some(ui) = profile.ui.as_mut() else {
            return Ok(false);
        };
        let Some(image) = profile.arena.image(image_slot) else {
            return Ok(false);
        };
        let size = image.surface().dimensions();
        let layer = match &mut ui.raster.offscreen_layer {
            Some(layer) if layer.dimensions() == size => layer,
            slot => slot.insert(
                Surface::new(size.0, size.1, 0).map_err(|_| ExecutionError::AllocationFailed)?,
            ),
        };
        let clip = state.physical_clip();
        let result = {
            let mut graphics = Graphics::bind_screen_layer(layer, state).map_err(graphics_error)?;
            rasterize(&mut graphics, objects)
        };
        let area = super::layer_bounds(layer, clip);
        let composed = if result.is_ok() {
            if let Some(area) = area {
                screen
                    .compose_offscreen(target_id.0, image.surface(), layer, area)
                    .map_err(ExecutionError::from)
            } else {
                Ok(())
            }
        } else {
            Ok(())
        };
        if let Some(area) = area {
            layer.fill(area, 0);
        } else if result.is_err() {
            layer.pixels_mut().fill(0);
        }
        result?;
        composed?;
        Ok(true)
    }
    fn try_draw_image_text_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        (font, spec): (BitmapFont, FontSpec),
        units: &[u16],
        position: Point,
        anchor: i32,
    ) -> Result<bool, NativeFault> {
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let Some((tag, image_slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_index].body)
        else {
            return Ok(false);
        };
        if tag != crate::profile::vm::TAG_IMAGE {
            return Ok(false);
        }
        let Some(image) = profile.arena.image(image_slot) else {
            return Ok(false);
        };
        if !image.is_mutable() {
            return Ok(false);
        }
        let (x, y) = font
            .text_origin(units, position, anchor, state.translation())
            .map_err(text_error)?;
        let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else {
            return Ok(false);
        };
        let cmd = DrawCommand2d::DrawText {
            units,
            font: spec,
            top_left: Point { x, y },
            clip: state.physical_clip(),
            color: font.apply_light_alpha(argb(state)),
        };
        if screen
            .submit_offscreen_2d(target_id.0, image.surface(), &cmd)
            .map_err(ExecutionError::from)?
        {
            if let Some(ui) = self.profile.ui_mut() {
                ui.raster.hd_images.insert(target_id);
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn try_draw_image_shape_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        shape: Shape2d,
        triangle_color: Option<u32>,
    ) -> Result<bool, NativeFault> {
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let Some((tag, image_slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_index].body)
        else {
            return Ok(false);
        };
        if tag != crate::profile::vm::TAG_IMAGE {
            return Ok(false);
        }
        let Some(image) = profile.arena.image(image_slot) else {
            return Ok(false);
        };
        if !image.is_mutable() {
            return Ok(false);
        }
        let cmd = DrawCommand2d::Shape {
            shape,
            translation: state.translation(),
            clip: state.physical_clip(),
            color: triangle_color.unwrap_or_else(|| argb(state)),
            stroke_dotted: triangle_color.is_none()
                && state.stroke_style() == kilox_graphics::graphics::StrokeStyle::Dotted,
        };
        if screen
            .submit_offscreen_2d(target_id.0, image.surface(), &cmd)
            .map_err(ExecutionError::from)?
        {
            if let Some(ui) = self.profile.ui_mut() {
                ui.raster.hd_images.insert(target_id);
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn try_draw_image_polygon_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        vertices: &[Point],
        filled: bool,
        argb: u32,
    ) -> Result<bool, NativeFault> {
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let Some((tag, image_slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_index].body)
        else {
            return Ok(false);
        };
        if tag != crate::profile::vm::TAG_IMAGE {
            return Ok(false);
        }
        let Some(image) = profile.arena.image(image_slot) else {
            return Ok(false);
        };
        if !image.is_mutable() {
            return Ok(false);
        }
        let cmd = DrawCommand2d::Polygon {
            vertices,
            filled,
            translation: state.translation(),
            clip: state.physical_clip(),
            color: argb,
        };
        if screen
            .submit_offscreen_2d(target_id.0, image.surface(), &cmd)
            .map_err(ExecutionError::from)?
        {
            if let Some(ui) = self.profile.ui_mut() {
                ui.raster.hd_images.insert(target_id);
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn try_draw_image_blit_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        source_index: usize,
        source_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault> {
        let source_is_hd = self.is_hd_image(source_id);
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let dst_slot = match crate::profile::vm::profile_handle(&self.objects[target_index].body) {
            Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
            _ => return Ok(false),
        };
        let src_slot = match crate::profile::vm::profile_handle(&self.objects[source_index].body) {
            Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
            _ => return Ok(false),
        };
        let (Some(dst_img), Some(src_img)) =
            (profile.arena.image(dst_slot), profile.arena.image(src_slot))
        else {
            return Ok(false);
        };
        if !dst_img.is_mutable() {
            return Ok(false);
        }
        let Some(mut cmd) = state
            .region_command(src_img.surface(), region, transform, destination, anchor)
            .map_err(graphics_error)?
        else {
            return Ok(true);
        };
        let accepted = if source_is_hd {
            let DrawCommand2d::BlitSurface {
                source,
                transform,
                top_left,
                clip,
                ..
            } = cmd
            else {
                return Ok(false);
            };
            screen
                .blit_offscreen_to_offscreen(
                    target_id.0,
                    dst_img.surface(),
                    source_id.0,
                    source,
                    transform,
                    top_left,
                    clip,
                )
                .map_err(ExecutionError::from)?
        } else {
            if let DrawCommand2d::BlitSurface { cache_key, .. } = &mut cmd {
                *cache_key = Some((source_id.0, src_img.version()));
            }
            screen
                .submit_offscreen_2d(target_id.0, dst_img.surface(), &cmd)
                .map_err(ExecutionError::from)?
        };
        if accepted {
            if let Some(ui) = self.profile.ui_mut() {
                ui.raster.hd_images.insert(target_id);
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn try_draw_screen_hd_blit(
        &mut self,
        source_index: usize,
        source_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault> {
        if !self.is_hd_image(source_id) {
            return Ok(false);
        }
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let src_slot = match crate::profile::vm::profile_handle(&self.objects[source_index].body) {
            Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
            _ => return Ok(false),
        };
        let Some(src_img) = profile.arena.image(src_slot) else {
            return Ok(false);
        };
        let Some(cmd) = state
            .region_command(src_img.surface(), region, transform, destination, anchor)
            .map_err(graphics_error)?
        else {
            return Ok(true);
        };
        let DrawCommand2d::BlitSurface {
            source,
            transform,
            top_left,
            clip,
            ..
        } = cmd
        else {
            return Ok(false);
        };
        let ui = profile
            .ui
            .as_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        ui.flush_screen_layer(screen)?;
        if screen
            .blit_offscreen_to_screen(&ui.screen, source_id.0, source, transform, top_left, clip)
            .map_err(ExecutionError::from)?
        {
            ui.mark_screen_rendered();
            return Ok(true);
        }
        Ok(false)
    }
    fn try_copy_image_area_hd(
        &mut self,
        target_index: usize,
        target_id: ObjectId,
        state: &GraphicsState,
        region: Region,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<bool, NativeFault> {
        if !self.is_hd_image(target_id) {
            return Ok(false);
        }
        let Some(profile) = self.profile.midp_mut() else {
            return Ok(false);
        };
        let Some(screen) = profile
            .renderer_3d
            .as_deref_mut()
            .and_then(Renderer3d::resident_screen)
            .filter(|screen| screen.supports_2d_commands())
        else {
            return Ok(false);
        };
        let Some((crate::profile::vm::TAG_IMAGE, slot)) =
            crate::profile::vm::profile_handle(&self.objects[target_index].body)
        else {
            return Ok(false);
        };
        let Some(img) = profile.arena.image(slot) else {
            return Ok(false);
        };
        if !img.is_mutable() {
            return Ok(false);
        }
        let Some((source, dest_origin)) = state
            .copy_area_rects(img.surface().dimensions(), region, destination, anchor)
            .map_err(graphics_error)?
        else {
            return Ok(true);
        };
        screen
            .copy_offscreen_area(target_id.0, source, dest_origin)
            .map_err(ExecutionError::from)
            .map_err(Into::into)
    }
}
