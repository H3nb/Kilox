// SPDX-License-Identifier: GPL-3.0-only
//! Synchronous LCDUI image bindings on the VM-owned heap.

use crate::execution::cldc::strings;
use crate::execution::vm::{
    class_reflection, distinct_objects_mut, gc, heap_object, object_index, ClassEnvironment,
    ClassId, ExecutionError, GraphicsTarget, IntMachine, ObjectBody, ObjectId, ObjectRecord,
    SessionServiceHandler, Value, ValueType,
};
use crate::graphics::{
    image::{ImageRegionCopyError, PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES},
    GraphicsError, GraphicsState, ImageAnchor, ImageTransform, Region, RgbLayout, StrokeStyle,
};
use crate::surface::{Point, SurfaceError, MAX_PIXELS};
use std::borrow::Cow;

mod draw;

use draw::blit;

// Graphics width is nonzero and bounded by MAX_PIXELS. Reserve its high bit
// for dotted strokes so previously encoded widths still describe solid state.

pub(in crate::execution) fn stroke_constant(
    owner: &[u8],
    name: &[u8],
    descriptor: &[u8],
) -> Option<i32> {
    match (owner, name, descriptor) {
        (b"javax/microedition/lcdui/Graphics", b"SOLID", b"I") => Some(StrokeStyle::Solid as i32),
        (b"javax/microedition/lcdui/Graphics", b"DOTTED", b"I") => Some(StrokeStyle::Dotted as i32),
        _ => None,
    }
}

