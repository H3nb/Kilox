// SPDX-License-Identifier: GPL-3.0-only
use crate::graphics::{
    image::{PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES},
    GraphicsError, GraphicsState, ImageAnchor, ImageTransform, Region,
};
use crate::profile::vm::NativeFault;
use crate::profile::vm::{
    class_reflection, gc, heap_object, object_index, ClassId, ExecutionError, IntMachine,
    MidpObjectArena, ObjectBody, ObjectId, ObjectRecord, SessionServiceHandler, Value,
};
use crate::surface::SurfaceError;
use kilox_vm::execution::cldc::strings;
use std::borrow::Cow;

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(super) fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified LCDUI integer argument")
    };
    value
}

pub(crate) fn encoded_image_source<'a>(
    arguments: &[Value],
    objects: &'a [ObjectRecord],
) -> Result<&'a [i8], NativeFault> {
    if arguments[0] == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let Value::Object(id) = arguments[0] else {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    };
    let object = heap_object(objects, id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let ObjectBody::ByteArray(data) = &object.body else {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    };
    if object.class != ClassId::ByteArray || !object.construction_complete {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    let invalid_range = || NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
    let offset = usize::try_from(int(arguments[1])).map_err(|_| invalid_range())?;
    let length = usize::try_from(int(arguments[2]))
        .ok()
        .filter(|length| *length > 0)
        .ok_or_else(invalid_range)?;
    let end = offset.checked_add(length).ok_or_else(invalid_range)?;
    let source = data.get(offset..end).ok_or_else(invalid_range)?;
    if source.len() > MAX_ENCODED_PNG_BYTES {
        return Err(ExecutionError::ImageLimitExceeded.into());
    }
    Ok(source)
}

pub(crate) fn encoded_image_dimensions(source: &[i8]) -> Result<(u32, u32), NativeFault> {
    if source.len() > MAX_ENCODED_PNG_BYTES {
        return Err(png_error(PngDecodeError::LimitsExceeded));
    }
    // Fast-path PNG & GIF without copying the full buffer; JPEG headers may follow APP/DQT markers.
    if source.len() >= 8
        && source[..8]
            .iter()
            .map(|&b| b as u8)
            .eq(*b"\x89PNG\r\n\x1a\n")
    {
        let slice = source
            .get(..33)
            .ok_or_else(|| png_error(PngDecodeError::InvalidData))?;
        let mut header = [0u8; 33];
        for (byte, value) in header.iter_mut().zip(slice) {
            *byte = *value as u8;
        }
        return RasterImage::png_dimensions(&header).map_err(png_error);
    }
    let mut encoded = Vec::new();
    encoded
        .try_reserve_exact(source.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    encoded.extend(source.iter().map(|&byte| byte as u8));
    RasterImage::encoded_dimensions(&encoded).map_err(png_error)
}

fn named_image_path(
    machine: &IntMachine,
    caller: ClassId,
    name: Value,
) -> Result<String, NativeFault> {
    if name == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let name = machine.string_value(name).map_err(|error| match error {
        strings::StringFault::Guest(class) => NativeFault::Guest(class),
        strings::StringFault::Host(reason) => NativeFault::Host(reason),
    })?;
    class_reflection::resource_path(&machine.program.class_environment, caller, name)
        .ok_or(NativeFault::Guest(ClassId::IoException))
}

pub(super) fn named_image_resource<'a>(
    machine: &IntMachine,
    caller: ClassId,
    name: Value,
    services: Option<&'a dyn SessionServiceHandler>,
) -> Result<Cow<'a, [u8]>, NativeFault> {
    let path = named_image_path(machine, caller, name)?;
    let services = services.ok_or(NativeFault::Guest(ClassId::IoException))?;
    services
        .read_resource(&path, MAX_ENCODED_PNG_BYTES)
        .map_err(|_| NativeFault::Guest(ClassId::IoException))?
        .ok_or(NativeFault::Guest(ClassId::IoException))
}

pub(super) fn named_image_decode_error(error: PngDecodeError) -> NativeFault {
    match error {
        PngDecodeError::InvalidData | PngDecodeError::DecoderInvariant => {
            NativeFault::Guest(ClassId::IoException)
        }
        PngDecodeError::LimitsExceeded => ExecutionError::ImageLimitExceeded.into(),
        PngDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
    }
}

pub(super) fn named_image_dimensions(source: &[u8]) -> Result<(u32, u32), NativeFault> {
    RasterImage::encoded_dimensions(source).map_err(named_image_decode_error)
}

pub(crate) fn named_image_allocation(
    machine: &IntMachine,
    caller: ClassId,
    arguments: &[Value],
    services: Option<&dyn SessionServiceHandler>,
) -> gc::AllocationNeed {
    let mut need = gc::AllocationNeed::Object;
    if let (Some(services), Ok(path)) = (services, named_image_path(machine, caller, arguments[0]))
    {
        services.preflight_resource(path, MAX_ENCODED_PNG_BYTES, &mut |bytes| {
            if let Ok((width, height)) = named_image_dimensions(bytes) {
                need = gc::AllocationNeed::Image(width as usize * height as usize * 4);
            }
        });
    }
    need
}

