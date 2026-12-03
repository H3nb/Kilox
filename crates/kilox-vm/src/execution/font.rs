// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Font and Graphics text on the deterministic bitmap renderer.

use super::*;
use crate::graphics::text::{BitmapFont, TextError};
use crate::graphics::Graphics;
use crate::surface::Point;

const FONT: &[u8] = b"javax/microedition/lcdui/Font";
const GRAPHICS: &[u8] = b"javax/microedition/lcdui/Graphics";

pub(super) fn register_constants(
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
    let class = environment
        .class_mut(ClassId::Font)
        .expect("bootstrap Font");
    for (slot, &(name, value)) in (first..).zip(CONSTANTS) {
        class.declared_fields.push(fields.len());
        fields.push(FieldProgram {
            owner: ClassId::Font,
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
pub(super) struct FontSpec {
    face: u8,
    style: u8,
    size: u8,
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
        })
    }

    fn bitmap(self) -> BitmapFont {
        let height = match self.size {
            8 => 12,
            16 => 24,
            _ => 16,
        };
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

    #[cfg(feature = "legacy-checkpoint")]
    pub(super) fn encode(self, writer: &mut CheckpointWriter) -> Result<(), CheckpointError> {
        writer.push(&[self.face, self.style, self.size])
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub(super) fn decode(reader: &mut CheckpointReader<'_>) -> Result<Self, CheckpointError> {
        let face = i32::from(reader.u8()?);
        let style = i32::from(reader.u8()?);
        let size = i32::from(reader.u8()?);
        Self::new(face, style, size).ok_or(CheckpointError::InvalidObjectGraph)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextCall {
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
            FONT => ClassId::Font,
            GRAPHICS => ClassId::Graphics,
            _ => return None,
        };
        match (name, signature, owner, static_call) {
            (b"getDefaultFont", b"()Ljavax/microedition/lcdui/Font;", ClassId::Font, true) => {
                Some(Self::Default)
            }
            (b"getFont", b"(I)Ljavax/microedition/lcdui/Font;", ClassId::Font, true) => {
                Some(Self::ForRole)
            }
            (b"getFont", b"(III)Ljavax/microedition/lcdui/Font;", ClassId::Font, true) => {
                Some(Self::ForAttributes)
            }
            (b"getFace", b"()I", ClassId::Font, false) => Some(Self::Face),
            (b"getStyle", b"()I", ClassId::Font, false) => Some(Self::Style),
            (b"getSize", b"()I", ClassId::Font, false) => Some(Self::Size),
            (b"isPlain", b"()Z", ClassId::Font, false) => Some(Self::IsPlain),
            (b"isBold", b"()Z", ClassId::Font, false) => Some(Self::IsBold),
            (b"isItalic", b"()Z", ClassId::Font, false) => Some(Self::IsItalic),
            (b"isUnderlined", b"()Z", ClassId::Font, false) => Some(Self::IsUnderlined),
            (b"getHeight", b"()I", ClassId::Font, false) => Some(Self::Height),
            (b"getBaselinePosition", b"()I", ClassId::Font, false) => Some(Self::Baseline),
            (b"charWidth", b"(C)I", ClassId::Font, false) => Some(Self::CharWidth),
            (b"charsWidth", b"([CII)I", ClassId::Font, false) => Some(Self::CharsWidth),
            (b"stringWidth", b"(Ljava/lang/String;)I", ClassId::Font, false) => {
                Some(Self::StringWidth)
            }
            (b"substringWidth", b"(Ljava/lang/String;II)I", ClassId::Font, false) => {
                Some(Self::SubstringWidth)
            }
            (b"getFont", b"()Ljavax/microedition/lcdui/Font;", ClassId::Graphics, false) => {
                Some(Self::GetFont)
            }
            (b"setFont", b"(Ljavax/microedition/lcdui/Font;)V", ClassId::Graphics, false) => {
                Some(Self::SetFont)
            }
            (b"drawChar", b"(CIII)V", ClassId::Graphics, false) => Some(Self::DrawChar),
            (b"drawChars", b"([CIIIII)V", ClassId::Graphics, false) => Some(Self::DrawChars),
            (b"drawString", b"(Ljava/lang/String;III)V", ClassId::Graphics, false) => {
                Some(Self::DrawString)
            }
            (b"drawSubstring", b"(Ljava/lang/String;IIIII)V", ClassId::Graphics, false) => {
                Some(Self::DrawSubstring)
            }
            _ => None,
        }
    }

    pub(super) fn is_static(self) -> bool {
        matches!(self, Self::Default | Self::ForRole | Self::ForAttributes)
    }

    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::GetFont
            | Self::SetFont
            | Self::DrawChar
            | Self::DrawChars
            | Self::DrawString
            | Self::DrawSubstring => ClassId::Graphics,
            _ => ClassId::Font,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        const STRING: ValueType = Reference(ClassId::String);
        const CHARS: ValueType = Reference(ClassId::CharArray);
        match self {
            Self::ForRole | Self::CharWidth => &[Int],
            Self::ForAttributes => &[Int, Int, Int],
            Self::CharsWidth => &[CHARS, Int, Int],
            Self::StringWidth => &[STRING],
            Self::SubstringWidth => &[STRING, Int, Int],
            Self::SetFont => &[Reference(ClassId::Font)],
            Self::DrawChar => &[Int, Int, Int, Int],
            Self::DrawChars => &[CHARS, Int, Int, Int, Int, Int],
            Self::DrawString => &[STRING, Int, Int, Int],
            Self::DrawSubstring => &[STRING, Int, Int, Int, Int, Int],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Default | Self::ForRole | Self::ForAttributes | Self::GetFont => {
                Some(ValueType::Reference(ClassId::Font))
            }
            Self::SetFont
            | Self::DrawChar
            | Self::DrawChars
            | Self::DrawString
            | Self::DrawSubstring => None,
            _ => Some(ValueType::Int),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => !self.is_static(),
            ClassId::IllegalArgumentException => matches!(
                self,
                Self::ForRole
                    | Self::ForAttributes
                    | Self::DrawChar
                    | Self::DrawChars
                    | Self::DrawString
                    | Self::DrawSubstring
            ),
            ClassId::ArrayIndexOutOfBoundsException => {
                matches!(self, Self::CharsWidth | Self::DrawChars)
            }
            ClassId::StringIndexOutOfBoundsException => {
                matches!(self, Self::SubstringWidth | Self::DrawSubstring)
            }
            _ => false,
        }
    }
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Font | ClassId::StringIndexOutOfBoundsException
    )
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program_references_class(program, is_class)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::Lcdui(LcduiCall::Text(_))))
}