pub(in crate::execution) fn is_lcdui_object_class(class: ClassId) -> bool {
    matches!(class, ClassId::Image | ClassId::Graphics | ClassId::Font)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum LcduiCall {
    Ui(super::ui::UiCall),
    Text(super::font::TextCall),
    StreamImage(super::image_stream::Call),
    CreateImage,
    CreateImageCopy,
    CreateNamedImage,
    CreateImageRegion,
    CreateEncodedImage,
    CreateRgbImage,
    GetGraphics,
    GetRgb,
    Width,
    Height,
    IsMutable,
    FillRect,
    FillRoundRect,
    DrawRoundRect,
    DrawLine,
    DrawRect,
    FillTriangle,
    FillArc,
    DrawArc,
    DrawImage,
    DrawRegion,
    CopyArea,
    DrawRgb,
    SetColor,
    SetRgbColor,
    SetGrayScale,
    GetGrayScale,
    SetStrokeStyle,
    GetStrokeStyle,
    GetColor,
    GetDisplayColor,
    GetRedComponent,
    GetGreenComponent,
    GetBlueComponent,
    GetTranslateX,
    GetTranslateY,
    GetClipX,
    GetClipY,
    GetClipWidth,
    GetClipHeight,
    ClipRect,
    Translate,
    SetClip,
}

impl LcduiCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
        is_static: bool,
    ) -> Option<Self> {
        match (owner, name, descriptor, is_static) {
            (
                b"javax/microedition/lcdui/Image",
                b"createImage",
                b"(II)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateImage),
            (
                b"javax/microedition/lcdui/Image",
                b"createImage",
                b"(Ljavax/microedition/lcdui/Image;)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateImageCopy),
            (
                b"javax/microedition/lcdui/Image",
                b"createImage",
                b"(Ljava/lang/String;)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateNamedImage),
            (
                b"javax/microedition/lcdui/Image",
                b"createImage",
                b"([BII)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateEncodedImage),
            (
                b"javax/microedition/lcdui/Image",
                b"createImage",
                b"(Ljavax/microedition/lcdui/Image;IIIII)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateImageRegion),
            (
                b"javax/microedition/lcdui/Image",
                b"createRGBImage",
                b"([IIIZ)Ljavax/microedition/lcdui/Image;",
                true,
            ) => Some(Self::CreateRgbImage),
            (
                b"javax/microedition/lcdui/Image",
                b"getGraphics",
                b"()Ljavax/microedition/lcdui/Graphics;",
                false,
            ) => Some(Self::GetGraphics),
            (b"javax/microedition/lcdui/Image", b"getRGB", b"([IIIIIII)V", false) => {
                Some(Self::GetRgb)
            }
            (b"javax/microedition/lcdui/Image", b"getWidth", b"()I", false) => Some(Self::Width),
            (b"javax/microedition/lcdui/Image", b"getHeight", b"()I", false) => Some(Self::Height),
            (b"javax/microedition/lcdui/Image", b"isMutable", b"()Z", false) => {
                Some(Self::IsMutable)
            }
            (b"javax/microedition/lcdui/Graphics", b"fillRect", b"(IIII)V", false) => {
                Some(Self::FillRect)
            }
            (b"javax/microedition/lcdui/Graphics", b"fillRoundRect", b"(IIIIII)V", false) => {
                Some(Self::FillRoundRect)
            }
            (b"javax/microedition/lcdui/Graphics", b"drawRoundRect", b"(IIIIII)V", false) => {
                Some(Self::DrawRoundRect)
            }
            (b"javax/microedition/lcdui/Graphics", b"drawLine", b"(IIII)V", false) => {
                Some(Self::DrawLine)
            }
            (b"javax/microedition/lcdui/Graphics", b"drawRect", b"(IIII)V", false) => {
                Some(Self::DrawRect)
            }
            (b"javax/microedition/lcdui/Graphics", b"fillTriangle", b"(IIIIII)V", false) => {
                Some(Self::FillTriangle)
            }
            (b"javax/microedition/lcdui/Graphics", b"fillArc", b"(IIIIII)V", false) => {
                Some(Self::FillArc)
            }
            (b"javax/microedition/lcdui/Graphics", b"drawArc", b"(IIIIII)V", false) => {
                Some(Self::DrawArc)
            }
            (
                b"javax/microedition/lcdui/Graphics",
                b"drawImage",
                b"(Ljavax/microedition/lcdui/Image;III)V",
                false,
            ) => Some(Self::DrawImage),
            (
                b"javax/microedition/lcdui/Graphics",
                b"drawRegion",
                b"(Ljavax/microedition/lcdui/Image;IIIIIIII)V",
                false,
            ) => Some(Self::DrawRegion),
            (b"javax/microedition/lcdui/Graphics", b"copyArea", b"(IIIIIII)V", false) => {
                Some(Self::CopyArea)
            }
            (b"javax/microedition/lcdui/Graphics", b"drawRGB", b"([IIIIIIIZ)V", false) => {
                Some(Self::DrawRgb)
            }
            (b"javax/microedition/lcdui/Graphics", b"setColor", b"(I)V", false) => {
                Some(Self::SetColor)
            }
            (b"javax/microedition/lcdui/Graphics", b"setColor", b"(III)V", false) => {
                Some(Self::SetRgbColor)
            }
            (b"javax/microedition/lcdui/Graphics", b"setGrayScale", b"(I)V", false) => {
                Some(Self::SetGrayScale)
            }
            (b"javax/microedition/lcdui/Graphics", b"getGrayScale", b"()I", false) => {
                Some(Self::GetGrayScale)
            }
            (b"javax/microedition/lcdui/Graphics", b"setStrokeStyle", b"(I)V", false) => {
                Some(Self::SetStrokeStyle)
            }
            (b"javax/microedition/lcdui/Graphics", b"getStrokeStyle", b"()I", false) => {
                Some(Self::GetStrokeStyle)
            }
            (b"javax/microedition/lcdui/Graphics", b"getColor", b"()I", false) => {
                Some(Self::GetColor)
            }
            (b"javax/microedition/lcdui/Graphics", b"getDisplayColor", b"(I)I", false) => {
                Some(Self::GetDisplayColor)
            }
            (b"javax/microedition/lcdui/Graphics", b"getRedComponent", b"()I", false) => {
                Some(Self::GetRedComponent)
            }
            (b"javax/microedition/lcdui/Graphics", b"getGreenComponent", b"()I", false) => {
                Some(Self::GetGreenComponent)
            }
            (b"javax/microedition/lcdui/Graphics", b"getBlueComponent", b"()I", false) => {
                Some(Self::GetBlueComponent)
            }
            (b"javax/microedition/lcdui/Graphics", b"getTranslateX", b"()I", false) => {
                Some(Self::GetTranslateX)
            }
            (b"javax/microedition/lcdui/Graphics", b"getTranslateY", b"()I", false) => {
                Some(Self::GetTranslateY)
            }
            (b"javax/microedition/lcdui/Graphics", b"getClipX", b"()I", false) => {
                Some(Self::GetClipX)
            }
            (b"javax/microedition/lcdui/Graphics", b"getClipY", b"()I", false) => {
                Some(Self::GetClipY)
            }
            (b"javax/microedition/lcdui/Graphics", b"getClipWidth", b"()I", false) => {
                Some(Self::GetClipWidth)
            }
            (b"javax/microedition/lcdui/Graphics", b"getClipHeight", b"()I", false) => {
                Some(Self::GetClipHeight)
            }
            (b"javax/microedition/lcdui/Graphics", b"clipRect", b"(IIII)V", false) => {
                Some(Self::ClipRect)
            }
            (b"javax/microedition/lcdui/Graphics", b"translate", b"(II)V", false) => {
                Some(Self::Translate)
            }
            (b"javax/microedition/lcdui/Graphics", b"setClip", b"(IIII)V", false) => {
                Some(Self::SetClip)
            }
            _ => super::font::TextCall::resolve(owner, name, descriptor, is_static).map(Self::Text),
        }
    }

    pub(in crate::execution) fn is_static(self) -> bool {
        if let Self::Text(call) = self {
            return call.is_static();
        }
        matches!(
            self,
            Self::StreamImage(_)
                | Self::CreateImage
                | Self::CreateImageCopy
                | Self::CreateNamedImage
                | Self::CreateImageRegion
                | Self::CreateEncodedImage
                | Self::CreateRgbImage
                | Self::Ui(super::ui::UiCall::GetDisplay)
        )
    }

    pub(in crate::execution) fn owner(self) -> ClassId {
        match self {
            Self::Ui(call) => call.owner(),
            Self::Text(call) => call.owner(),
            Self::StreamImage(_)
            | Self::CreateImage
            | Self::CreateImageCopy
            | Self::CreateNamedImage
            | Self::CreateImageRegion
            | Self::CreateEncodedImage
            | Self::CreateRgbImage
            | Self::GetGraphics
            | Self::GetRgb
            | Self::Width
            | Self::Height
            | Self::IsMutable => ClassId::Image,
            _ => ClassId::Graphics,
        }
    }

    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::Ui(call) => call.parameters(),
            Self::Text(call) => call.parameters(),
            Self::StreamImage(call) => call.parameters(),
            Self::CreateImage | Self::Translate => &[Int, Int],
            Self::CreateImageCopy => &[Reference(ClassId::Image)],
            Self::CreateNamedImage => &[Reference(ClassId::String)],
            Self::CreateImageRegion => &[Reference(ClassId::Image), Int, Int, Int, Int, Int],
            Self::CreateEncodedImage => &[Reference(ClassId::ByteArray), Int, Int],
            Self::CreateRgbImage => &[Reference(ClassId::IntArray), Int, Int, Int],
            Self::GetRgb => &[Reference(ClassId::IntArray), Int, Int, Int, Int, Int, Int],
            Self::FillRect | Self::DrawLine | Self::DrawRect | Self::SetClip | Self::ClipRect => {
                &[Int, Int, Int, Int]
            }
            Self::FillTriangle
            | Self::FillArc
            | Self::DrawArc
            | Self::FillRoundRect
            | Self::DrawRoundRect => &[Int, Int, Int, Int, Int, Int],
            Self::DrawImage => &[Reference(ClassId::Image), Int, Int, Int],
            Self::DrawRegion => &[
                Reference(ClassId::Image),
                Int,
                Int,
                Int,
                Int,
                Int,
                Int,
                Int,
                Int,
            ],
            Self::CopyArea => &[Int, Int, Int, Int, Int, Int, Int],
            Self::DrawRgb => &[
                Reference(ClassId::IntArray),
                Int,
                Int,
                Int,
                Int,
                Int,
                Int,
                Int,
            ],
            Self::SetColor | Self::SetGrayScale | Self::SetStrokeStyle | Self::GetDisplayColor => {
                &[Int]
            }
            Self::SetRgbColor => &[Int, Int, Int],
            _ => &[],
        }
    }

    pub(in crate::execution) fn parameters_in(
        self,
        environment: &ClassEnvironment,
    ) -> Vec<ValueType> {
        if let Self::Ui(call) = self {
            return call.parameters_in(environment);
        }
        self.parameters().to_vec()
    }

    pub(in crate::execution) fn result_in(
        self,
        environment: &ClassEnvironment,
    ) -> Option<ValueType> {
        if let Self::Ui(call) = self {
            return call.result_in(environment);
        }
        self.result()
    }

    pub(in crate::execution) fn result(self) -> Option<ValueType> {
        match self {
            Self::Ui(call) => call.result(),
            Self::Text(call) => call.result(),
            Self::StreamImage(call) => call.result(),
            Self::CreateImage
            | Self::CreateImageCopy
            | Self::CreateNamedImage
            | Self::CreateImageRegion
            | Self::CreateEncodedImage
            | Self::CreateRgbImage => Some(ValueType::Reference(ClassId::Image)),
            Self::GetGraphics => Some(ValueType::Reference(ClassId::Graphics)),
            Self::Width
            | Self::Height
            | Self::IsMutable
            | Self::GetColor
            | Self::GetDisplayColor
            | Self::GetGrayScale
            | Self::GetStrokeStyle
            | Self::GetRedComponent
            | Self::GetGreenComponent
            | Self::GetBlueComponent
            | Self::GetTranslateX
            | Self::GetTranslateY
            | Self::GetClipX
            | Self::GetClipY
            | Self::GetClipWidth
            | Self::GetClipHeight => Some(ValueType::Int),
            _ => None,
        }
    }
}

pub(in crate::execution) enum LcduiFault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<kilox_host::RenderError3d> for LcduiFault {
    fn from(error: kilox_host::RenderError3d) -> Self {
        ExecutionError::from(error).into()
    }
}
impl From<ExecutionError> for LcduiFault {
    fn from(value: ExecutionError) -> Self {
        Self::Host(value)
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified LCDUI integer argument")
    };
    value
}

fn encoded_image_source<'a>(
    arguments: &[Value],
    objects: &'a [ObjectRecord],
) -> Result<&'a [i8], LcduiFault> {
    if arguments[0] == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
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
    let invalid_range = || LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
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

fn encoded_image_dimensions(source: &[i8]) -> Result<(u32, u32), LcduiFault> {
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

fn named_image_resource<'a>(
    machine: &IntMachine,
    caller: ClassId,
    name: Value,
    services: Option<&'a dyn SessionServiceHandler>,
) -> Result<Cow<'a, [u8]>, LcduiFault> {
    if name == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    }
    let name = machine.string_value(name).map_err(|error| match error {
        strings::StringFault::Guest(class) => LcduiFault::Guest(class),
        strings::StringFault::Host(reason) => LcduiFault::Host(reason),
    })?;
    let path = class_reflection::resource_path(&machine.program.class_environment, caller, name)
        .ok_or(LcduiFault::Guest(ClassId::IoException))?;
    let services = services.ok_or(LcduiFault::Guest(ClassId::IoException))?;
    services
        .read_resource(&path, MAX_ENCODED_PNG_BYTES)
        .map_err(|_| LcduiFault::Guest(ClassId::IoException))?
        .ok_or(LcduiFault::Guest(ClassId::IoException))
}