pub(super) struct RegionImageRequest {
    pub(super) source_index: usize,
    pub(super) region: Region,
    pub(super) transform: ImageTransform,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) fn region_image_request(
    arguments: &[Value],
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    class: ClassId,
) -> Result<RegionImageRequest, NativeFault> {
    if arguments[0] == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let Value::Object(source_id) = arguments[0] else {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    };
    let source_index =
        object_index(objects, source_id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let source_object = &objects[source_index];
    if source_object.class != class || !source_object.construction_complete {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    let (_tag, image_slot) = crate::profile::vm::profile_handle(&source_object.body)
        .filter(|(tag, _)| *tag == crate::profile::vm::TAG_IMAGE)
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let Some(source) = arena.image(image_slot) else {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    };
    let region = Region {
        x: int(arguments[1]),
        y: int(arguments[2]),
        width: int(arguments[3]),
        height: int(arguments[4]),
    };
    let transform = ImageTransform::try_from(int(arguments[5])).map_err(graphics_error)?;
    let (width, height) = source
        .region_dimensions(region, transform)
        .map_err(graphics_error)?;
    Ok(RegionImageRequest {
        source_index,
        region,
        transform,
        width,
        height,
    })
}

/// The immutable CPU pixels are authoritative for getRGB, snapshots and hosts
/// that decline a mirror. Only the presentation copy retains subpixel detail.
pub(super) fn commit_image_copy(
    machine: &mut IntMachine,
    image: RasterImage,
    source_id: ObjectId,
    region: Region,
    transform: ImageTransform,
) -> Result<Value, NativeFault> {
    use super::super::screen_raster::offscreen_hd::transparent_layer;
    use kilox_host::{DrawCommand2d, Point, Renderer3d};

    if !machine.is_hd_image(source_id) {
        return Ok(machine.commit_lcdui_image(image)?);
    }
    let size = image.surface().dimensions();
    let state = GraphicsState::new(image.surface());
    let src = machine
        .profile_image(source_id)
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let cmd = state
        .region_command(
            src.surface(),
            region,
            transform,
            Point { x: 0, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .map_err(graphics_error)?;
    let Some(DrawCommand2d::BlitSurface {
        source,
        transform,
        top_left,
        clip,
        ..
    }) = cmd
    else {
        return Ok(machine.commit_lcdui_image(image)?);
    };
    let committed = machine.commit_lcdui_image(image)?;
    let (Value::Object(dst), Some(profile)) = (committed, machine.profile.midp_mut()) else {
        return Ok(committed);
    };
    let screen = profile
        .renderer_3d
        .as_deref_mut()
        .and_then(Renderer3d::resident_screen)
        .filter(|screen| screen.supports_2d_commands());
    if let (Some(screen), Some(ui)) = (screen, profile.ui.as_mut()) {
        let Ok(blank) = transparent_layer(&mut ui.raster.offscreen_layer, size) else {
            return Ok(committed);
        };
        if screen
            .blit_offscreen_to_offscreen(
                dst.0,
                blank,
                source_id.0,
                source,
                transform,
                top_left,
                clip,
            )
            .map_err(ExecutionError::from)?
        {
            ui.raster.hd_images.insert(dst);
        }
    }
    Ok(committed)
}

pub(crate) fn copy_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
) -> gc::AllocationNeed {
    let Some(Value::Object(id)) = arguments.first().copied() else {
        return gc::AllocationNeed::Object;
    };
    let Some(object) = heap_object(objects, id) else {
        return gc::AllocationNeed::Object;
    };
    let Some((tag, image_slot)) = crate::profile::vm::profile_handle(&object.body) else {
        return gc::AllocationNeed::Object;
    };
    if tag != crate::profile::vm::TAG_IMAGE {
        return gc::AllocationNeed::Object;
    }
    let Some(source) = arena.image(image_slot) else {
        return gc::AllocationNeed::Object;
    };
    if !source.is_mutable() {
        return gc::AllocationNeed::Object;
    }
    let (width, height) = source.surface().dimensions();
    gc::AllocationNeed::Image(width as usize * height as usize * 4)
}

pub(crate) fn region_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    class: ClassId,
) -> gc::AllocationNeed {
    match region_image_request(arguments, objects, arena, class) {
        Ok(request) => {
            gc::AllocationNeed::Image(request.width as usize * request.height as usize * 4)
        }
        Err(_) => gc::AllocationNeed::Object,
    }
}

// Called before operands leave the stack, so the byte array remains a GC root.
// Only the fixed IHDR is copied; decoding/allocation belongs to the native call.
pub(crate) fn encoded_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let dimensions = encoded_image_source(arguments, objects).and_then(encoded_image_dimensions);
    match dimensions {
        Ok((width, height)) => gc::AllocationNeed::Image(width as usize * height as usize * 4),
        Err(_) => gc::AllocationNeed::Object,
    }
}

pub(crate) fn png_error(error: PngDecodeError) -> NativeFault {
    match error {
        PngDecodeError::InvalidData => NativeFault::Guest(ClassId::IllegalArgumentException),
        PngDecodeError::LimitsExceeded => ExecutionError::ImageLimitExceeded.into(),
        PngDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        PngDecodeError::DecoderInvariant => ExecutionError::UnsupportedClassOperation.into(),
    }
}

pub(super) fn region(arguments: &[Value]) -> Region {
    Region {
        x: int(arguments[0]),
        y: int(arguments[1]),
        width: int(arguments[2]),
        height: int(arguments[3]),
    }
}

pub(super) fn surface_error(error: SurfaceError) -> NativeFault {
    match error {
        SurfaceError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

pub(crate) fn graphics_error(error: GraphicsError) -> NativeFault {
    match error {
        GraphicsError::InvalidRegion
        | GraphicsError::InvalidScanlength
        | GraphicsError::InvalidAnchor
        | GraphicsError::InvalidTransform => NativeFault::Guest(ClassId::IllegalArgumentException),
        GraphicsError::ArrayBounds => NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}
