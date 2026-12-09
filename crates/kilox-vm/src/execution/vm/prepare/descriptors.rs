// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub(in crate::execution) fn check_reference_method(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    guest_name: &[u8],
) -> Result<ReferenceMethodShape, PrepareError> {
    const ACC_STATIC: u16 = 0x0008;
    const ACC_SYNCHRONIZED_NATIVE_ABSTRACT: u16 = 0x0020 | 0x0100 | 0x0400;
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(name, 0)?;
    if member.access_flags & ACC_STATIC == 0
        || member.access_flags & ACC_SYNCHRONIZED_NATIVE_ABSTRACT != 0
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires the selected static method shape"),
        ));
    }
    let descriptor = class.utf8_bytes(member.descriptor_index).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("invalid method descriptor"),
        )
    })?;
    let signature = parse_reference_descriptor(descriptor, guest_name).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("descriptor outside reference subset"),
        )
    })?;
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if code.exceptions.len() > MAX_EXCEPTION_HANDLERS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(None);
            continue;
        }
        let catch_name =
            referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let catch_class = class_id_for_name(catch_name, guest_name).ok_or_else(|| {
            error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            )
        })?;
        if catch_class == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !is_throwable_class(catch_class) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            ));
        }
        catch_classes.push(Some(catch_class));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok((signature.0, signature.1, catch_classes))
}
pub(in crate::execution) fn check_native_hook(
    member: &Member<'_>,
    name: &[u8],
    descriptor: &[u8],
) -> Result<HostOperation, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;
    const ACC_STRICT: u16 = 0x0800;
    const VISIBILITY: u16 = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;

    if (member.access_flags & VISIBILITY).count_ones() > 1
        || (member.access_flags & ACC_ABSTRACT != 0
            && member.access_flags
                & (ACC_PRIVATE
                    | ACC_STATIC
                    | ACC_FINAL
                    | ACC_SYNCHRONIZED
                    | ACC_NATIVE
                    | ACC_STRICT)
                != 0)
    {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    if member.code.is_some() {
        return Err(error(0, PrepareErrorKind::InvalidNativeMethod));
    }
    let operation = match name {
        b"hostEcho" => HostOperation::Echo,
        b"unsupportedResource" => HostOperation::UnsupportedResource,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedNativeMethod("native symbol outside host subset"),
            ));
        }
    };
    if descriptor != b"(I)I" {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("native descriptor outside host subset"),
        ));
    }
    let required = ACC_STATIC | ACC_NATIVE;
    let assigned = VISIBILITY
        | ACC_STATIC
        | ACC_FINAL
        | ACC_SYNCHRONIZED
        | ACC_NATIVE
        | ACC_ABSTRACT
        | ACC_STRICT;
    if member.access_flags & assigned != required {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset"),
        ));
    }
    Ok(operation)
}