fn text_units(object: &ObjectRecord) -> &[u16] {
    match &object.body {
        ObjectBody::String { value, .. } => value.as_units(),
        ObjectBody::CharArray(units) => units,
        _ => unreachable!("validated text source"),
    }
}

fn read_font(object: &ObjectRecord) -> Option<FontSpec> {
    match object.body {
        ObjectBody::Font(spec) if object.class == ClassId::Font && object.construction_complete => {
            Some(spec)
        }
        _ => None,
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified text argument")
    };
    value
}

pub(super) fn text_error(error: TextError) -> LcduiFault {
    match error {
        TextError::InvalidAnchor => LcduiFault::Guest(ClassId::IllegalArgumentException),
        _ => ExecutionError::UnsupportedClassOperation.into(),
    }
}

fn range(
    units: &[u16],
    args: &[Value],
    bounds: ClassId,
) -> Result<std::ops::Range<usize>, LcduiFault> {
    let invalid = || LcduiFault::Guest(bounds);
    let start = usize::try_from(int(args[0])).map_err(|_| invalid())?;
    let length = usize::try_from(int(args[1])).map_err(|_| invalid())?;
    let end = start
        .checked_add(length)
        .filter(|&end| end <= units.len())
        .ok_or_else(invalid)?;
    Ok(start..end)
}

