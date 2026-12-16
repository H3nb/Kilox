// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Font and Graphics text on the deterministic bitmap renderer.

use super::lcdui;
use crate::classfile::{ClassFile, Constant};
use crate::graphics::text::{BitmapFont, TextError, MAX_FONT_HEIGHT, MIN_FONT_HEIGHT};
use crate::graphics::Graphics;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_profile::MidpOperand;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    error, field_reference, heap_object, profile_handle, ClassEnvironment, ClassId, ExecutionError,
    FieldConstantValue, FieldProgram, GraphicsTarget, IntMachine, MidpObjectArena, NativeFault,
    ObjectBody, ObjectRecord, PrepareError, PrepareErrorKind, Value, ValueType, TAG_FONT,
    TAG_IMAGE,
};
use crate::surface::Point;

const FONT: &[u8] = b"javax/microedition/lcdui/Font";
const GRAPHICS: &[u8] = b"javax/microedition/lcdui/Graphics";

pub(crate) fn register_constants(
    classes: &[ClassFile<'_>],
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    const CONSTANTS: &[(&[u8], i32)] = &[
        (b"FACE_SYSTEM", 0),
        (b"FACE_MONOSPACE", 32),
        (b"FACE_PROPORTIONAL", 64),
        (b"STYLE_PLAIN", 0),
        (b"STYLE_BOLD", 1),
        (b"STYLE_ITALIC", 2),
        (b"STYLE_UNDERLINED", 4),
        (b"SIZE_MEDIUM", 0),
        (b"SIZE_SMALL", 8),
        (b"SIZE_LARGE", 16),
        (b"FONT_STATIC_TEXT", 0),
        (b"FONT_INPUT_TEXT", 1),
    ];
    let references_constants = classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Constant::Fieldref { .. })
                    && field_reference(class, index as u16, 0)
                        .is_ok_and(|(owner, _, _)| owner == FONT)
            })
    });
    if !references_constants {
        return Ok(());
    }
    if fields.len().saturating_add(CONSTANTS.len()) > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve_exact(CONSTANTS.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let first = fields.iter().filter(|field| field.is_static).count();
    let font = environment.midp_id(MidpClass::Font);
    let class = environment
        .class_mut(font)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    for (slot, &(name, value)) in (first..).zip(CONSTANTS) {
        class.declared_fields.push(fields.len());
        fields.push(FieldProgram {
            owner: font,
            name: name.to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: Some(FieldConstantValue::Primitive(Value::Int(value))),
            is_static: true,
            access_flags: 0x0019,
            slot,
        });
    }
    Ok(())
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FontSpec {
    face: u8,
    style: u8,
    size: u8,
    custom_height: Option<u8>,
}

impl FontSpec {
    fn new(face: i32, style: i32, size: i32) -> Option<Self> {
        if !matches!(face, 0 | 32 | 64) || !(0..=7).contains(&style) || !matches!(size, 0 | 8 | 16)
        {
            return None;
        }
        Some(Self {
            face: face as u8,
            style: style as u8,
            size: size as u8,
            custom_height: None,
        })
    }

    pub(crate) fn new_nokia(face: i32, style: i32, height: i32) -> Option<Self> {
        if !matches!(face, 0 | 32 | 64) || (style & !(1 | 2 | 4 | 64)) != 0 || height < 0 {
            return None;
        }
        let (size, custom_height) = if height == 0 {
            (0, None)
        } else {
            let clamped =
                height.clamp(i32::from(MIN_FONT_HEIGHT), i32::from(MAX_FONT_HEIGHT)) as u8;
            let size = if clamped <= 14 {
                8
            } else if clamped <= 20 {
                0
            } else {
                16
            };
            (size, Some(clamped))
        };
        Some(Self {
            face: face as u8,
            style: style as u8,
            size,
            custom_height,
        })
    }

    pub(crate) fn parts(self) -> (u8, u8, u8, u8) {
        (
            self.face,
            self.style,
            self.size,
            self.custom_height.unwrap_or(0),
        )
    }

    pub(crate) fn from_parts(face: u8, style: u8, size: u8, custom_height: u8) -> Option<Self> {
        if !matches!(face, 0 | 32 | 64)
            || (style & !(1 | 2 | 4 | 64)) != 0
            || !matches!(size, 0 | 8 | 16)
        {
            return None;
        }
        let custom_height = if custom_height == 0 {
            None
        } else if (MIN_FONT_HEIGHT..=MAX_FONT_HEIGHT).contains(&custom_height) {
            Some(custom_height)
        } else {
            return None;
        };
        Some(Self {
            face,
            style,
            size,
            custom_height,
        })
    }

    fn bitmap(self, screen: Option<(u32, u32)>) -> BitmapFont {
        let height = self.custom_height.unwrap_or_else(|| {
            BitmapFont::height_for_screen(screen.unwrap_or((240, 320)), self.size)
        });
        BitmapFont::with_appearance(height, self.face == 32, self.style)
    }

    pub(super) fn screen_font(self, bitmap: BitmapFont) -> kilox_host::FontSpec {
        use kilox_host::FontFace2d;
        kilox_host::FontSpec {
            face: match self.face {
                32 => FontFace2d::Monospace,
                64 => FontFace2d::Proportional,
                _ => FontFace2d::System,
            },
            height: bitmap.height() as u8,
            baseline: bitmap.baseline() as u8,
            bold: self.style & 1 != 0,
            italic: self.style & 2 != 0,
            underlined: self.style & 4 != 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextCall {
    Default,
    ForRole,
    ForAttributes,
    Face,
    Style,
    Size,
    IsPlain,
    IsBold,
    IsItalic,
    IsUnderlined,
    Height,
    Baseline,
    CharWidth,
    CharsWidth,
    StringWidth,
    SubstringWidth,
    GetFont,
    SetFont,
    DrawChar,
    DrawChars,
    DrawString,
    DrawSubstring,
}

impl TextCall {
    pub(super) fn resolve(
        owner: &[u8],
        name: &[u8],
        signature: &[u8],
        static_call: bool,
    ) -> Option<Self> {
        let owner = match owner {
            FONT => MidpClass::Font,
            GRAPHICS => MidpClass::Graphics,
            _ => return None,
        };
        match (name, signature, owner, static_call) {
            (b"getDefaultFont", b"()Ljavax/microedition/lcdui/Font;", MidpClass::Font, true) => {
                Some(Self::Default)
            }
            (b"getFont", b"(I)Ljavax/microedition/lcdui/Font;", MidpClass::Font, true) => {
                Some(Self::ForRole)
            }
            (b"getFont", b"(III)Ljavax/microedition/lcdui/Font;", MidpClass::Font, true) => {
                Some(Self::ForAttributes)
            }
            (b"getFace", b"()I", MidpClass::Font, false) => Some(Self::Face),
            (b"getStyle", b"()I", MidpClass::Font, false) => Some(Self::Style),
            (b"getSize", b"()I", MidpClass::Font, false) => Some(Self::Size),
            (b"isPlain", b"()Z", MidpClass::Font, false) => Some(Self::IsPlain),
            (b"isBold", b"()Z", MidpClass::Font, false) => Some(Self::IsBold),
            (b"isItalic", b"()Z", MidpClass::Font, false) => Some(Self::IsItalic),
            (b"isUnderlined", b"()Z", MidpClass::Font, false) => Some(Self::IsUnderlined),
            (b"getHeight", b"()I", MidpClass::Font, false) => Some(Self::Height),
            (b"getBaselinePosition", b"()I", MidpClass::Font, false) => Some(Self::Baseline),
            (b"charWidth", b"(C)I", MidpClass::Font, false) => Some(Self::CharWidth),
            (b"charsWidth", b"([CII)I", MidpClass::Font, false) => Some(Self::CharsWidth),
            (b"stringWidth", b"(Ljava/lang/String;)I", MidpClass::Font, false) => {
                Some(Self::StringWidth)
            }
            (b"substringWidth", b"(Ljava/lang/String;II)I", MidpClass::Font, false) => {
                Some(Self::SubstringWidth)
            }
            (b"getFont", b"()Ljavax/microedition/lcdui/Font;", MidpClass::Graphics, false) => {
                Some(Self::GetFont)
            }
            (b"setFont", b"(Ljavax/microedition/lcdui/Font;)V", MidpClass::Graphics, false) => {
                Some(Self::SetFont)
            }
            (b"drawChar", b"(CIII)V", MidpClass::Graphics, false) => Some(Self::DrawChar),
            (b"drawChars", b"([CIIIII)V", MidpClass::Graphics, false) => Some(Self::DrawChars),
            (b"drawString", b"(Ljava/lang/String;III)V", MidpClass::Graphics, false) => {
                Some(Self::DrawString)
            }
            (b"drawSubstring", b"(Ljava/lang/String;IIIII)V", MidpClass::Graphics, false) => {
                Some(Self::DrawSubstring)
            }
            _ => None,
        }
    }

    pub(super) fn is_static(self) -> bool {
        matches!(self, Self::Default | Self::ForRole | Self::ForAttributes)
    }

    pub(super) fn owner(self, environment: &ClassEnvironment) -> ClassId {
        match self {
            Self::GetFont
            | Self::SetFont
            | Self::DrawChar
            | Self::DrawChars
            | Self::DrawString
            | Self::DrawSubstring => environment.midp_id(MidpClass::Graphics),
            _ => environment.midp_id(MidpClass::Font),
        }
    }

    pub(super) fn parameters(self) -> &'static [MidpOperand] {
        use MidpOperand::{Int, Reference};
        const STRING: MidpOperand = Reference(ClassId::String);
        const CHARS: MidpOperand = Reference(ClassId::CharArray);
        match self {
            Self::ForRole | Self::CharWidth => &[Int],
            Self::ForAttributes => &[Int, Int, Int],
            Self::CharsWidth => &[CHARS, Int, Int],
            Self::StringWidth => &[STRING],
            Self::SubstringWidth => &[STRING, Int, Int],
            Self::SetFont => &[MidpOperand::ProfileReference(MidpClass::Font)],
            Self::DrawChar => &[Int, Int, Int, Int],
            Self::DrawChars => &[CHARS, Int, Int, Int, Int, Int],
            Self::DrawString => &[STRING, Int, Int, Int],
            Self::DrawSubstring => &[STRING, Int, Int, Int, Int, Int],
            _ => &[],
        }
    }

    pub(super) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        match self {
            Self::Default | Self::ForRole | Self::ForAttributes | Self::GetFont => {
                Some(ValueType::Reference(environment.midp_id(MidpClass::Font)))
            }
            Self::SetFont
            | Self::DrawChar
            | Self::DrawChars
            | Self::DrawString
            | Self::DrawSubstring => None,
            _ => Some(ValueType::Int),
        }
    }
}

pub(crate) fn is_class(
    class: ClassId,
    classes: &crate::profile::midp_profile::MidpClassIds,
) -> bool {
    [
        classes.id(MidpClass::Font),
        ClassId::StringIndexOutOfBoundsException,
    ]
    .contains(&class)
}

fn text_units(object: &ObjectRecord) -> &[u16] {
    match &object.body {
        ObjectBody::String { value, .. } => value.as_units(),
        ObjectBody::CharArray(units) => units,
        _ => unreachable!("validated text source"),
    }
}

fn read_font(arena: &MidpObjectArena, object: &ObjectRecord, class: ClassId) -> Option<FontSpec> {
    match object.body {
        ObjectBody::ProfileHandle {
            tag: TAG_FONT,
            slot,
        } if object.class == class && object.construction_complete => arena.font(slot).copied(),
        _ => None,
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified text argument")
    };
    value
}

pub(super) fn text_error(error: TextError) -> NativeFault {
    match error {
        TextError::InvalidAnchor => NativeFault::Guest(ClassId::IllegalArgumentException),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

fn range(
    units: &[u16],
    args: &[Value],
    bounds: ClassId,
) -> Result<std::ops::Range<usize>, NativeFault> {
    let invalid = || NativeFault::Guest(bounds);
    let start = usize::try_from(int(args[0])).map_err(|_| invalid())?;
    let length = usize::try_from(int(args[1])).map_err(|_| invalid())?;
    let end = start
        .checked_add(length)
        .filter(|&end| end <= units.len())
        .ok_or_else(invalid)?;
    Ok(start..end)
}

pub(crate) trait FontDispatchExt {
    fn call_text(
        &mut self,
        call: TextCall,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<Value>, NativeFault>;
    fn font_object(&mut self, spec: FontSpec) -> Result<Value, NativeFault>;
    fn graphics_text(
        &mut self,
        call: TextCall,
        receiver: usize,
        args: &[Value],
    ) -> Result<Option<Value>, NativeFault>;
}

impl FontDispatchExt for IntMachine {
    fn call_text(
        &mut self,
        call: TextCall,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<Value>, NativeFault> {
        if call.is_static() {
            let invalid = || NativeFault::Guest(ClassId::IllegalArgumentException);
            let font = match call {
                TextCall::Default => FontSpec::default(),
                TextCall::ForRole if matches!(int(arguments[0]), 0 | 1) => FontSpec::default(),
                TextCall::ForRole => return Err(invalid()),
                TextCall::ForAttributes => {
                    FontSpec::new(int(arguments[0]), int(arguments[1]), int(arguments[2]))
                        .ok_or_else(invalid)?
                }
                _ => unreachable!("static font call"),
            };
            return self.font_object(font).map(Some);
        }
        let receiver =
            self.lcdui_index(arguments[0], call.owner(&self.program.class_environment))?;
        let args = &arguments[1..];
        if call.owner(&self.program.class_environment) == self.midp_id(MidpClass::Graphics) {
            self.validate_screen_graphics(receiver, context)?;
            return self.graphics_text(call, receiver, args);
        }
        let spec = read_font(
            self.profile.arena(),
            &self.objects[receiver],
            self.midp_id(MidpClass::Font),
        )
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let screen = self.profile.ui().map(|ui| ui.screen.dimensions());
        let font = spec.bitmap(screen);
        let result = match call {
            TextCall::Face => i32::from(spec.face),
            TextCall::Style => i32::from(spec.style),
            TextCall::Size => i32::from(spec.size),
            TextCall::IsPlain => i32::from(spec.style == 0),
            TextCall::IsBold => i32::from(spec.style & 1 != 0),
            TextCall::IsItalic => i32::from(spec.style & 2 != 0),
            TextCall::IsUnderlined => i32::from(spec.style & 4 != 0),
            TextCall::Height => font.height() as i32,
            TextCall::Baseline => font.baseline() as i32,
            TextCall::CharWidth => font.char_width(int(args[0]) as u16) as i32,
            TextCall::StringWidth | TextCall::CharsWidth | TextCall::SubstringWidth => {
                let chars = call == TextCall::CharsWidth;
                let (class, bounds) = if chars {
                    (ClassId::CharArray, ClassId::ArrayIndexOutOfBoundsException)
                } else {
                    (ClassId::String, ClassId::StringIndexOutOfBoundsException)
                };
                let source = self.lcdui_index(args[0], class)?;
                let units = text_units(&self.objects[source]);
                let units = if call == TextCall::StringWidth {
                    units
                } else {
                    &units[range(units, &args[1..], bounds)?]
                };
                font.measure(units).map_err(text_error)? as i32
            }
            _ => unreachable!("instance font call"),
        };
        Ok(Some(Value::Int(result)))
    }
    fn font_object(&mut self, spec: FontSpec) -> Result<Value, NativeFault> {
        if let Some(object) = self.objects.iter().find(|object| {
            read_font(self.profile.arena(), object, self.midp_id(MidpClass::Font)) == Some(spec)
        }) {
            return Ok(Value::Object(object.id));
        }
        self.reserve_lcdui_object()?;
        let id = self.available_object_id()?;
        let slot = self.profile.arena_mut()?.insert_font(spec);
        Ok(self.commit_lcdui_object(
            id,
            self.midp_id(MidpClass::Font),
            ObjectBody::ProfileHandle {
                tag: TAG_FONT,
                slot,
            },
        )?)
    }
    fn graphics_text(
        &mut self,
        call: TextCall,
        receiver: usize,
        args: &[Value],
    ) -> Result<Option<Value>, NativeFault> {
        let receiver_id = self.objects[receiver].id;
        let (target, font) = {
            let Some(graphics) = self.profile_graphics(receiver_id) else {
                unreachable!("validated Graphics");
            };
            (graphics.target.clone(), graphics.font)
        };
        match call {
            TextCall::GetFont => {
                return match font {
                    Some(id) => Ok(Some(Value::Object(id))),
                    None => self.font_object(FontSpec::default()).map(Some),
                }
            }
            TextCall::SetFont => {
                let font_id = if args[0] == Value::Null {
                    None
                } else {
                    Some(self.objects[self.lcdui_index(args[0], self.midp_id(MidpClass::Font))?].id)
                };
                let Some(graphics) = self.profile_graphics_mut(receiver_id) else {
                    unreachable!("validated Graphics");
                };
                graphics.font = font_id;
                return Ok(None);
            }
            _ => {}
        }

        let spec = match font {
            None => FontSpec::default(),
            Some(id) => heap_object(&self.objects, id)
                .and_then(|object| {
                    read_font(self.profile.arena(), object, self.midp_id(MidpClass::Font))
                })
                .ok_or(ExecutionError::UnsupportedClassOperation)?,
        };
        let screen = self.profile.ui().map(|ui| ui.screen.dimensions());
        let bitmap = spec.bitmap(screen);
        let coordinates = &args[args.len() - 3..];
        let point = Point {
            x: int(coordinates[0]),
            y: int(coordinates[1]),
        };
        let anchor = int(coordinates[2]);
        let draw = |mut graphics: Graphics<'_>, units: &[u16]| {
            graphics
                .draw_text(bitmap, units, point, anchor)
                .map_err(text_error)
        };

        // Text rendering reads the current drawing state and mutates only the pixels.
        let mut state = {
            let Some(graphics) = self.profile_graphics(receiver_id) else {
                unreachable!("validated Graphics");
            };
            graphics.state.clone()
        };
        let image = match target {
            GraphicsTarget::Image(id) => Some((
                id,
                self.lcdui_index(Value::Object(id), self.midp_id(MidpClass::Image))?,
            )),
            GraphicsTarget::Screen { .. } => None,
        };
        let character;
        let (source, selection) = if call == TextCall::DrawChar {
            character = [int(args[0]) as u16];
            (None, 0..1)
        } else {
            character = [0];
            let (class, bounds) = if call == TextCall::DrawChars {
                (ClassId::CharArray, ClassId::ArrayIndexOutOfBoundsException)
            } else {
                (ClassId::String, ClassId::StringIndexOutOfBoundsException)
            };
            let source = self.lcdui_index(args[0], class)?;
            let units = text_units(&self.objects[source]);
            let selection = if call == TextCall::DrawString {
                0..units.len()
            } else {
                range(units, &args[1..], bounds)?
            };
            (Some(source), selection)
        };
        if let Some((image_id, image)) = image {
            let units_copy: Option<Vec<u16>> = if self
                .profile
                .renderer_3d_mut()
                .map(|renderer| &mut **renderer)
                .and_then(kilox_host::Renderer3d::resident_screen)
                .is_some_and(|s| s.supports_2d_commands())
            {
                let units = source
                    .map(|i| text_units(&self.objects[i]))
                    .unwrap_or(&character);
                Some(units[selection.clone()].to_vec())
            } else {
                None
            };
            if let Some(units_vec) = &units_copy {
                if self.try_draw_image_text_hd(
                    image,
                    image_id,
                    &state,
                    (bitmap, spec.screen_font(bitmap)),
                    units_vec,
                    point,
                    anchor,
                )? {
                    return Ok(None);
                }
            }
            if self.try_compose_hd_image_with_state(image_id, &mut state, |graphics, objects| {
                let units = source
                    .map(|i| text_units(&objects[i]))
                    .unwrap_or(&character);
                graphics
                    .draw_text(bitmap, &units[selection.clone()], point, anchor)
                    .map_err(text_error)
            })? {
                return Ok(None);
            }
            self.sync_hd_image_for_cpu_write(image_id)?;
            let (_, image_slot) = profile_handle(&self.objects[image].body)
                .filter(|(tag, _)| *tag == TAG_IMAGE)
                .unwrap_or_else(|| unreachable!("validated image"));
            let Some(img) = self.profile.arena_mut()?.image_mut(image_slot) else {
                unreachable!("validated image");
            };
            let graphics = img
                .bind_graphics(&mut state)
                .map_err(lcdui::graphics_error)?;
            let units = source
                .map(|i| text_units(&self.objects[i]))
                .unwrap_or(&character);
            draw(graphics, &units[selection])?;
        } else {
            let units = source
                .map(|i| text_units(&self.objects[i]))
                .unwrap_or(&character);
            let profile = self
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            profile
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .draw_screen_text(
                    profile.renderer_3d.as_deref_mut(),
                    &mut state,
                    (bitmap, spec.screen_font(bitmap)),
                    &units[selection],
                    point,
                    anchor,
                )?;
        }
        Ok(None)
    }
}
