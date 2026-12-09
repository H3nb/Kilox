// SPDX-License-Identifier: GPL-3.0-only
use super::call::LcduiCall;
use super::draw;
use super::draw::blit;
use super::image::{
    encoded_image_dimensions, encoded_image_source, graphics_error, int, named_image_decode_error,
    named_image_dimensions, named_image_resource, png_error, region, region_image_request,
    surface_error,
};
use crate::execution::vm::{
    distinct_objects_mut, heap_object, object_index, ClassId, ExecutionError, GraphicsTarget,
    IntMachine, NativeFault, ObjectBody, ObjectId, ObjectRecord, SessionServiceHandler, Value,
};
use crate::graphics::{
    image::{ImageRegionCopyError, RasterImage},
    GraphicsState, ImageAnchor, RgbLayout, StrokeStyle,
};
use crate::surface::{Point, MAX_PIXELS};

impl IntMachine {
    /// Borrows the canonical logical image; presentation resources are not part of it.
    pub fn image(&self, id: ObjectId) -> Option<&RasterImage> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::Image(image) => Some(image),
            _ => None,
        }
    }

    /// Returns the image identity retained by this image-target Graphics object.
    pub fn graphics_target(&self, id: ObjectId) -> Option<ObjectId> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::Graphics {
                target: GraphicsTarget::Image(id),
                ..
            } => Some(*id),
            _ => None,
        }
    }

    /// Inspects retained drawing state without allowing host mutation of the heap.
    pub fn graphics_state(&self, id: ObjectId) -> Option<&GraphicsState> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::Graphics { state, .. } => Some(state),
            _ => None,
        }
    }

    pub(in crate::execution) fn lcdui_index(
        &self,
        value: Value,
        class: ClassId,
    ) -> Result<usize, NativeFault> {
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

    pub(in crate::execution) fn reserve_lcdui_object(&mut self) -> Result<(), NativeFault> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.available_object_id()?;
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        Ok(())
    }

    pub(in crate::execution) fn commit_lcdui_object(
        &mut self,
        class: ClassId,
        body: ObjectBody,
    ) -> Value {
        let id = self
            .available_object_id()
            .expect("reserved object identity");
        self.push_non_user_object(ObjectRecord {
            id,
            class,
            construction_complete: true,
            throwable_trace: None,
            body,
        });
        Value::Object(id)
    }

    pub(in crate::execution) fn check_image_budget(
        &self,
        width: i32,
        height: i32,
    ) -> Result<(), NativeFault> {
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

    pub(in crate::execution::midp_ui) fn snapshot_image_for_display(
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
            .expect("live image")
            .immutable_copy()
            .map_err(surface_error)?;
        let Value::Object(id) =
            self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(snapshot))
        else {
            unreachable!("image object");
        };
        Ok(Some(id))
    }

    pub(in crate::execution) fn call_lcdui(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, NativeFault> {
        self.call_lcdui_with_services(call, arguments, context_id, ClassId::Object, None)
    }

    pub(in crate::execution) fn call_lcdui_with_services(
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
            return Ok(Some(
                self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)),
            ));
        }
        if call == LcduiCall::CreateNamedImage {
            let encoded = named_image_resource(self, caller, arguments[0], services)?;
            let (width, height) = named_image_dimensions(&encoded)?;
            self.check_image_budget(width as i32, height as i32)?;
            self.reserve_lcdui_object()?;
            let image = RasterImage::from_encoded(&encoded).map_err(named_image_decode_error)?;
            return Ok(Some(
                self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)),
            ));
        }
        if call == LcduiCall::CreateImageCopy {
            let source_index = self.lcdui_index(arguments[0], ClassId::Image)?;
            let source_id = self.objects[source_index].id;
            self.sync_hd_image_for_read(source_id)?;
            let ObjectBody::Image(source) = &self.objects[source_index].body else {
                unreachable!("validated image copy source")
            };
            if !source.is_mutable() {
                return Ok(Some(arguments[0]));
            }
            let (width, height) = source.surface().dimensions();
            self.check_image_budget(width as i32, height as i32)?;
            self.reserve_lcdui_object()?;
            let ObjectBody::Image(source) = &self.objects[source_index].body else {
                unreachable!("validated image copy source")
            };
            let image = source.immutable_copy().map_err(surface_error)?;
            return Ok(Some(
                self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)),
            ));
        }
        if call == LcduiCall::CreateImageRegion {
            let request = region_image_request(arguments, &self.objects)?;
            let source_id = self.objects[request.source_index].id;
            self.sync_hd_image_for_read(source_id)?;
            self.check_image_budget(request.width as i32, request.height as i32)?;
            self.reserve_lcdui_object()?;
            let ObjectBody::Image(source) = &self.objects[request.source_index].body else {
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
            return Ok(Some(
                self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)),
            ));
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
            return Ok(Some(
                self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)),
            ));
        }
        let receiver = self.lcdui_index(arguments[0], call.owner())?;
        if call.owner() == ClassId::Graphics {
            self.validate_screen_graphics(receiver, context_id)?;
        }
        if call == LcduiCall::GetDisplayColor {
            let _ = receiver;
            return Ok(Some(Value::Int(int(arguments[1]) & 0x00ff_ffff)));
        }
        match call {
            LcduiCall::GetGraphics => {
                let ObjectBody::Image(image) = &self.objects[receiver].body else {
                    unreachable!("validated image")
                };
                if !image.is_mutable() {
                    return Err(NativeFault::Guest(ClassId::IllegalStateException));
                }
                self.reserve_lcdui_object()?;
                let ObjectBody::Image(image) = &self.objects[receiver].body else {
                    unreachable!("validated image")
                };
                let state = GraphicsState::new(image.surface());
                Ok(Some(self.commit_lcdui_object(
                    ClassId::Graphics,
                    ObjectBody::Graphics {
                        target: GraphicsTarget::Image(self.objects[receiver].id),
                        state,
                        font: None,
                    },
                )))
            }
            LcduiCall::Width | LcduiCall::Height | LcduiCall::IsMutable => {
                let ObjectBody::Image(image) = &self.objects[receiver].body else {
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
                let (image, array) = distinct_objects_mut(&mut self.objects, receiver, output);
                let (ObjectBody::Image(image), ObjectBody::IntArray(data)) =
                    (&image.body, &mut array.body)
                else {
                    unreachable!("validated image readback bodies")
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
                let ObjectBody::Graphics { state, .. } = &self.objects[receiver].body else {
                    unreachable!("validated Graphics")
                };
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
                let ObjectBody::Graphics { state, .. } = &mut self.objects[receiver].body else {
                    unreachable!("validated Graphics")
                };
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
                    ClassId::Image
                };
                let source = self.lcdui_index(arguments[1], source_class)?;
                let ObjectBody::Graphics { target, .. } = &self.objects[receiver].body else {
                    unreachable!("validated Graphics");
                };
                let target = match target {
                    GraphicsTarget::Image(id) => {
                        let id = *id;
                        Some((id, self.lcdui_index(Value::Object(id), ClassId::Image)?))
                    }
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
                        let snapshot = match &self.objects[source].body {
                            ObjectBody::Image(img) => {
                                img.immutable_copy().map_err(surface_error)?
                            }
                            _ => unreachable!("validated image source"),
                        };
                        let (graphics, image) =
                            distinct_objects_mut(&mut self.objects, receiver, source);
                        let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                            (&mut graphics.body, &mut image.body)
                        else {
                            unreachable!("validated Graphics target");
                        };
                        let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
                        blit(
                            call,
                            &mut graphics,
                            &ObjectBody::Image(snapshot),
                            &arguments[1..],
                        )?;
                        return Ok(None);
                    }
                    if call != LcduiCall::DrawRgb {
                        let source_id = self.objects[source].id;
                        let (region, transform, destination, anchor) = {
                            let img_blit = draw::image_blit(
                                call,
                                &self.objects[source].body,
                                &arguments[1..],
                            )?;
                            (
                                img_blit.region,
                                img_blit.transform,
                                img_blit.destination,
                                img_blit.anchor,
                            )
                        };
                        let state_copy = match &self.objects[receiver].body {
                            ObjectBody::Graphics { state, .. } => state.clone(),
                            _ => unreachable!("validated Graphics"),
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
                    self.sync_hd_image_for_cpu_write(target_id)?;
                    let [graphics, image, source] = self
                        .objects
                        .get_disjoint_mut([receiver, target, source])
                        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                    let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                        (&mut graphics.body, &mut image.body)
                    else {
                        unreachable!("validated Graphics target");
                    };
                    let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
                    blit(call, &mut graphics, &source.body, &arguments[1..])?;
                } else {
                    if call != LcduiCall::DrawRgb {
                        let source_id = self.objects[source].id;
                        if self.is_hd_image(source_id) {
                            let (region, transform, destination, anchor) = {
                                let img_blit = draw::image_blit(
                                    call,
                                    &self.objects[source].body,
                                    &arguments[1..],
                                )?;
                                (
                                    img_blit.region,
                                    img_blit.transform,
                                    img_blit.destination,
                                    img_blit.anchor,
                                )
                            };
                            let state_copy = match &self.objects[receiver].body {
                                ObjectBody::Graphics { state, .. } => state.clone(),
                                _ => unreachable!("validated Graphics"),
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
                    let [graphics, source] = self
                        .objects
                        .get_disjoint_mut([receiver, source])
                        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                    let ObjectBody::Graphics { state, .. } = &mut graphics.body else {
                        unreachable!("validated Graphics");
                    };
                    let ui = self.ui.as_mut().ok_or(ExecutionError::InvalidHeapState)?;
                    let renderer = self.renderer_3d.as_deref_mut();
                    if call == LcduiCall::DrawRgb {
                        ui.draw_screen(renderer, state, |mut graphics| {
                            blit(call, &mut graphics, &source.body, &arguments[1..])
                        })?;
                    } else {
                        let image = draw::image_blit(call, &source.body, &arguments[1..])?;
                        ui.draw_screen_blit(renderer, state, image)?;
                    }
                }
                Ok(None)
            }
            LcduiCall::CopyArea => {
                let ObjectBody::Graphics { target, .. } = &self.objects[receiver].body else {
                    unreachable!("validated Graphics");
                };
                let (target_id, target) = match target {
                    GraphicsTarget::Image(id) => {
                        let id = *id;
                        (id, self.lcdui_index(Value::Object(id), ClassId::Image)?)
                    }
                    GraphicsTarget::Screen { .. } => {
                        return Err(NativeFault::Guest(ClassId::IllegalStateException))
                    }
                };
                let anchor = ImageAnchor::try_from(int(arguments[7])).map_err(graphics_error)?;
                self.sync_hd_image_for_cpu_write(target_id)?;
                let (graphics, image) = distinct_objects_mut(&mut self.objects, receiver, target);
                let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                    (&mut graphics.body, &mut image.body)
                else {
                    unreachable!("validated Graphics target");
                };
                image
                    .bind_graphics(state)
                    .map_err(graphics_error)?
                    .copy_image_area(
                        region(&arguments[1..]),
                        Point {
                            x: int(arguments[5]),
                            y: int(arguments[6]),
                        },
                        anchor,
                    )
                    .map_err(graphics_error)?;
                Ok(None)
            }
            LcduiCall::FillRect
            | LcduiCall::FillRoundRect
            | LcduiCall::DrawRoundRect
            | LcduiCall::DrawLine
            | LcduiCall::DrawRect
            | LcduiCall::FillTriangle
            | LcduiCall::FillArc
            | LcduiCall::DrawArc => {
                let shape = draw::shape(call, &arguments[1..])?;
                let ObjectBody::Graphics { target, .. } = &self.objects[receiver].body else {
                    unreachable!("validated Graphics")
                };
                if matches!(target, GraphicsTarget::Screen { .. }) {
                    let ObjectBody::Graphics { state, .. } = &mut self.objects[receiver].body
                    else {
                        unreachable!("Graphics")
                    };
                    self.ui
                        .as_mut()
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .draw_screen_shape(self.renderer_3d.as_deref_mut(), state, shape, None)?;
                    return Ok(None);
                }
                let GraphicsTarget::Image(target_id) = *target else {
                    unreachable!("image target")
                };
                let target = self.lcdui_index(Value::Object(target_id), ClassId::Image)?;
                let state_copy = match &self.objects[receiver].body {
                    ObjectBody::Graphics { state, .. } => state.clone(),
                    _ => unreachable!("validated Graphics"),
                };
                if self.try_draw_image_shape_hd(target, target_id, &state_copy, shape, None)? {
                    return Ok(None);
                }
                self.sync_hd_image_for_cpu_write(target_id)?;
                let (graphics, image) = distinct_objects_mut(&mut self.objects, receiver, target);
                let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                    (&mut graphics.body, &mut image.body)
                else {
                    unreachable!("validated Graphics target")
                };
                let mut graphics = image
                    .bind_graphics(state)
                    .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                super::super::screen_raster::raster_shape(&mut graphics, shape, None)?;
                Ok(None)
            }
            _ => unreachable!("static LCDUI calls handled above"),
        }
    }
}
