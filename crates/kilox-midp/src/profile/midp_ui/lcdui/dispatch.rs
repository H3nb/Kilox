// SPDX-License-Identifier: GPL-3.0-only
use super::call::LcduiCall;
use super::draw::{self, blit};
use super::image::{
    encoded_image_dimensions, encoded_image_source, graphics_error, int, named_image_decode_error,
    named_image_dimensions, named_image_resource, png_error, region, region_image_request,
    surface_error,
};
use crate::graphics::{
    image::{ImageRegionCopyError, RasterImage},
    GraphicsState, RgbLayout, StrokeStyle,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    object_index, profile_handle, ClassId, ExecutionError, GraphicsProfile, GraphicsTarget,
    IntMachine, NativeFault, ObjectBody, ObjectId, ObjectRecord, SessionServiceHandler, Value,
    TAG_GRAPHICS, TAG_IMAGE,
};
use crate::surface::{Point, MAX_PIXELS};
pub trait MachineImagesExt {
    fn image(&self, id: ObjectId) -> Option<&RasterImage>;
    fn graphics_target(&self, id: ObjectId) -> Option<ObjectId>;
    fn graphics_state(&self, id: ObjectId) -> Option<&GraphicsState>;
}

impl MachineImagesExt for IntMachine {
    fn image(&self, id: ObjectId) -> Option<&RasterImage> {
        self.profile_image(id)
    }
    fn graphics_target(&self, id: ObjectId) -> Option<ObjectId> {
        match self.profile_graphics(id)?.target {
            GraphicsTarget::Image(id) => Some(id),
            GraphicsTarget::Screen { .. } => None,
        }
    }
    fn graphics_state(&self, id: ObjectId) -> Option<&GraphicsState> {
        Some(&self.profile_graphics(id)?.state)
    }
}
pub(crate) trait LcduiDispatchExt {
    fn lcdui_index(&self, value: Value, class: ClassId) -> Result<usize, NativeFault>;
    fn reserve_lcdui_object(&mut self) -> Result<(), NativeFault>;
    fn commit_lcdui_image(&mut self, image: RasterImage) -> Result<Value, ExecutionError>;
    fn commit_lcdui_object(
        &mut self,
        id: ObjectId,
        class: ClassId,
        body: ObjectBody,
    ) -> Result<Value, ExecutionError>;
    fn check_image_budget(&self, width: i32, height: i32) -> Result<(), NativeFault>;
    fn snapshot_image_for_display(
        &mut self,
        source: Option<ObjectId>,
    ) -> Result<Option<ObjectId>, NativeFault>;
    fn call_lcdui(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, NativeFault>;
    fn call_lcdui_with_services(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
        caller: ClassId,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, NativeFault>;
}
impl LcduiDispatchExt for IntMachine {
    fn lcdui_index(&self, value: Value, class: ClassId) -> Result<usize, NativeFault> {
        if value == Value::Null {
            return Err(NativeFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = value else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        let index =
            object_index(&self.objects, id).ok_or(ExecutionError::UnsupportedClassOperation)?;
        let object = self
            .objects
            .get(index)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        if object.class != class || !object.construction_complete {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        Ok(index)
    }
    fn reserve_lcdui_object(&mut self) -> Result<(), NativeFault> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.available_object_id()?;
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        Ok(())
    }
    fn commit_lcdui_image(&mut self, image: RasterImage) -> Result<Value, ExecutionError> {
        let id = self.available_object_id()?;
        let slot = self.profile.arena_mut()?.insert_image(image);
        self.commit_lcdui_object(
            id,
            self.midp_id(MidpClass::Image),
            ObjectBody::ProfileHandle {
                tag: TAG_IMAGE,
                slot,
            },
        )
    }
    fn commit_lcdui_object(
        &mut self,
        id: ObjectId,
        class: ClassId,
        body: ObjectBody,
    ) -> Result<Value, ExecutionError> {
        self.push_non_user_object(ObjectRecord {
            id,
            class,
            construction_complete: true,
            throwable_trace: None,
            body,
        })?;
        Ok(Value::Object(id))
    }
    fn check_image_budget(&self, width: i32, height: i32) -> Result<(), NativeFault> {
        let pixels = (width as u64)
            .checked_mul(height as u64)
            .filter(|count| *count <= MAX_PIXELS as u64)
            .ok_or(ExecutionError::ImageLimitExceeded)?;
        if self
            .image_bytes
            .checked_add(pixels as usize * 4)
            .is_none_or(|total| total > self.heap_limits.image_bytes)
        {
            return Err(ExecutionError::ImageLimitExceeded.into());
        }
        Ok(())
    }
    fn snapshot_image_for_display(
        &mut self,
        source: Option<ObjectId>,
    ) -> Result<Option<ObjectId>, NativeFault> {
        let Some(id) = source else {
            return Ok(None);
        };
        let image = self.image(id).ok_or(ExecutionError::InvalidHeapState)?;
        if !image.is_mutable() {
            return Ok(None);
        }
        let (width, height) = image.surface().dimensions();
        self.check_image_budget(width as i32, height as i32)?;
        self.reserve_lcdui_object()?;
        let snapshot = self
            .image(id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .immutable_copy()
            .map_err(surface_error)?;
        let Value::Object(id) = self.commit_lcdui_image(snapshot)? else {
            unreachable!("image object");
        };
        Ok(Some(id))
    }
    fn call_lcdui(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, NativeFault> {
        self.call_lcdui_with_services(call, arguments, context_id, ClassId::Object, None)
    }
    fn call_lcdui_with_services(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
        caller: ClassId,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, NativeFault> {
        if let LcduiCall::StreamImage(call) = call {
            return self.call_image_stream(call, arguments);
        }
        if let LcduiCall::Ui(call) = call {
            return self.call_ui(call, arguments, services);
        }
        if let LcduiCall::Text(call) = call {
            return self.call_text(call, arguments, context_id);
        }
        if call == LcduiCall::CreateEncodedImage {
            let source = encoded_image_source(arguments, &self.objects)?;
            let (width, height) = encoded_image_dimensions(source)?;
            self.check_image_budget(width as i32, height as i32)?;
            self.reserve_lcdui_object()?;
            let source = encoded_image_source(arguments, &self.objects)?;
            let mut encoded = Vec::new();
            encoded
                .try_reserve_exact(source.len())
                .map_err(|_| ExecutionError::AllocationFailed)?;
            encoded.extend(source.iter().map(|byte| *byte as u8));
            let image = RasterImage::from_encoded(&encoded).map_err(png_error)?;
            return Ok(Some(self.commit_lcdui_image(image)?));
        }
        if call == LcduiCall::CreateNamedImage {
            let encoded = named_image_resource(self, caller, arguments[0], services)?;
            let (width, height) = named_image_dimensions(&encoded)?;
            self.check_image_budget(width as i32, height as i32)?;
            self.reserve_lcdui_object()?;
            let image = RasterImage::from_encoded(&encoded).map_err(named_image_decode_error)?;
            return Ok(Some(self.commit_lcdui_image(image)?));
        }
        if call == LcduiCall::CreateImageCopy {
            let source_index = self.lcdui_index(arguments[0], self.midp_id(MidpClass::Image))?;
            let source_id = self.objects[source_index].id;
            self.sync_hd_image_for_read(source_id)?;
            let Some(source) = self.profile_image(source_id) else {
                unreachable!("validated image copy source")
            };
            if !source.is_mutable() {
                return Ok(Some(arguments[0]));
            }
            let (width, height) = source.surface().dimensions();
            self.check_image_budget(width as i32, height as i32)?;
            self.reserve_lcdui_object()?;
            let Some(source) = self.profile_image(source_id) else {
                unreachable!("validated image copy source")
            };
            let image = source.immutable_copy().map_err(surface_error)?;
            return Ok(Some(self.commit_lcdui_image(image)?));
        }
        if call == LcduiCall::CreateImageRegion {
            let request = region_image_request(
                arguments,
                &self.objects,
                self.profile.arena(),
                self.midp_id(MidpClass::Image),
            )?;
            let source_id = self.objects[request.source_index].id;
            self.sync_hd_image_for_read(source_id)?;
            self.check_image_budget(request.width as i32, request.height as i32)?;
            self.reserve_lcdui_object()?;
            let Some(source) = self.profile_image(source_id) else {
                unreachable!("validated image region source")
            };
            let image = source
                .immutable_region_copy(request.region, request.transform)
                .map_err(|error| match error {
                    ImageRegionCopyError::InvalidRegion => {
                        NativeFault::Guest(ClassId::IllegalArgumentException)
                    }
                    ImageRegionCopyError::Surface(error) => surface_error(error),
                })?;
            return Ok(Some(self.commit_lcdui_image(image)?));
        }
        if call.is_static() {
            let (width, height) = if call == LcduiCall::CreateImage {
                (int(arguments[0]), int(arguments[1]))
            } else {
                (int(arguments[1]), int(arguments[2]))
            };
            let source = if call == LcduiCall::CreateRgbImage {
                Some(self.lcdui_index(arguments[0], ClassId::IntArray)?)
            } else {
                None
            };
            if width <= 0 || height <= 0 {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            }
            let process_alpha = if source.is_some() {
                match int(arguments[3]) {
                    0 => false,
                    1 => true,
                    _ => return Err(ExecutionError::UnsupportedClassOperation.into()),
                }
            } else {
                false
            };
            if let Some(index) = source {
                let ObjectBody::IntArray(data) = &self.objects[index].body else {
                    unreachable!("validated RGB array")
                };
                if (data.len() as u64) < width as u64 * height as u64 {
                    return Err(NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException));
                }
            }
            self.check_image_budget(width, height)?;
            self.reserve_lcdui_object()?;
            let image = if let Some(index) = source {
                let ObjectBody::IntArray(data) = &self.objects[index].body else {
                    unreachable!("validated RGB array")
                };
                RasterImage::from_rgb_int(width as u32, height as u32, data, process_alpha)
                    .map_err(surface_error)?
            } else {
                RasterImage::new_mutable(width as u32, height as u32).map_err(surface_error)?
            };
            return Ok(Some(self.commit_lcdui_image(image)?));
        }
        let receiver =
            self.lcdui_index(arguments[0], call.owner(&self.program.class_environment))?;
        if call.owner(&self.program.class_environment) == self.midp_id(MidpClass::Graphics) {
            self.validate_screen_graphics(receiver, context_id)?;
        }
        if call == LcduiCall::GetDisplayColor {
            let _ = receiver;
            return Ok(Some(Value::Int(int(arguments[1]) & 0x00ff_ffff)));
        }
        match call {
            LcduiCall::GetGraphics => {
                let receiver_id = self.objects[receiver].id;
                let Some(image) = self.profile_image(receiver_id) else {
                    unreachable!("validated image")
                };
                if !image.is_mutable() {
                    return Err(NativeFault::Guest(ClassId::IllegalStateException));
                }
                self.reserve_lcdui_object()?;
                let state = {
                    let Some(image) = self.profile_image(receiver_id) else {
                        unreachable!("validated image")
                    };
                    GraphicsState::new(image.surface())
                };
                let id = self.available_object_id()?;
                let slot = self.profile.arena_mut()?.insert_graphics(GraphicsProfile {
                    target: GraphicsTarget::Image(receiver_id),
                    state,
                    font: None,
                });
                Ok(Some(self.commit_lcdui_object(
                    id,
                    self.midp_id(MidpClass::Graphics),
                    ObjectBody::ProfileHandle {
                        tag: TAG_GRAPHICS,
                        slot,
                    },
                )?))
            }
            LcduiCall::Width | LcduiCall::Height | LcduiCall::IsMutable => {
                let receiver_id = self.objects[receiver].id;
                let Some(image) = self.profile_image(receiver_id) else {
                    unreachable!("validated image")
                };
                let (width, height) = image.surface().dimensions();
                Ok(Some(Value::Int(match call {
                    LcduiCall::Width => width as i32,
                    LcduiCall::Height => height as i32,
                    _ => i32::from(image.is_mutable()),
                })))
            }
            LcduiCall::GetRgb => {
                let image_id = self.objects[receiver].id;
                self.sync_hd_image_for_read(image_id)?;
                let output = self.lcdui_index(arguments[1], ClassId::IntArray)?;
                let layout = RgbLayout {
                    offset: int(arguments[2]),
                    scanlength: int(arguments[3]),
                };
                let region = region(&arguments[4..]);
                let err = ExecutionError::InvalidHeapState;
                let Some((TAG_IMAGE, slot)) = profile_handle(&self.objects[receiver].body) else {
                    return Err(err.into());
                };
                let image = self.profile.arena().image(slot).ok_or(err)?;
                let Some(ObjectBody::IntArray(data)) =
                    self.objects.get_mut(output).map(|o| &mut o.body)
                else {
                    return Err(err.into());
                };
                image
                    .read_rgb_int(data, layout, region)
                    .map_err(graphics_error)?;
                Ok(None)
            }
            LcduiCall::GetColor
            | LcduiCall::GetGrayScale
            | LcduiCall::GetStrokeStyle
            | LcduiCall::GetRedComponent
            | LcduiCall::GetGreenComponent
            | LcduiCall::GetBlueComponent
            | LcduiCall::GetTranslateX
            | LcduiCall::GetTranslateY
            | LcduiCall::GetClipX
            | LcduiCall::GetClipY
            | LcduiCall::GetClipWidth
            | LcduiCall::GetClipHeight => {
                let receiver_id = self.objects[receiver].id;
                let Some(graphics) = self.profile_graphics(receiver_id) else {
                    unreachable!("validated Graphics")
                };
                let state = &graphics.state;
                Ok(Some(Value::Int(match call {
                    LcduiCall::GetColor => state.color() as i32,
                    LcduiCall::GetGrayScale => {
                        let color = state.color();
                        let r = (color >> 16) & 0xff;
                        let g = (color >> 8) & 0xff;
                        let b = color & 0xff;
                        ((r * 77 + g * 150 + b * 29) >> 8) as i32
                    }
                    LcduiCall::GetStrokeStyle => state.stroke_style() as i32,
                    LcduiCall::GetRedComponent => (state.color() >> 16) as i32,
                    LcduiCall::GetGreenComponent => ((state.color() >> 8) & 255) as i32,
                    LcduiCall::GetBlueComponent => (state.color() & 255) as i32,
                    LcduiCall::GetTranslateX => state.translation().x,
                    LcduiCall::GetTranslateY => state.translation().y,
                    LcduiCall::GetClipX => state.clip().x,
                    LcduiCall::GetClipY => state.clip().y,
                    LcduiCall::GetClipWidth => state.clip().width,
                    _ => state.clip().height,
                })))
            }
            LcduiCall::SetColor
            | LcduiCall::SetRgbColor
            | LcduiCall::SetGrayScale
            | LcduiCall::SetStrokeStyle
            | LcduiCall::Translate
            | LcduiCall::SetClip
            | LcduiCall::ClipRect => {
                let receiver_id = self.objects[receiver].id;
                let Some(graphics) = self.profile_graphics_mut(receiver_id) else {
                    unreachable!("validated Graphics")
                };
                let state = &mut graphics.state;
                match call {
                    LcduiCall::SetColor => state.set_color(int(arguments[1]) as u32),
                    LcduiCall::SetRgbColor => state
                        .set_rgb(int(arguments[1]), int(arguments[2]), int(arguments[3]))
                        .map_err(|_| NativeFault::Guest(ClassId::IllegalArgumentException))?,
                    LcduiCall::SetGrayScale => state
                        .set_gray_scale(int(arguments[1]))
                        .map_err(|_| NativeFault::Guest(ClassId::IllegalArgumentException))?,
                    LcduiCall::SetStrokeStyle => {
                        let style = match int(arguments[1]) {
                            0 => StrokeStyle::Solid,
                            1 => StrokeStyle::Dotted,
                            _ => return Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
                        };
                        state.set_stroke_style(style);
                    }
                    LcduiCall::Translate => state
                        .translate(Point {
                            x: int(arguments[1]),
                            y: int(arguments[2]),
                        })
                        .map_err(|_| ExecutionError::GraphicsStateLimitExceeded)?,
                    LcduiCall::ClipRect => state.clip_rect(region(&arguments[1..])),
                    _ => state.set_clip(region(&arguments[1..])),
                }
                Ok(None)
            }
            LcduiCall::DrawImage | LcduiCall::DrawRegion | LcduiCall::DrawRgb => {
                let source_class = if call == LcduiCall::DrawRgb {
                    ClassId::IntArray
                } else {
                    self.midp_id(MidpClass::Image)
                };
                let source = self.lcdui_index(arguments[1], source_class)?;
                let receiver_id = self.objects[receiver].id;
                let Some(graphics_profile) = self.profile_graphics(receiver_id) else {
                    unreachable!("validated Graphics");
                };
                let target = match graphics_profile.target {
                    GraphicsTarget::Image(id) => Some((
                        id,
                        self.lcdui_index(Value::Object(id), self.midp_id(MidpClass::Image))?,
                    )),
                    GraphicsTarget::Screen { .. } => None,
                };
                if let Some((target_id, target)) = target {
                    if target == source {
                        // MIDP requires drawRegion to throw IllegalArgumentException on self-draw,
                        // while drawImage self-drawing is undefined and used by real MIDlets.
                        if call == LcduiCall::DrawRegion {
                            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
                        }
                        self.sync_hd_image_for_cpu_write(target_id)?;
                        let source_id = self.objects[source].id;
                        let snapshot = {
                            let Some(img) = self.profile_image(source_id) else {
                                unreachable!("validated image source")
                            };
                            img.immutable_copy().map_err(surface_error)?
                        };
                        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
                            Some((TAG_GRAPHICS, slot)) => slot,
                            _ => unreachable!("validated Graphics target"),
                        };
                        let image_slot = match profile_handle(&self.objects[source].body) {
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
                        blit(
                            call,
                            &mut graphics,
                            draw::DrawSource::Image(&snapshot),
                            &arguments[1..],
                        )?;
                        return Ok(None);
                    }
                    if call != LcduiCall::DrawRgb {
                        let source_id = self.objects[source].id;
                        let (region, transform, destination, anchor) = {
                            let Some(source_image) = self.profile_image(source_id) else {
                                unreachable!("validated Graphics")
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
                            source,
                            source_id,
                            &state_copy,
                            region,
                            transform,
                            destination,
                            anchor,
                        )? {
                            return Ok(None);
                        }
                        self.sync_hd_image_for_read(source_id)?;
                    }
                    if call == LcduiCall::DrawRgb {
                        let graphics_slot = match profile_handle(&self.objects[receiver].body) {
                            Some((TAG_GRAPHICS, slot)) => slot,
                            _ => unreachable!("validated Graphics target"),
                        };
                        if self.try_compose_hd_image_cpu_write(
                            target_id,
                            graphics_slot,
                            |graphics, objects| {
                                let ObjectBody::IntArray(data) = &objects[source].body else {
                                    unreachable!("validated Graphics target")
                                };
                                blit(
                                    call,
                                    graphics,
                                    draw::DrawSource::IntArray(data),
                                    &arguments[1..],
                                )
                            },
                        )? {
                            return Ok(None);
                        }
                    }
                    self.sync_hd_image_for_cpu_write(target_id)?;
                    let graphics_slot = match profile_handle(&self.objects[receiver].body) {
                        Some((TAG_GRAPHICS, slot)) => slot,
                        _ => unreachable!("validated Graphics target"),
                    };
                    let target_slot = match profile_handle(&self.objects[target].body) {
                        Some((TAG_IMAGE, slot)) => slot,
                        _ => unreachable!("validated Graphics target"),
                    };
                    if call == LcduiCall::DrawRgb {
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
                        blit(
                            call,
                            &mut graphics,
                            draw::DrawSource::IntArray(data),
                            &arguments[1..],
                        )?;
                    } else {
                        let source_slot = match profile_handle(&self.objects[source].body) {
                            Some((TAG_IMAGE, slot)) => slot,
                            _ => unreachable!("validated Graphics target"),
                        };
                        let Some((state, image, source_image)) = self
                            .profile
                            .arena_mut()?
                            .bind_draw_target(graphics_slot, target_slot, source_slot)
                        else {
                            unreachable!("validated Graphics target")
                        };
                        let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
                        blit(
                            call,
                            &mut graphics,
                            draw::DrawSource::Image(source_image),
                            &arguments[1..],
                        )?;
                    }
                } else {
                    if call != LcduiCall::DrawRgb {
                        let source_id = self.objects[source].id;
                        if self.is_hd_image(source_id) {
                            let (region, transform, destination, anchor) = {
                                let Some(source_image) = self.profile_image(source_id) else {
                                    unreachable!("validated Graphics")
                                };
                                let img_blit =
                                    draw::image_blit(call, source_image, &arguments[1..])?;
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
                            if self.try_draw_screen_hd_blit(
                                source,
                                source_id,
                                &state_copy,
                                region,
                                transform,
                                destination,
                                anchor,
                            )? {
                                return Ok(None);
                            }
                            self.sync_hd_image_for_read(source_id)?;
                        }
                    }
                    let graphics_slot = match profile_handle(&self.objects[receiver].body) {
                        Some((TAG_GRAPHICS, slot)) => slot,
                        _ => unreachable!("validated Graphics"),
                    };
                    if call == LcduiCall::DrawRgb {
                        let profile = self
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let Some(graphics_profile) = profile.arena.graphics_mut(graphics_slot)
                        else {
                            unreachable!("validated Graphics")
                        };
                        let state = &mut graphics_profile.state;
                        let ui = profile
                            .ui
                            .as_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let renderer = profile.renderer_3d.as_deref_mut();
                        let ObjectBody::IntArray(data) = &self.objects[source].body else {
                            unreachable!("validated Graphics")
                        };
                        ui.draw_screen(renderer, state, |mut graphics| {
                            blit(
                                call,
                                &mut graphics,
                                draw::DrawSource::IntArray(data),
                                &arguments[1..],
                            )
                        })?;
                    } else {
                        let source_slot = match profile_handle(&self.objects[source].body) {
                            Some((TAG_IMAGE, slot)) => slot,
                            _ => unreachable!("validated Graphics"),
                        };
                        let profile = self
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let Some((state, source_image)) = profile
                            .arena
                            .bind_graphics_state_and_image(graphics_slot, source_slot)
                        else {
                            unreachable!("validated Graphics")
                        };
                        let id = self.objects[source].id.0;
                        let image =
                            draw::cached_image_blit(call, id, source_image, &arguments[1..])?;
                        let ui = profile
                            .ui
                            .as_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let renderer = profile.renderer_3d.as_deref_mut();
                        ui.draw_screen_blit(renderer, state, image)?;
                    }
                }
                Ok(None)
            }
            LcduiCall::CopyArea => self.copy_area(receiver, arguments),
            LcduiCall::FillRect
            | LcduiCall::FillRoundRect
            | LcduiCall::DrawRoundRect
            | LcduiCall::DrawLine
            | LcduiCall::DrawRect
            | LcduiCall::FillTriangle
            | LcduiCall::FillArc
            | LcduiCall::DrawArc => self.draw_shape(call, receiver, arguments),
            _ => unreachable!("static LCDUI calls handled above"),
        }
    }
}
