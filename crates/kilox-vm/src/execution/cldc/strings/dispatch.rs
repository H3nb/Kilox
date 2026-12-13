// SPDX-License-Identifier: GPL-3.0-only
use super::binding::{StringCall, StringConstructor};
use super::charset::{
    decode_bytes_with_charset, encode_units_with_charset, parse_charset, Charset,
};
use super::{integer, StringFault, MAX_STRING_BYTES};
use crate::class_library::string::{JavaString, StringChange, StringError};
use crate::execution::vm::{
    distinct_objects_mut, heap_object, heap_object_mut, object_index, ClassId, ExecutionError,
    IntMachine, ObjectBody, ObjectId, ObjectRecord, Value,
};

impl IntMachine {
    pub fn string_value(&self, value: Value) -> Result<&JavaString, StringFault> {
        if value == Value::Null {
            return Err(StringFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = value else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        match heap_object(&self.objects, id) {
            Some(ObjectRecord {
                class: ClassId::String,
                construction_complete: true,
                body: ObjectBody::String { value, .. },
                ..
            }) => Ok(value),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }
    pub fn string_budget(&self, bytes: usize) -> Result<(), StringFault> {
        if self
            .string_bytes
            .checked_add(bytes)
            .is_none_or(|n| n > MAX_STRING_BYTES)
        {
            return Err(ExecutionError::StringLimitExceeded.into());
        }
        Ok(())
    }
    pub fn canonical_string(&self, units: &[u16]) -> Option<ObjectId> {
        self.objects.iter().find_map(|o| match &o.body {
            ObjectBody::String {
                value,
                interned: true,
            } if value.as_units() == units => Some(o.id),
            _ => None,
        })
    }
    pub fn allocate_string(
        &mut self,
        value: JavaString,
        interned: bool,
    ) -> Result<ObjectId, StringFault> {
        let bytes = value.as_units().len() * 2;
        self.string_budget(bytes)?;
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class: ClassId::String,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::String { value, interned },
        })?;
        Ok(id)
    }
    pub fn initialize_string(
        &mut self,
        current: usize,
        constructor: StringConstructor,
    ) -> Result<(), StringFault> {
        let receiver = self.frames[current]
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let value = match constructor {
            StringConstructor::Empty => JavaString::empty(),
            StringConstructor::Copy => {
                let source = self
                    .frame_local(current, 1)
                    .ok_or(ExecutionError::InvalidConstructorState)?;
                let units = self.string_value(source)?.as_units();
                self.string_budget(units.len() * 2)?;
                JavaString::from_units(units)?
            }
            StringConstructor::Buffer => {
                let Some(Value::Object(id)) = self.frame_local(current, 1) else {
                    return Err(ExecutionError::InvalidConstructorState.into());
                };
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::String {
                    value,
                    interned: false,
                } = &mut object.body
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                // StringBuffer is final and toString returns a fresh String. Its
                // payload can move into the constructor receiver without a second copy.
                self.string_bytes -= value.as_units().len() * 2;
                std::mem::replace(value, JavaString::empty())
            }
            StringConstructor::Chars | StringConstructor::CharsRange => {
                let arg = self
                    .frame_local(current, 1)
                    .ok_or(ExecutionError::InternalInvariant("char[] argument"))?;
                let range = if constructor == StringConstructor::CharsRange {
                    let Some(Value::Int(offset)) = self.frame_local(current, 2) else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let Some(Value::Int(count)) = self.frame_local(current, 3) else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    Some((offset, count))
                } else {
                    None
                };
                self.copy_string_chars(arg, range)?
            }
            StringConstructor::Bytes
            | StringConstructor::BytesRange
            | StringConstructor::BytesCharset
            | StringConstructor::BytesRangeCharset => {
                let arg = self
                    .frame_local(current, 1)
                    .ok_or(ExecutionError::InternalInvariant("byte[] argument"))?;
                if arg == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let Value::Object(id) = arg else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let charset_arg = match constructor {
                    StringConstructor::BytesCharset => Some(
                        self.frame_local(current, 2)
                            .ok_or(ExecutionError::InternalInvariant("encoding arg"))?,
                    ),
                    StringConstructor::BytesRangeCharset => Some(
                        self.frame_local(current, 4)
                            .ok_or(ExecutionError::InternalInvariant("encoding arg"))?,
                    ),
                    _ => None,
                };
                let charset = if let Some(enc_val) = charset_arg {
                    let enc_str = self.string_value(enc_val)?;
                    Some(parse_charset(enc_str.as_units()).ok_or_else(|| {
                        let ex = self
                            .program
                            .class_environment
                            .id_for_name(b"java/io/UnsupportedEncodingException")
                            .unwrap_or(ClassId::IoException);
                        StringFault::Guest(ex)
                    })?)
                } else {
                    None
                };
                let bytes = self
                    .byte_array(id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let bytes = if matches!(
                    constructor,
                    StringConstructor::BytesRange | StringConstructor::BytesRangeCharset
                ) {
                    let Some(Value::Int(offset)) = self.frame_local(current, 2) else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let Some(Value::Int(count)) = self.frame_local(current, 3) else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let offset =
                        usize::try_from(offset).map_err(|_| StringError::IndexOutOfBounds)?;
                    let count =
                        usize::try_from(count).map_err(|_| StringError::IndexOutOfBounds)?;
                    bytes
                        .get(offset..)
                        .and_then(|tail| tail.get(..count))
                        .ok_or(StringError::IndexOutOfBounds)?
                } else {
                    bytes
                };
                match charset {
                    None | Some(Charset::Iso88591) => {
                        // CLDC 1.1 default encoding. Kilox uses ISO-8859-1.
                        self.string_budget(bytes.len() * 2)?;
                        JavaString::from_latin1(bytes)?
                    }
                    Some(enc) => {
                        let units = decode_bytes_with_charset(bytes, enc);
                        self.string_budget(units.len() * 2)?;
                        JavaString::from_owned_units(units)?
                    }
                }
            }
        };
        let bytes = value.as_units().len() * 2;
        self.string_budget(bytes)?;
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if object.class != ClassId::String || object.construction_complete {
            return Err(ExecutionError::InvalidConstructorState.into());
        }
        self.string_bytes = self.string_bytes - object.string_bytes() + bytes;
        object.body = ObjectBody::String {
            value,
            interned: false,
        };
        Ok(())
    }

    fn copy_string_chars(
        &self,
        array: Value,
        range: Option<(i32, i32)>,
    ) -> Result<JavaString, StringFault> {
        if array == Value::Null {
            return Err(StringFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = array else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let units = self
            .char_array(id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let (offset, count) = range.unwrap_or((0, units.len() as i32));
        if offset < 0
            || count < 0
            || offset as usize > units.len()
            || count as usize > units.len() - offset as usize
        {
            return Err(StringError::IndexOutOfBounds.into());
        }
        self.string_budget(count as usize * 2)?;
        Ok(JavaString::from_units_range(units, offset, count)?)
    }
    pub fn call_string(
        &mut self,
        call: StringCall,
        args: &[Value],
    ) -> Result<Option<Value>, StringFault> {
        if call.is_static() {
            let value = match call {
                StringCall::BooleanValue => {
                    let text: &[u8] = if integer(args[0]) & 1 != 0 {
                        b"true"
                    } else {
                        b"false"
                    };
                    self.string_budget(text.len() * 2)?;
                    JavaString::from_modified_utf8(text)?
                }
                StringCall::CharValue => {
                    self.string_budget(2)?;
                    JavaString::from_units(&[integer(args[0]) as u16])?
                }
                StringCall::CharsValue => self.copy_string_chars(args[0], None)?,
                StringCall::CharsRangeValue => {
                    self.copy_string_chars(args[0], Some((integer(args[1]), integer(args[2]))))?
                }
                StringCall::IntValue => {
                    return self
                        .format_integral(i64::from(integer(args[0])), 10)
                        .map(Some)
                }
                StringCall::LongValue => {
                    let Value::Long(value) = args[0] else {
                        unreachable!("verified long argument");
                    };
                    return self.format_integral(value, 10).map(Some);
                }
                _ => unreachable!(),
            };
            let id = self.allocate_string(value, false)?;
            return Ok(Some(Value::Object(id)));
        }
        let receiver = args[0];
        let source = self.string_value(receiver)?;
        let new_value = match call {
            StringCall::Length => return Ok(Some(Value::Int(source.length()))),
            StringCall::CharAt => {
                return Ok(Some(Value::Int(i32::from(
                    source.char_at(integer(args[1]))?,
                ))))
            }
            StringCall::HashCode => return Ok(Some(Value::Int(source.hash_code()))),
            StringCall::Equals => {
                return Ok(Some(Value::Int(i32::from(
                    self.string_value(args[1]).is_ok_and(|v| v == source),
                ))))
            }
            StringCall::EqualsIgnoreCase => {
                let equal = args[1] != Value::Null
                    && source.equals_ignore_case(self.string_value(args[1])?);
                return Ok(Some(Value::Int(i32::from(equal))));
            }
            StringCall::Case(conversion) => {
                if source
                    .as_units()
                    .iter()
                    .all(|&unit| conversion.map(unit) == unit)
                {
                    return Ok(Some(receiver));
                }
                self.string_budget(source.as_units().len() * 2)?;
                StringChange::New(source.convert_case(conversion)?)
            }
            StringCall::CompareTo => {
                return Ok(Some(Value::Int(
                    source.compare_to(self.string_value(args[1])?),
                )))
            }
            StringCall::RegionMatches => {
                let other = self.string_value(args[3])?;
                return Ok(Some(Value::Int(i32::from(source.region_matches(
                    integer(args[1]) & 1 != 0,
                    integer(args[2]),
                    other,
                    integer(args[4]),
                    integer(args[5]),
                )))));
            }
            StringCall::StartsWith | StringCall::StartsWithOffset => {
                return Ok(Some(Value::Int(i32::from(source.starts_with(
                    self.string_value(args[1])?,
                    if call == StringCall::StartsWith {
                        0
                    } else {
                        integer(args[2])
                    },
                )))))
            }
            StringCall::EndsWith => {
                return Ok(Some(Value::Int(i32::from(
                    source.ends_with(self.string_value(args[1])?),
                ))))
            }
            StringCall::ToString => return Ok(Some(receiver)),
            StringCall::Intern => {
                let Value::Object(id) = receiver else {
                    unreachable!()
                };
                if let Some(canonical) = self.canonical_string(source.as_units()) {
                    return Ok(Some(Value::Object(canonical)));
                }
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::String { interned, .. } = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                *interned = true;
                return Ok(Some(receiver));
            }
            StringCall::Substring | StringCall::SubstringRange => {
                let begin = integer(args[1]);
                let end = if call == StringCall::Substring {
                    source.length()
                } else {
                    integer(args[2])
                };
                if begin < 0 || end < begin || end > source.length() {
                    return Err(StringError::IndexOutOfBounds.into());
                }
                self.string_budget((end - begin) as usize * 2)?;
                StringChange::New(source.substring(begin, end)?)
            }
            StringCall::Concat => {
                let argument = self.string_value(args[1])?;
                if argument.length() != 0 {
                    self.string_budget((source.as_units().len() + argument.as_units().len()) * 2)?;
                }
                source.concat(argument)?
            }
            StringCall::Replace => {
                let old = integer(args[1]) as u16;
                let new = integer(args[2]) as u16;
                if !source.as_units().contains(&old) {
                    return Ok(Some(receiver));
                }
                self.string_budget(source.as_units().len() * 2)?;
                source.replace(old, new)?
            }
            StringCall::Trim => {
                let units = source.as_units();
                let start = units.iter().position(|u| *u > 0x20).unwrap_or(units.len());
                let end = units
                    .iter()
                    .rposition(|u| *u > 0x20)
                    .map_or(start, |i| i + 1);
                if start != 0 || end != units.len() {
                    self.string_budget((end - start) * 2)?;
                }
                source.trim()?
            }
            StringCall::ToCharArray => {
                let length = source.length();
                let id = self.allocate_array(ClassId::CharArray, length as usize)?;
                let Value::Object(source_id) = receiver else {
                    unreachable!()
                };
                let a = object_index(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::CharArray(units)) =
                    (&source.body, &mut destination.body)
                else {
                    unreachable!()
                };
                units.copy_from_slice(value.as_units());
                return Ok(Some(Value::Object(id)));
            }
            StringCall::GetBytesCharset => {
                let enc_str = self.string_value(args[1])?;
                let charset = parse_charset(enc_str.as_units()).ok_or_else(|| {
                    let ex = self
                        .program
                        .class_environment
                        .id_for_name(b"java/io/UnsupportedEncodingException")
                        .unwrap_or(ClassId::IoException);
                    StringFault::Guest(ex)
                })?;
                let encoded =
                    encode_units_with_charset(self.string_value(receiver)?.as_units(), charset);
                let id = self.allocate_array(ClassId::ByteArray, encoded.len())?;
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::ByteArray(bytes) = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                for (dst, src) in bytes.iter_mut().zip(encoded) {
                    *dst = src as i8;
                }
                return Ok(Some(Value::Object(id)));
            }
            StringCall::GetBytes => {
                let length = source.latin1_bytes().count();
                let id = self.allocate_array(ClassId::ByteArray, length)?;
                let Value::Object(source_id) = receiver else {
                    unreachable!()
                };
                let a = object_index(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::ByteArray(bytes)) =
                    (&source.body, &mut destination.body)
                else {
                    unreachable!()
                };
                for (destination, byte) in bytes.iter_mut().zip(value.latin1_bytes()) {
                    *destination = byte;
                }
                return Ok(Some(Value::Object(id)));
            }
            StringCall::IndexOfChar | StringCall::IndexOfCharFrom => {
                let from = if call == StringCall::IndexOfCharFrom {
                    integer(args[2])
                } else {
                    0
                };
                return Ok(Some(Value::Int(
                    source.index_of_char(integer(args[1]), from),
                )));
            }
            StringCall::IndexOfString | StringCall::IndexOfStringFrom => {
                let needle = self.string_value(args[1])?;
                let from = if call == StringCall::IndexOfStringFrom {
                    integer(args[2])
                } else {
                    0
                };
                // The backend keeps its clamped helper behavior; the guest
                // predicate has no candidate position when from exceeds length.
                if call == StringCall::IndexOfStringFrom && from > source.length() {
                    return Ok(Some(Value::Int(-1)));
                }
                return Ok(Some(Value::Int(source.index_of(needle, from)?)));
            }
            StringCall::LastIndexOfChar | StringCall::LastIndexOfCharFrom => {
                let from = if call == StringCall::LastIndexOfCharFrom {
                    integer(args[2])
                } else {
                    source.length() - 1
                };
                return Ok(Some(Value::Int(
                    source.last_index_of_char(integer(args[1]), from),
                )));
            }
            StringCall::GetChars => {
                if args[3] == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let (Value::Object(a), Value::Object(b)) = (receiver, args[3]) else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let a = object_index(&self.objects, a).ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, b).ok_or(ExecutionError::InvalidHeapState)?;
                if a == b {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::CharArray(units)) =
                    (&source.body, &mut destination.body)
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                value.get_chars(integer(args[1]), integer(args[2]), units, integer(args[4]))?;
                return Ok(None);
            }
            _ => unreachable!("static String call handled before reading the receiver"),
        };
        Ok(Some(match new_value {
            StringChange::Unchanged => receiver,
            StringChange::New(value) => Value::Object(self.allocate_string(value, false)?),
        }))
    }
}
