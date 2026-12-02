// SPDX-License-Identifier: GPL-3.0-only
//! Synchronous LCDUI image bindings on the VM-owned heap.

#[cfg(feature = "legacy-checkpoint")]
use super::HeapDecodeBudget;
#[cfg(all(test, feature = "legacy-checkpoint"))]
use super::LARGE_MIDLET_HEAP_OBJECT_RECORDS;
use super::{
    heap_object, object_index, ClassEnvironment, ClassId, ExecutionError, GraphicsTarget,
    IntMachine, ObjectBody, ObjectId, ObjectRecord, Value, ValueType,
};
use crate::graphics::{
    image::{ImageRegionCopyError, PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES},
    Graphics, GraphicsError, GraphicsState, ImageAnchor, ImageTransform, Region, RgbLayout,
    StrokeStyle,
};
use crate::surface::{Point, SurfaceError, MAX_PIXELS};
use std::borrow::Cow;

// Graphics width is nonzero and bounded by MAX_PIXELS. Reserve its high bit
// for dotted strokes so previously encoded widths still describe solid state.
const DOTTED_STROKE_FLAG: u32 = 1 << 31;

pub(super) fn stroke_constant(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<i32> {
    match (owner, name, descriptor) {
        (b"javax/microedition/lcdui/Graphics", b"SOLID", b"I") => Some(StrokeStyle::Solid as i32),
        (b"javax/microedition/lcdui/Graphics", b"DOTTED", b"I") => Some(StrokeStyle::Dotted as i32),
        _ => None,
    }
}

pub(super) fn is_lcdui_object_class(class: ClassId) -> bool {
    matches!(class, ClassId::Image | ClassId::Graphics | ClassId::Font)
}

pub(super) fn is_lcdui_class(class: ClassId) -> bool {
    is_lcdui_object_class(class)
        || matches!(
            class,
            ClassId::IllegalArgumentException | ClassId::IllegalStateException
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LcduiCall {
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
    pub(super) fn resolve(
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

    pub(super) fn is_static(self) -> bool {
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

    pub(super) fn owner(self) -> ClassId {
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

    pub(super) fn parameters(self) -> &'static [ValueType] {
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

    pub(super) fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        if let Self::Ui(call) = self {
            return call.parameters_in(environment);
        }
        self.parameters().to_vec()
    }

    pub(super) fn result_in(self, environment: &ClassEnvironment) -> Option<ValueType> {
        if let Self::Ui(call) = self {
            return call.result_in(environment);
        }
        self.result()
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        if let Self::StreamImage(call) = self {
            return call.can_throw(class);
        }
        if let Self::Text(call) = self {
            return call.can_throw(class);
        }
        if let Self::Ui(call) = self {
            return class == ClassId::NullPointerException
                || matches!(
                    call,
                    super::ui::UiCall::SetCurrent
                        | super::ui::UiCall::SetAlert
                        | super::ui::UiCall::Vibrate
                        | super::ui::UiCall::FlashBacklight
                        | super::ui::UiCall::GetGameAction
                        | super::ui::UiCall::GetKeyCode
                        | super::ui::UiCall::GetKeyName
                ) && class == ClassId::IllegalArgumentException;
        }
        match class {
            ClassId::NullPointerException => {
                !self.is_static()
                    || matches!(
                        self,
                        Self::CreateImageCopy
                            | Self::CreateImageRegion
                            | Self::CreateNamedImage
                            | Self::CreateEncodedImage
                            | Self::CreateRgbImage
                    )
            }
            ClassId::IllegalArgumentException => matches!(
                self,
                Self::CreateImage
                    | Self::CreateImageRegion
                    | Self::CreateEncodedImage
                    | Self::CreateRgbImage
                    | Self::GetRgb
                    | Self::SetRgbColor
                    | Self::SetGrayScale
                    | Self::SetStrokeStyle
                    | Self::DrawImage
                    | Self::DrawRegion
                    | Self::CopyArea
            ),
            ClassId::IoException => self == Self::CreateNamedImage,
            ClassId::ArrayIndexOutOfBoundsException => {
                matches!(
                    self,
                    Self::CreateEncodedImage | Self::CreateRgbImage | Self::GetRgb | Self::DrawRgb
                )
            }
            ClassId::IllegalStateException => matches!(self, Self::GetGraphics | Self::CopyArea),
            _ => false,
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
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

pub(super) enum LcduiFault {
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
    services: Option<&'a dyn super::SessionServiceHandler>,
) -> Result<Cow<'a, [u8]>, LcduiFault> {
    if name == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    }
    let name = machine.string_value(name).map_err(|error| match error {
        super::strings::StringFault::Guest(class) => LcduiFault::Guest(class),
        super::strings::StringFault::Host(reason) => LcduiFault::Host(reason),
    })?;
    let path =
        super::class_reflection::resource_path(&machine.program.class_environment, caller, name)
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

pub(super) fn named_image_allocation(
    machine: &IntMachine,
    caller: ClassId,
    arguments: &[Value],
    services: Option<&dyn super::SessionServiceHandler>,
) -> super::gc::AllocationNeed {
    let dimensions = named_image_resource(machine, caller, arguments[0], services)
        .and_then(|source| named_image_dimensions(&source));
    match dimensions {
        Ok((width, height)) => {
            super::gc::AllocationNeed::Image(width as usize * height as usize * 4)
        }
        Err(_) => super::gc::AllocationNeed::Object,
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

pub(super) fn copy_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> super::gc::AllocationNeed {
    let Some(Value::Object(id)) = arguments.first().copied() else {
        return super::gc::AllocationNeed::Object;
    };
    let Some(object) = heap_object(objects, id) else {
        return super::gc::AllocationNeed::Object;
    };
    let ObjectBody::Image(source) = &object.body else {
        return super::gc::AllocationNeed::Object;
    };
    if !source.is_mutable() {
        return super::gc::AllocationNeed::Object;
    }
    let (width, height) = source.surface().dimensions();
    super::gc::AllocationNeed::Image(width as usize * height as usize * 4)
}

pub(super) fn region_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> super::gc::AllocationNeed {
    match region_image_request(arguments, objects) {
        Ok(request) => {
            super::gc::AllocationNeed::Image(request.width as usize * request.height as usize * 4)
        }
        Err(_) => super::gc::AllocationNeed::Object,
    }
}

// Called before operands leave the stack, so the byte array remains a GC root.
// Only the fixed IHDR is copied; decoding/allocation belongs to the native call.
pub(super) fn encoded_image_allocation(
    arguments: &[Value],
    objects: &[ObjectRecord],
) -> super::gc::AllocationNeed {
    let dimensions = encoded_image_source(arguments, objects).and_then(encoded_image_dimensions);
    match dimensions {
        Ok((width, height)) => {
            super::gc::AllocationNeed::Image(width as usize * height as usize * 4)
        }
        Err(_) => super::gc::AllocationNeed::Object,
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

fn draw(call: LcduiCall, graphics: &mut Graphics<'_>, arguments: &[Value]) {
    let point = |offset| Point {
        x: int(arguments[offset]),
        y: int(arguments[offset + 1]),
    };
    match call {
        LcduiCall::FillRect => graphics.fill_rect(region(arguments)),
        LcduiCall::FillRoundRect => {
            graphics.fill_round_rect(region(arguments), int(arguments[4]), int(arguments[5]))
        }
        LcduiCall::DrawRoundRect => {
            graphics.draw_round_rect(region(arguments), int(arguments[4]), int(arguments[5]))
        }
        LcduiCall::DrawRect => graphics.draw_rect(region(arguments)),
        LcduiCall::DrawLine => graphics.draw_line(point(0), point(2)),
        LcduiCall::FillTriangle => graphics.fill_triangle(point(0), point(2), point(4)),
        LcduiCall::FillArc => {
            graphics.fill_arc(region(arguments), int(arguments[4]), int(arguments[5]))
        }
        LcduiCall::DrawArc => {
            graphics.draw_arc(region(arguments), int(arguments[4]), int(arguments[5]))
        }
        _ => unreachable!("verified drawing operation"),
    }
}

fn blit(
    call: LcduiCall,
    graphics: &mut Graphics<'_>,
    source: &ObjectBody,
    arguments: &[Value],
) -> Result<(), LcduiFault> {
    match (call, source) {
        (LcduiCall::DrawImage, ObjectBody::Image(image)) => graphics.draw_image(
            image.surface(),
            Point {
                x: int(arguments[1]),
                y: int(arguments[2]),
            },
            ImageAnchor::try_from(int(arguments[3])).map_err(graphics_error)?,
        ),
        (LcduiCall::DrawRegion, ObjectBody::Image(image)) => graphics.draw_region(
            image.surface(),
            region(&arguments[1..]),
            ImageTransform::try_from(int(arguments[5])).map_err(graphics_error)?,
            Point {
                x: int(arguments[6]),
                y: int(arguments[7]),
            },
            ImageAnchor::try_from(int(arguments[8])).map_err(graphics_error)?,
        ),
        (LcduiCall::DrawRgb, ObjectBody::IntArray(data)) => {
            let alpha = match int(arguments[7]) {
                0 => false,
                1 => true,
                _ => return Err(ExecutionError::UnsupportedClassOperation.into()),
            };
            graphics.draw_rgb_int(
                data,
                RgbLayout {
                    offset: int(arguments[1]),
                    scanlength: int(arguments[2]),
                },
                region(&arguments[3..]),
                alpha,
            )
        }
        _ => unreachable!("validated blit source"),
    }
    .map_err(graphics_error)
}

fn surface_error(error: SurfaceError) -> LcduiFault {
    match error {
        SurfaceError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

pub(super) fn graphics_error(error: GraphicsError) -> LcduiFault {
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

    pub(super) fn lcdui_index(&self, value: Value, class: ClassId) -> Result<usize, LcduiFault> {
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

    pub(super) fn reserve_lcdui_object(&mut self) -> Result<(), LcduiFault> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.available_object_id()?;
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        Ok(())
    }

    pub(super) fn commit_lcdui_object(&mut self, class: ClassId, body: ObjectBody) -> Value {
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

    pub(super) fn check_image_budget(&self, width: i32, height: i32) -> Result<(), LcduiFault> {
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

    pub(super) fn call_lcdui(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, LcduiFault> {
        self.call_lcdui_with_services(call, arguments, context_id, ClassId::Object, None)
    }

    pub(super) fn call_lcdui_with_services(
        &mut self,
        call: LcduiCall,
        arguments: &[Value],
        context_id: Option<u64>,
        caller: ClassId,
        services: Option<&dyn super::SessionServiceHandler>,
    ) -> Result<Option<Value>, LcduiFault> {
        if let LcduiCall::StreamImage(call) = call {
            return self.call_image_stream(call, arguments);
        }
        if let LcduiCall::Ui(call) = call {
            return self.call_ui(call, arguments);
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
                let output = self.lcdui_index(arguments[1], ClassId::IntArray)?;
                let layout = RgbLayout {
                    offset: int(arguments[2]),
                    scanlength: int(arguments[3]),
                };
                let region = region(&arguments[4..]);
                let (image, array) =
                    super::distinct_objects_mut(&mut self.objects, receiver, output);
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
                        Some(self.lcdui_index(Value::Object(*id), ClassId::Image)?)
                    }
                    GraphicsTarget::Screen { .. } => None,
                };
                if target == Some(source) {
                    // MIDP requires drawRegion to throw IllegalArgumentException on self-draw,
                    // while drawImage self-drawing is undefined and used by real MIDlets.
                    if call == LcduiCall::DrawRegion {
                        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                    }
                    let snapshot = match &self.objects[source].body {
                        ObjectBody::Image(img) => img.immutable_copy().map_err(surface_error)?,
                        _ => unreachable!("validated image source"),
                    };
                    let (graphics, image) =
                        super::distinct_objects_mut(&mut self.objects, receiver, source);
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
                if let Some(target) = target {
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
                    let [graphics, source] = self
                        .objects
                        .get_disjoint_mut([receiver, source])
                        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                    let ObjectBody::Graphics { state, .. } = &mut graphics.body else {
                        unreachable!("validated Graphics");
                    };
                    self.ui
                        .as_mut()
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .draw_screen(self.renderer_3d.as_deref_mut(), state, |mut graphics| {
                            blit(call, &mut graphics, &source.body, &arguments[1..])
                        })?;
                }
                Ok(None)
            }
            LcduiCall::CopyArea => {
                let ObjectBody::Graphics { target, .. } = &self.objects[receiver].body else {
                    unreachable!("validated Graphics");
                };
                let target = match target {
                    GraphicsTarget::Image(id) => {
                        self.lcdui_index(Value::Object(*id), ClassId::Image)?
                    }
                    GraphicsTarget::Screen { .. } => {
                        return Err(LcduiFault::Guest(ClassId::IllegalStateException))
                    }
                };
                let anchor = ImageAnchor::try_from(int(arguments[7])).map_err(graphics_error)?;
                let (graphics, image) =
                    super::distinct_objects_mut(&mut self.objects, receiver, target);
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
                        .draw_screen(self.renderer_3d.as_deref_mut(), state, |mut graphics| {
                            draw(call, &mut graphics, &arguments[1..]);
                            Ok::<_, LcduiFault>(())
                        })?;
                    return Ok(None);
                }
                let GraphicsTarget::Image(target) = target else {
                    unreachable!("image target")
                };
                let target = self.lcdui_index(Value::Object(*target), ClassId::Image)?;
                let (graphics, image) =
                    super::distinct_objects_mut(&mut self.objects, receiver, target);
                let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                    (&mut graphics.body, &mut image.body)
                else {
                    unreachable!("validated Graphics target")
                };
                let mut graphics = image
                    .bind_graphics(state)
                    .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                draw(call, &mut graphics, &arguments[1..]);
                Ok(None)
            }
            _ => unreachable!("static LCDUI calls handled above"),
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode_body(
    writer: &mut super::CheckpointWriter,
    body: &ObjectBody,
    ui: bool,
    fonts: bool,
) -> Result<(), super::CheckpointError> {
    match body {
        ObjectBody::Image(image) => {
            let (width, height) = image.surface().dimensions();
            writer.u32(width as usize)?;
            writer.u32(height as usize)?;
            writer.u8(u8::from(image.is_mutable()))?;
            writer.u32(image.surface().pixels().len())?;
            for pixel in image.surface().pixels() {
                writer.push(&pixel.to_be_bytes())?;
            }
        }
        ObjectBody::Font(spec) if fonts => spec.encode(writer)?,
        ObjectBody::Graphics {
            target,
            state,
            font,
        } => {
            match target {
                GraphicsTarget::Image(target) => {
                    if ui {
                        writer.u8(0)?;
                    }
                    writer.object_id(*target)?;
                }
                GraphicsTarget::Screen { canvas, lease } if ui => {
                    writer.u8(1)?;
                    writer.object_id(*canvas)?;
                    writer.u64(*lease)?;
                }
                _ => return Err(super::CheckpointError::UnsupportedState),
            }
            let (width, height) = state.target_dimensions();
            let stroke = if state.stroke_style() == StrokeStyle::Dotted {
                DOTTED_STROKE_FLAG
            } else {
                0
            };
            writer.u32((width | stroke) as usize)?;
            writer.u32(height as usize)?;
            writer.push(&(state.color() | (u32::from(state.alpha()) << 24)).to_be_bytes())?;
            let origin = state.translation();
            writer.i32(origin.x)?;
            writer.i32(origin.y)?;
            let clip = state.physical_clip();
            writer.i32(clip.origin.x)?;
            writer.i32(clip.origin.y)?;
            writer.u32(clip.width as usize)?;
            writer.u32(clip.height as usize)?;
            if fonts {
                writer.object_id(font.unwrap_or(ObjectId(0)))?;
            } else if font.is_some() {
                return Err(super::CheckpointError::InvalidObjectGraph);
            }
        }
        _ => return Err(super::CheckpointError::InvalidObjectGraph),
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode_body(
    reader: &mut super::CheckpointReader<'_>,
    class: ClassId,
    budget: &mut HeapDecodeBudget,
    ui: bool,
    fonts: bool,
) -> Result<ObjectBody, super::CheckpointError> {
    use super::CheckpointError;
    use crate::surface::{pixel_count, Rect, Surface};
    match class {
        ClassId::Font if fonts => Ok(ObjectBody::Font(super::font::FontSpec::decode(reader)?)),
        ClassId::Image => {
            let width = reader.u32()? as u32;
            let height = reader.u32()? as u32;
            let mutable = match reader.u8()? {
                0 => false,
                1 => true,
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let count = super::bounded_count(reader.u32()?, MAX_PIXELS)?;
            if pixel_count(width, height).map_err(|_| CheckpointError::InvalidObjectGraph)? != count
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            let bytes = count.checked_mul(4).ok_or(CheckpointError::InputTooLarge)?;
            budget.image_bytes = budget
                .image_bytes
                .checked_add(bytes)
                .filter(|total| *total <= budget.heap_limits.image_bytes)
                .ok_or(CheckpointError::InputTooLarge)?;
            let raw = reader.take(bytes)?;
            if mutable && raw.as_chunks::<4>().0.iter().any(|pixel| pixel[0] != 255) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            let mut pixels = Vec::new();
            pixels
                .try_reserve_exact(count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for pixel in raw.as_chunks::<4>().0 {
                pixels.push(u32::from_be_bytes(*pixel));
            }
            let surface = Surface::from_pixels(width, height, pixels.into_boxed_slice())
                .map_err(|_| CheckpointError::InvalidObjectGraph)?;
            Ok(ObjectBody::Image(RasterImage::from_surface(
                surface, mutable,
            )))
        }
        ClassId::Graphics => {
            let target = if ui {
                match reader.u8()? {
                    0 => GraphicsTarget::Image(reader.object_id()?),
                    1 => GraphicsTarget::Screen {
                        canvas: reader.object_id()?,
                        lease: reader.u64()?,
                    },
                    _ => return Err(CheckpointError::InvalidObjectGraph),
                }
            } else {
                GraphicsTarget::Image(reader.object_id()?)
            };
            let width = reader.u32()? as u32;
            let dimensions = (width & !DOTTED_STROKE_FLAG, reader.u32()? as u32);
            let color = u32::from_be_bytes(reader.take(4)?.try_into().expect("four bytes"));
            if color >> 24 != 255 {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            let translation = Point {
                x: reader.i32()?,
                y: reader.i32()?,
            };
            let clip = Rect {
                origin: Point {
                    x: reader.i32()?,
                    y: reader.i32()?,
                },
                width: reader.u32()? as u32,
                height: reader.u32()? as u32,
            };
            let mut state = GraphicsState::from_parts(dimensions, translation, clip, color)
                .map_err(|_| CheckpointError::InvalidObjectGraph)?;
            if width & DOTTED_STROKE_FLAG != 0 {
                state.set_stroke_style(StrokeStyle::Dotted);
            }
            let font = if fonts {
                let id = reader.object_id()?;
                (id.0 != 0).then_some(id)
            } else {
                None
            };
            Ok(ObjectBody::Graphics {
                target,
                state,
                font,
            })
        }
        _ => Err(CheckpointError::InvalidObjectGraph),
    }
}

pub(super) fn validate_body(
    object: &ObjectRecord,
    objects: &[ObjectRecord],
    image_bytes: &mut usize,
    image_payload_limit: usize,
    fonts: bool,
) -> Result<(), super::CheckpointError> {
    use super::CheckpointError;
    match (&object.body, object.class) {
        (ObjectBody::Image(image), ClassId::Image) => {
            let (width, height) = image.surface().dimensions();
            let count = crate::surface::pixel_count(width, height)
                .map_err(|_| CheckpointError::InvalidObjectGraph)?;
            if count != image.surface().pixels().len()
                || image.is_mutable()
                    && image
                        .surface()
                        .pixels()
                        .iter()
                        .any(|pixel| pixel >> 24 != 255)
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            *image_bytes = image_bytes
                .checked_add(count.checked_mul(4).ok_or(CheckpointError::InputTooLarge)?)
                .filter(|total| *total <= image_payload_limit)
                .ok_or(CheckpointError::InputTooLarge)?;
        }
        (ObjectBody::Font(spec), ClassId::Font) if fonts => {
            if !object.construction_complete
                || objects
                    .iter()
                    .take_while(|candidate| candidate.id.0 < object.id.0)
                    .any(|candidate| candidate.body == ObjectBody::Font(*spec))
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
        (
            ObjectBody::Graphics {
                target,
                state,
                font,
            },
            ClassId::Graphics,
        ) => {
            if let Some(id) = font {
                if !fonts
                    || heap_object(objects, *id).is_none_or(|font| {
                        font.class != ClassId::Font
                            || !font.construction_complete
                            || !matches!(font.body, ObjectBody::Font(_))
                    })
                {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
            }
            if matches!(target, GraphicsTarget::Screen { .. }) {
                if object.class != ClassId::Graphics || state.alpha() != 255 {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
                return Ok(()); // Screen ownership and active leases are checked with the UI graph.
            }
            let GraphicsTarget::Image(target) = target else {
                unreachable!("image target")
            };
            let image = heap_object(objects, *target).ok_or(CheckpointError::InvalidObjectGraph)?;
            let ObjectBody::Image(pixels) = &image.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if image.class != ClassId::Image
                || !image.construction_complete
                || !pixels.is_mutable()
                || state.target_dimensions() != pixels.surface().dimensions()
                || state.alpha() != 255
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            GraphicsState::from_parts(
                state.target_dimensions(),
                state.translation(),
                state.physical_clip(),
                state.color() | 0xff00_0000,
            )
            .map_err(|_| CheckpointError::InvalidObjectGraph)?;
        }
        _ => return Err(CheckpointError::InvalidObjectGraph),
    }
    Ok(())
}

#[cfg(all(test, feature = "legacy-checkpoint"))]
mod tests {
    use super::super::{
        crc32_parts, decode_object_record, decode_value, verify_program_identity, CheckpointError,
        CheckpointReader, HeapDecodeBudget, HeapFeatures, IntProgram, Step, CHECKPOINT_HEADER_LEN,
        DEFAULT_HEAP_OBJECT_RECORDS,
    };
    use super::*;
    const JAR: &[u8] = include_bytes!("../../../../tests/fixtures/lcdui-images-45_3.jar");

    fn prepared(entry: &[u8]) -> IntMachine {
        IntMachine::new(
            IntProgram::prepare_class_bundle_from_jar(JAR, b"LcduiImageProof", entry, b"()I")
                .unwrap(),
        )
    }
    fn stopped_drawing() -> IntMachine {
        let mut vm = prepared(b"mutableTarget");
        for _ in 0..1_000 {
            if vm
                .frame_method_signature(vm.frames.len() - 1)
                .is_some_and(|(name, _)| name == b"draw")
            {
                return vm;
            }
            assert!(matches!(vm.step(), Step::Advanced { .. }));
        }
        panic!("draw continuation not reached");
    }
    fn records(vm: &IntMachine, bytes: &[u8]) -> Vec<(ClassId, usize)> {
        let mut reader = CheckpointReader::new(&bytes[CHECKPOINT_HEADER_LEN..]);
        verify_program_identity(
            &mut reader,
            vm.program.checkpoint_identity.as_ref().unwrap(),
        )
        .unwrap();
        assert_eq!(reader.u8().unwrap(), 0);
        reader.u64().unwrap();
        let count = reader.u16().unwrap();
        for _ in 0..count {
            decode_value(&mut reader, false).unwrap();
        }
        let count = reader.u16().unwrap();
        let mut budget = HeapDecodeBudget::default();
        (1..=count)
            .map(|id| {
                let position = reader.offset + CHECKPOINT_HEADER_LEN;
                let object = decode_object_record(
                    &mut reader,
                    id,
                    &vm.program.class_environment,
                    HeapFeatures::of(&vm.program),
                    &mut budget,
                )
                .unwrap();
                (object.class, position)
            })
            .collect()
    }
    fn checksum(bytes: &mut [u8]) {
        let crc = crc32_parts(&bytes[..16], &bytes[CHECKPOINT_HEADER_LEN..]);
        bytes[16..20].copy_from_slice(&crc.to_be_bytes());
    }
    #[test]
    fn corrupt_native_graph_targets_state_and_mutability_reject_without_target_mutation() {
        let source = stopped_drawing();
        let bytes = source.checkpoint().unwrap();
        let positions = records(&source, &bytes);
        let image = positions
            .iter()
            .find(|(class, _)| *class == ClassId::Image)
            .unwrap()
            .1;
        let graphics = positions
            .iter()
            .find(|(class, _)| *class == ClassId::Graphics)
            .unwrap()
            .1;
        let first_id = u16::from_be_bytes(bytes[graphics..graphics + 2].try_into().unwrap());
        let changes: Vec<(usize, Vec<u8>)> = vec![
            (graphics + 5, 0u16.to_be_bytes().to_vec()),
            (graphics + 5, first_id.to_be_bytes().to_vec()),
            (graphics + 7, 20u32.to_be_bytes().to_vec()),
            (graphics + 15, vec![0]),
            (graphics + 27, (-1i32).to_be_bytes().to_vec()),
            (image + 13, vec![0]),
            (image + 18, vec![0]),
        ];
        let mut target = stopped_drawing();
        let before = target.checkpoint().unwrap();
        for (offset, replacement) in changes {
            let mut bad = bytes.clone();
            bad[offset..offset + replacement.len()].copy_from_slice(&replacement);
            checksum(&mut bad);
            assert_eq!(
                target.restore_checkpoint(&bad),
                Err(CheckpointError::InvalidObjectGraph),
                "offset {offset}"
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
        assert_eq!(target.run(1_000), Some(12));
    }

    #[test]
    fn image_decode_budget_is_checked_before_pixel_allocation_or_read() {
        let mut wire = Vec::new();
        wire.extend_from_slice(&2u32.to_be_bytes());
        wire.extend_from_slice(&1u32.to_be_bytes());
        wire.push(1);
        wire.extend_from_slice(&2u32.to_be_bytes());
        for object_record_limit in [
            DEFAULT_HEAP_OBJECT_RECORDS,
            LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        ] {
            let heap_limits = super::super::test_heap_limits(object_record_limit);
            let mut budget = HeapDecodeBudget {
                heap_limits,
                image_bytes: heap_limits.image_bytes - 4,
                ..HeapDecodeBudget::default()
            };
            assert_eq!(
                decode_body(
                    &mut CheckpointReader::new(&wire),
                    ClassId::Image,
                    &mut budget,
                    false,
                    false,
                ),
                Err(CheckpointError::InputTooLarge)
            );
        }
        let vm = stopped_drawing();
        let bytes = vm.checkpoint().unwrap();
        let image = records(&vm, &bytes)
            .into_iter()
            .find(|(class, _)| *class == ClassId::Image)
            .unwrap()
            .1;
        let mut budget = HeapDecodeBudget::default();
        let old = HeapFeatures {
            floats: false,
            doubles: false,
            number_format_exceptions: false,
            typed_arrays: false,
            boolean_arrays: false,
            forms: false,
            text_fields: false,
            choices: false,
            alerts: false,
            string_buffers: false,
            random: false,
            byte_io: false,
            strings: false,
            commands: false,
            rms: false,
            rms_enumerations: false,
            timers: false,
            device_lights: false,
            media: false,
            sprite_collisions: false,
            threads: false,
            char_arrays: false,
            short_arrays: false,
            wide_arrays: false,
            fonts: false,
            class_initializers: false,
            object_arrays: false,
            reference_checks: false,
            ui: false,
            arithmetic_faults: false,
            arrays: true,
            arraycopy: false,
            lcdui: false,
        };
        let id = u16::from_be_bytes(bytes[image..image + 2].try_into().unwrap()) as usize;
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&bytes[image..]),
                id,
                &vm.program.class_environment,
                old,
                &mut budget
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(budget.image_bytes, 0);
    }
}