impl IntMachine {
    pub(super) fn call_text(
        &mut self,
        call: TextCall,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<Value>, LcduiFault> {
        if call.is_static() {
            let invalid = || LcduiFault::Guest(ClassId::IllegalArgumentException);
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
        let receiver = self.lcdui_index(arguments[0], call.owner())?;
        let args = &arguments[1..];
        if call.owner() == ClassId::Graphics {
            self.validate_screen_graphics(receiver, context)?;
            return self.graphics_text(call, receiver, args);
        }
        let spec =
            read_font(&self.objects[receiver]).ok_or(ExecutionError::UnsupportedClassOperation)?;
        let font = spec.bitmap();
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

    fn font_object(&mut self, spec: FontSpec) -> Result<Value, LcduiFault> {
        if let Some(object) = self
            .objects
            .iter()
            .find(|object| read_font(object) == Some(spec))
        {
            return Ok(Value::Object(object.id));
        }
        self.reserve_lcdui_object()?;
        Ok(self.commit_lcdui_object(ClassId::Font, ObjectBody::Font(spec)))
    }

    fn graphics_text(
        &mut self,
        call: TextCall,
        receiver: usize,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        let ObjectBody::Graphics {
            target,
            state,
            font,
        } = &self.objects[receiver].body
        else {
            unreachable!("validated Graphics");
        };
        match call {
            TextCall::GetFont => {
                return match font {
                    Some(id) => Ok(Some(Value::Object(*id))),
                    None => self.font_object(FontSpec::default()).map(Some),
                }
            }
            TextCall::SetFont => {
                let font_id = if args[0] == Value::Null {
                    None
                } else {
                    Some(self.objects[self.lcdui_index(args[0], ClassId::Font)?].id)
                };
                let ObjectBody::Graphics { font, .. } = &mut self.objects[receiver].body else {
                    unreachable!("validated Graphics");
                };
                *font = font_id;
                return Ok(None);
            }
            _ => {}
        }

        let spec = match font {
            None => FontSpec::default(),
            Some(id) => heap_object(&self.objects, *id)
                .and_then(read_font)
                .ok_or(ExecutionError::UnsupportedClassOperation)?,
        };
        let bitmap = spec.bitmap();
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
        let mut state = state.clone();
        let image = match target {
            GraphicsTarget::Image(id) => {
                Some(self.lcdui_index(Value::Object(*id), ClassId::Image)?)
            }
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
        if let Some(image) = image {
            let (image, source) = if let Some(source) = source {
                let (image, source) = distinct_objects_mut(&mut self.objects, image, source);
                (image, Some(&*source))
            } else {
                (&mut self.objects[image], None)
            };
            let ObjectBody::Image(image) = &mut image.body else {
                unreachable!("validated image");
            };
            let graphics = image
                .bind_graphics(&mut state)
                .map_err(lcdui::graphics_error)?;
            let units = source.map(text_units).unwrap_or(&character);
            draw(graphics, &units[selection])?;
        } else {
            let units = source
                .map(|i| text_units(&self.objects[i]))
                .unwrap_or(&character);
            self.ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .draw_screen_text(
                    self.renderer_3d.as_deref_mut(),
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

#[cfg(all(test, feature = "legacy-checkpoint"))]
mod tests {
    use super::*;
    use crate::surface::Surface;

    #[test]
    fn font_checkpoints_reject_invalid_specs_and_graphics_references() {
        for raw in [[3, 0, 0], [0, 8, 0], [0, 0, 9]] {
            assert_eq!(
                FontSpec::decode(&mut CheckpointReader::new(&raw)),
                Err(CheckpointError::InvalidObjectGraph)
            );
        }
        let object = ObjectRecord {
            id: ObjectId(3),
            class: ClassId::Graphics,
            body: ObjectBody::Graphics {
                target: GraphicsTarget::Screen {
                    canvas: ObjectId(1),
                    lease: 1,
                },
                state: GraphicsState::new(&Surface::new(1, 1, 0).unwrap()),
                font: Some(ObjectId(2)),
            },
            construction_complete: true,
            throwable_trace: None,
        };
        let wrong_font = ObjectRecord {
            id: ObjectId(2),
            class: ClassId::Object,
            body: ObjectBody::Instance(Vec::new()),
            construction_complete: true,
            throwable_trace: None,
        };
        assert_eq!(
            lcdui::validate_body(
                &object,
                &[wrong_font],
                &mut 0,
                MidletHeapLimits::default().image_bytes,
                true,
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }
}
