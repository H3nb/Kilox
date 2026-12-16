// SPDX-License-Identifier: GPL-3.0-only
//! LCDUI CopyArea and shape drawing dispatched from `dispatch.rs`.

use super::call::LcduiCall;
use super::draw;
use super::image::{graphics_error, int, region, surface_error};
use crate::graphics::ImageAnchor;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    profile_handle, ClassId, ExecutionError, GraphicsTarget, IntMachine, NativeFault, ObjectBody,
    ObjectId, Value, TAG_GRAPHICS, TAG_IMAGE,
};
use crate::surface::Point;

pub(crate) trait GraphicsDrawingExt {
    fn copy_area(
        &mut self,
        receiver: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault>;
    fn draw_shape(
        &mut self,
        call: LcduiCall,
        receiver: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault>;
    fn draw_rgb_into_image(
        &mut self,
        receiver: usize,
        target_id: ObjectId,
        target: usize,
        source: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault>;
    fn self_blit_image(
        &mut self,
        call: LcduiCall,
        receiver: usize,
        receiver_id: ObjectId,
        target_id: ObjectId,
        target: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault>;
}

impl GraphicsDrawingExt for IntMachine {
    fn copy_area(
        &mut self,
        receiver: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault> {
        let receiver_id = self.objects[receiver].id;
        let Some(graphics_profile) = self.profile_graphics(receiver_id) else {
            unreachable!("validated Graphics");
        };
        let (target_id, target) = match graphics_profile.target {
            GraphicsTarget::Image(id) => (
                id,
                self.lcdui_index(Value::Object(id), self.midp_id(MidpClass::Image))?,
            ),
            GraphicsTarget::Screen { .. } => {
                return Err(NativeFault::Guest(ClassId::IllegalStateException))
            }
        };
        let anchor = ImageAnchor::try_from(int(arguments[7])).map_err(graphics_error)?;
        let copy_region = region(&arguments[1..]);
        let copy_dest = Point {
            x: int(arguments[5]),
            y: int(arguments[6]),
        };
        let state_copy = {
            let Some(graphics) = self.profile_graphics(receiver_id) else {
                unreachable!("validated Graphics");
            };
            graphics.state.clone()
        };
        if self.try_copy_image_area_hd(
            target,
            target_id,
            &state_copy,
            copy_region,
            copy_dest,
            anchor,
        )? {
            return Ok(None);
        }
        self.sync_hd_image_for_cpu_write(target_id)?;
        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
            Some((TAG_GRAPHICS, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let image_slot = match profile_handle(&self.objects[target].body) {
            Some((TAG_IMAGE, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let Some((state, image)) = self
            .profile
            .arena_mut()?
            .bind_graphics_and_image_mut(graphics_slot, image_slot)
        else {
            unreachable!("validated Graphics target")
        };
        image
            .bind_graphics(state)
            .map_err(graphics_error)?
            .copy_image_area(copy_region, copy_dest, anchor)
            .map_err(graphics_error)?;
        Ok(None)
    }
    fn draw_shape(
        &mut self,
        call: LcduiCall,
        receiver: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault> {
        let shape = draw::shape(call, &arguments[1..])?;
        let receiver_id = self.objects[receiver].id;
        let Some(graphics_profile) = self.profile_graphics(receiver_id) else {
            unreachable!("validated Graphics")
        };
        let target = graphics_profile.target.clone();
        if matches!(target, GraphicsTarget::Screen { .. }) {
            let graphics_slot = match profile_handle(&self.objects[receiver].body) {
                Some((TAG_GRAPHICS, slot)) => slot,
                _ => unreachable!("validated Graphics target"),
            };
            let profile = self
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Some(graphics_profile) = profile.arena.graphics_mut(graphics_slot) else {
                unreachable!("Graphics")
            };
            let state = &mut graphics_profile.state;
            profile
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .draw_screen_shape(profile.renderer_3d.as_deref_mut(), state, shape, None)?;
            return Ok(None);
        }
        let GraphicsTarget::Image(target_id) = target else {
            unreachable!("image target")
        };
        let target = self.lcdui_index(Value::Object(target_id), self.midp_id(MidpClass::Image))?;
        let state_copy = {
            let Some(graphics) = self.profile_graphics(receiver_id) else {
                unreachable!("validated Graphics")
            };
            graphics.state.clone()
        };
        if self.try_draw_image_shape_hd(target, target_id, &state_copy, shape, None)? {
            return Ok(None);
        }
        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
            Some((TAG_GRAPHICS, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        if self.try_compose_hd_image_cpu_write(target_id, graphics_slot, |graphics, _| {
            super::super::screen_raster::raster_shape(graphics, shape, None).map_err(Into::into)
        })? {
            return Ok(None);
        }
        self.sync_hd_image_for_cpu_write(target_id)?;
        let image_slot = match profile_handle(&self.objects[target].body) {
            Some((TAG_IMAGE, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let Some((state, image)) = self
            .profile
            .arena_mut()?
            .bind_graphics_and_image_mut(graphics_slot, image_slot)
        else {
            unreachable!("validated Graphics target")
        };
        let mut graphics = image
            .bind_graphics(state)
            .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
        super::super::screen_raster::raster_shape(&mut graphics, shape, None)?;
        Ok(None)
    }
    fn draw_rgb_into_image(
        &mut self,
        receiver: usize,
        target_id: ObjectId,
        target: usize,
        source: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault> {
        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
            Some((TAG_GRAPHICS, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        if self.try_compose_hd_image_cpu_write(target_id, graphics_slot, |graphics, objects| {
            let ObjectBody::IntArray(data) = &objects[source].body else {
                unreachable!("validated Graphics target")
            };
            draw::blit(
                LcduiCall::DrawRgb,
                graphics,
                draw::DrawSource::IntArray(data),
                &arguments[1..],
            )
        })? {
            return Ok(None);
        }
        self.sync_hd_image_for_cpu_write(target_id)?;
        let target_slot = match profile_handle(&self.objects[target].body) {
            Some((TAG_IMAGE, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let Some((state, image)) = self
            .profile
            .arena_mut()?
            .bind_graphics_and_image_mut(graphics_slot, target_slot)
        else {
            unreachable!("validated Graphics target")
        };
        let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
        let ObjectBody::IntArray(data) = &self.objects[source].body else {
            unreachable!("validated Graphics target")
        };
        draw::blit(
            LcduiCall::DrawRgb,
            &mut graphics,
            draw::DrawSource::IntArray(data),
            &arguments[1..],
        )?;
        Ok(None)
    }
    fn self_blit_image(
        &mut self,
        call: LcduiCall,
        receiver: usize,
        receiver_id: ObjectId,
        target_id: ObjectId,
        target: usize,
        arguments: &[Value],
    ) -> Result<Option<Value>, NativeFault> {
        // MIDP requires drawRegion to throw IllegalArgumentException on self-draw,
        // while drawImage self-drawing is undefined and used by real MIDlets.
        if call == LcduiCall::DrawRegion {
            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
        }
        if self.is_hd_image(target_id) {
            let (region, transform, destination, anchor) = {
                let Some(source_image) = self.profile_image(target_id) else {
                    unreachable!("validated image source")
                };
                let img_blit = draw::image_blit(call, source_image, &arguments[1..])?;
                (
                    img_blit.region,
                    img_blit.transform,
                    img_blit.destination,
                    img_blit.anchor,
                )
            };
            let state_copy = {
                let Some(graphics) = self.profile_graphics(receiver_id) else {
                    unreachable!("validated Graphics")
                };
                graphics.state.clone()
            };
            if self.try_draw_image_blit_hd(
                target,
                target_id,
                target,
                target_id,
                &state_copy,
                region,
                transform,
                destination,
                anchor,
            )? {
                return Ok(None);
            }
        }
        self.sync_hd_image_for_cpu_write(target_id)?;
        let snapshot = {
            let Some(img) = self.profile_image(target_id) else {
                unreachable!("validated image source")
            };
            img.immutable_copy().map_err(surface_error)?
        };
        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
            Some((TAG_GRAPHICS, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let image_slot = match profile_handle(&self.objects[target].body) {
            Some((TAG_IMAGE, slot)) => slot,
            _ => unreachable!("validated Graphics target"),
        };
        let Some((state, image)) = self
            .profile
            .arena_mut()?
            .bind_graphics_and_image_mut(graphics_slot, image_slot)
        else {
            unreachable!("validated Graphics target")
        };
        let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
        draw::blit(
            call,
            &mut graphics,
            draw::DrawSource::Image(&snapshot),
            &arguments[1..],
        )?;
        Ok(None)
    }
}
