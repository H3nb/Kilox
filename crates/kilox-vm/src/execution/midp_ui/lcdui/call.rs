// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::vm::{ClassEnvironment, ClassId, ExecutionError, ValueType};
use crate::graphics::StrokeStyle;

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
    Ui(super::super::ui::UiCall),
    Text(super::super::font::TextCall),
    StreamImage(super::super::image_stream::Call),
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
            _ => super::super::font::TextCall::resolve(owner, name, descriptor, is_static)
                .map(Self::Text),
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
                | Self::Ui(super::super::ui::UiCall::GetDisplay)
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