fn named_image_decode_error(error: PngDecodeError) -> LcduiFault {
    match error {
        PngDecodeError::InvalidData | PngDecodeError::DecoderInvariant => {
            LcduiFault::Guest(ClassId::IoException)
        }
        PngDecodeError::LimitsExceeded => ExecutionError::ImageLimitExceeded.into(),
        PngDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
    }
}

fn named_image_dimensions(source: &[u8]) -> Result<(u32, u32), LcduiFault> {
    RasterImage::encoded_dimensions(source).map_err(named_image_decode_error)
}

pub(in crate::execution) fn named_image_allocation(
    machine: &IntMachine,
    caller: ClassId,
    arguments: &[Value],
    services: Option<&dyn SessionServiceHandler>,
) -> gc::AllocationNeed {
    let dimensions = named_image_resource(machine, caller, arguments[0], services)
        .and_then(|source| named_image_dimensions(&source));
    match dimensions {
        Ok((width, height)) => gc::AllocationNeed::Image(width as usize * height as usize * 4),
        Err(_) => gc::AllocationNeed::Object,
    }
}

struct RegionImageRequest {
    source_index: usize,
    region: Region,
    transform: ImageTransform,
    width: u32,
    height: u32,
}

fn region_image_request(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> Result<RegionImageRequest, LcduiFault> {
    if arguments[0] == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    }
    let Value::Object(source_id) = arguments[0] else {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    };
    let source_index =
        object_index(objects, source_id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let source_object = &objects[source_index];
    if source_object.class != ClassId::Image || !source_object.construction_complete {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    let ObjectBody::Image(source) = &source_object.body else {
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

pub(in crate::execution) fn copy_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let Some(Value::Object(id)) = arguments.first().copied() else {
        return gc::AllocationNeed::Object;
    };
    let Some(object) = heap_object(objects, id) else {
        return gc::AllocationNeed::Object;
    };
    let ObjectBody::Image(source) = &object.body else {
        return gc::AllocationNeed::Object;
    };
    if !source.is_mutable() {
        return gc::AllocationNeed::Object;
    }
    let (width, height) = source.surface().dimensions();
    gc::AllocationNeed::Image(width as usize * height as usize * 4)
}

pub(in crate::execution) fn region_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    match region_image_request(arguments, objects) {
        Ok(request) => {
            gc::AllocationNeed::Image(request.width as usize * request.height as usize * 4)
        }
        Err(_) => gc::AllocationNeed::Object,
    }
}

// Called before operands leave the stack, so the byte array remains a GC root.
// Only the fixed IHDR is copied; decoding/allocation belongs to the native call.
pub(in crate::execution) fn encoded_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let dimensions = encoded_image_source(arguments, objects).and_then(encoded_image_dimensions);
    match dimensions {
        Ok((width, height)) => gc::AllocationNeed::Image(width as usize * height as usize * 4),
        Err(_) => gc::AllocationNeed::Object,
    }
}

pub(super) fn png_error(error: PngDecodeError) -> LcduiFault {
    match error {
        PngDecodeError::InvalidData => LcduiFault::Guest(ClassId::IllegalArgumentException),
        PngDecodeError::LimitsExceeded => ExecutionError::ImageLimitExceeded.into(),
        PngDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        PngDecodeError::DecoderInvariant => ExecutionError::UnsupportedClassOperation.into(),
    }
}

fn region(arguments: &[Value]) -> Region {
    Region {
        x: int(arguments[0]),
        y: int(arguments[1]),
        width: int(arguments[2]),
        height: int(arguments[3]),
    }
}

fn surface_error(error: SurfaceError) -> LcduiFault {
    match error {
        SurfaceError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

pub(in crate::execution) fn graphics_error(error: GraphicsError) -> LcduiFault {
    match error {
        GraphicsError::InvalidRegion
        | GraphicsError::InvalidScanlength
        | GraphicsError::InvalidAnchor
        | GraphicsError::InvalidTransform => LcduiFault::Guest(ClassId::IllegalArgumentException),
        GraphicsError::ArrayBounds => LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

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
    ) -> Result<usize, LcduiFault> {
        if value == Value::Null {
            return Err(LcduiFault::Guest(ClassId::NullPointerException));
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

    pub(in crate::execution) fn reserve_lcdui_object(&mut self) -> Result<(), LcduiFault> {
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
    ) -> Result<(), LcduiFault> {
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

    pub(super) fn snapshot_image_for_display(
        &mut self,
        source: Option<ObjectId>,
    ) -> Result<Option<ObjectId>, LcduiFault> {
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
    ) -> Result<Option<Value>, LcduiFault> {
        self.call_lcdui_with_services(call, arguments, context_id, ClassId::Object, None)
    }

    pub(in crate::execution) fn call_lcdui_with_services(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
        caller: ClassId,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, LcduiFault> {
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
                        LcduiFault::Guest(ClassId::IllegalArgumentException)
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
                return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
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
                    return Err(LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException));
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
                    return Err(LcduiFault::Guest(ClassId::IllegalStateException));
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
                        .map_err(|_| LcduiFault::Guest(ClassId::IllegalArgumentException))?,
                    LcduiCall::SetGrayScale => state
                        .set_gray_scale(int(arguments[1]))
                        .map_err(|_| LcduiFault::Guest(ClassId::IllegalArgumentException))?,
                    LcduiCall::SetStrokeStyle => {
                        let style = match int(arguments[1]) {
                            0 => StrokeStyle::Solid,
                            1 => StrokeStyle::Dotted,
                            _ => return Err(LcduiFault::Guest(ClassId::IllegalArgumentException)),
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
                            return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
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
                        return Err(LcduiFault::Guest(ClassId::IllegalStateException))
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
                super::screen_raster::raster_shape(&mut graphics, shape, None)?;
                Ok(None)
            }
            _ => unreachable!("static LCDUI calls handled above"),
        }
    }
}