pub(in crate::execution) fn parse_reference_descriptor(
    signature: &[u8],
    guest_name: &[u8],
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut slots = 0;
    let mut at = 1usize;
    while at < close {
        let parameter = parse_reference_descriptor_type(signature, &mut at, close, guest_name)?;
        slots += parameter.local_slots();
        if slots > MAX_PARAMETER_SLOTS {
            return None;
        }
        parameters.push(parameter);
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type(
            signature,
            &mut return_at,
            signature.len(),
            guest_name,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

pub(in crate::execution) fn parse_reference_descriptor_in(
    signature: &[u8],
    environment: &ClassEnvironment,
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut slots = 0;
    let mut at = 1usize;
    while at < close {
        let parameter = parse_reference_descriptor_type_in(signature, &mut at, close, environment)?;
        slots += parameter.local_slots();
        if slots > MAX_PARAMETER_SLOTS {
            return None;
        }
        parameters.push(parameter);
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type_in(
            signature,
            &mut return_at,
            signature.len(),
            environment,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

pub(in crate::execution) fn parse_reference_descriptor_type_in(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' | b'B' | b'C' | b'S' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let length = multi_array::descriptor_len(remaining)?;
            let class = environment.id_for_name(remaining.get(..length)?)?;
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            environment
                .id_for_name(class_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(in crate::execution) fn parse_field_descriptor(
    descriptor: &[u8],
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        _ if descriptor.starts_with(b"[") => environment
            .id_for_name(descriptor)
            .map(ValueType::Reference),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            environment
                .id_for_name(&descriptor[1..descriptor.len() - 1])
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(in crate::execution) fn parse_reference_descriptor_type(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    guest_name: &[u8],
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let (class, length) = if remaining.starts_with(b"[Ljava/lang/Object;") {
                (ClassId::ObjectArray, b"[Ljava/lang/Object;".len())
            } else {
                let class = match remaining.get(1)? {
                    b'I' => ClassId::IntArray,
                    b'B' => ClassId::ByteArray,
                    b'Z' => ClassId::BooleanArray,
                    b'C' => ClassId::CharArray,
                    b'S' => ClassId::ShortArray,
                    b'J' => ClassId::LongArray,
                    b'F' => ClassId::FloatArray,
                    b'D' => ClassId::DoubleArray,
                    _ => return None,
                };
                (class, 2)
            };
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            class_id_for_name(class_name, guest_name).map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(in crate::execution) fn parse_guest_field_descriptor(
    descriptor: &[u8],
    guest_name: &[u8],
) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        b"[I" => Some(ValueType::Reference(ClassId::IntArray)),
        b"[B" => Some(ValueType::Reference(ClassId::ByteArray)),
        b"[Z" => Some(ValueType::Reference(ClassId::BooleanArray)),
        b"[C" => Some(ValueType::Reference(ClassId::CharArray)),
        b"[S" => Some(ValueType::Reference(ClassId::ShortArray)),
        b"[J" => Some(ValueType::Reference(ClassId::LongArray)),
        b"[F" => Some(ValueType::Reference(ClassId::FloatArray)),
        b"[D" => Some(ValueType::Reference(ClassId::DoubleArray)),
        b"[Ljava/lang/Object;" => Some(ValueType::Reference(ClassId::ObjectArray)),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            class_id_for_name(&descriptor[1..descriptor.len() - 1], guest_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(in crate::execution) fn referenced_class_name<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<&'bytes [u8], PrepareError> {
    let Some(Constant::Class { name_index }) = class.constant_pool.get(cp_index as usize) else {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    };
    class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))
}

pub(in crate::execution) type MethodReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);
pub(in crate::execution) type FieldReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);

pub(in crate::execution) fn method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<MethodReference<'bytes>, PrepareError> {
    let Some(Constant::Methodref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok((owner, name, descriptor))
}

pub(in crate::execution) fn field_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<FieldReference<'bytes>, PrepareError> {
    let Some(Constant::Fieldref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)
        .map_err(|_| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    Ok((owner, name, descriptor))
}

pub(in crate::execution) fn check_guest_constructor(
    class: &ClassFile<'_>,
    member: &Member<'_>,
) -> Result<(), PrepareError> {
    if class.utf8_bytes(member.name_index) != Some(b"<init>".as_slice())
        || class.utf8_bytes(member.descriptor_index) != Some(b"()V".as_slice())
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("only guest <init>()V is supported"),
        ));
    }
    if member.access_flags != 0x0001 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("guest constructor must be public and concrete"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("guest constructor handlers unsupported"),
        ));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum MethodNameKind {
    Ordinary,
    Constructor,
    ClassInitializer,
}

// This is a deliberately narrow executable-admission boundary, not a
// substitute for the class-file verifier or CLDC preverification.
pub(in crate::execution) fn check_class_admission(
    class: &ClassFile<'_>,
) -> Result<(), PrepareError> {
    const ACC_FINAL: u16 = 0x0010;
    const ACC_INTERFACE: u16 = 0x0200;
    const ACC_ABSTRACT: u16 = 0x0400;
    if class.access_flags & (ACC_FINAL | ACC_ABSTRACT) == (ACC_FINAL | ACC_ABSTRACT) {
        return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
    }
    if class.access_flags & ACC_INTERFACE != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("interface class unsupported"),
        ));
    }
    Ok(())
}

pub(in crate::execution) fn field_constant_value(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    descriptor: &[u8],
    is_static: bool,
    string_literals: &mut Vec<JavaString>,
) -> Result<Option<FieldConstantValue>, PrepareError> {
    let mut attributes = member
        .attributes
        .iter()
        .filter(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue"));
    let Some(attribute) = attributes.next() else {
        return Ok(None);
    };
    let invalid = || error(0, PrepareErrorKind::InvalidConstantReference);
    let index = <[u8; 2]>::try_from(attribute.info).map_err(|_| invalid())?;
    if attributes.next().is_some() {
        return Err(invalid());
    }
    if !is_static {
        return Ok(None);
    }
    let constant = class
        .constant_pool
        .get(usize::from(u16::from_be_bytes(index)));
    let value = match (descriptor, constant) {
        (b"I" | b"Z" | b"B" | b"C" | b"S", Some(Constant::Integer(value))) => {
            FieldConstantValue::Primitive(Value::Int(*value))
        }
        (b"J", Some(Constant::Long(value))) => FieldConstantValue::Primitive(Value::Long(*value)),
        (b"F", Some(Constant::Float(bits))) => FieldConstantValue::Primitive(Value::Float(*bits)),
        (b"D", Some(Constant::Double(bits))) => FieldConstantValue::Primitive(Value::Double(*bits)),
        (b"Ljava/lang/String;", Some(Constant::String { .. })) => {
            let Op::StringLiteral(index) =
                strings::literal(class, u16::from_be_bytes(index), string_literals, 0)?
            else {
                unreachable!("String ConstantValue yields a literal operation")
            };
            FieldConstantValue::StringLiteral(index)
        }
        _ => return Err(invalid()),
    };
    Ok(Some(value))
}
