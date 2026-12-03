// SPDX-License-Identifier: GPL-3.0-only
//! Optional legacy StackMap cross-checks for closed-bundle methods.

use super::{
    error, is_array_class, referenced_class_name, ClassEnvironment, ClassFile, Code, FrameShape,
    MethodProgram, Op, PrepareError, PrepareErrorKind, VerificationValue,
};

pub(super) struct Frame {
    pub(super) position: usize,
    locals: Vec<Option<VerificationValue>>,
    stack: Vec<VerificationValue>,
}

pub(super) fn attribute<'a>(
    class: &ClassFile<'a>,
    code: &Code<'a>,
) -> Result<Option<&'a [u8]>, PrepareError> {
    let mut map = None;
    for attribute in &code.attributes {
        if class.utf8_bytes(attribute.name_index) != Some(b"StackMap") {
            // JVMS 2nd ed. §4.7. A bounded attribute that we do not use is
            // opaque, including later StackMapTable metadata.
            continue;
        }
        if map.replace(attribute.info).is_some() {
            return Err(invalid(0));
        }
    }
    Ok(map)
}

pub(super) fn decode(
    info: &[u8],
    method: &MethodProgram,
    class: &ClassFile<'_>,
    environment: &ClassEnvironment,
) -> Result<Vec<Frame>, PrepareError> {
    let mut reader = Reader {
        info,
        method,
        class,
        environment,
    };
    let count = usize::from(reader.word(0)?);
    if count > method.instructions.len() || count > reader.info.len() / 6 {
        return Err(invalid(0));
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let mut previous_pc = None;
    for _ in 0..count {
        let pc = usize::from(reader.word(0)?);
        if previous_pc.is_some_and(|previous| pc <= previous) {
            return Err(invalid(pc));
        }
        previous_pc = Some(pc);
        let position = method
            .instructions
            .binary_search_by_key(&pc, |instruction| instruction.pc)
            .map_err(|_| invalid(pc))?;
        let local_types = reader.types(pc, method.max_locals)?;
        let mut locals = Vec::with_capacity(method.max_locals);
        for value in local_types {
            locals.push(value);
            if value.is_some_and(|value| value.is_wide()) {
                locals.push(Some(VerificationValue::WideTail));
            }
        }
        locals.resize(method.max_locals, None);
        let stack = reader
            .types(pc, method.max_stack)?
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid(pc))?;
        frames.push(Frame {
            position,
            locals,
            stack,
        });
    }
    if !reader.info.is_empty() {
        return Err(invalid(previous_pc.unwrap_or(0)));
    }
    Ok(frames)
}

pub(super) fn check(
    method: &MethodProgram,
    declared: &[Frame],
    inferred: &[FrameShape],
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    for (declared, inferred) in declared.iter().zip(inferred) {
        let locals_match = inferred
            .locals
            .iter()
            .zip(&declared.locals)
            .enumerate()
            .all(|(slot, (&actual, &expected))| match (actual, expected) {
                (Some(actual), Some(expected)) => matches_type(actual, expected, environment),
                (Some(_), None) => !is_local_live_from(method, declared.position, slot),
                (None, None) => true,
                (None, Some(_)) => false,
            });
        let stack_matches = inferred.stack.len() == declared.stack.len()
            && inferred
                .stack
                .iter()
                .zip(&declared.stack)
                .all(|(&actual, &expected)| matches_type(actual, expected, environment));
        if !locals_match || !stack_matches {
            return Err(error(
                method.instructions[declared.position].pc,
                PrepareErrorKind::StackMapTypeMismatch,
            ));
        }
    }
    Ok(())
}

/// Returns whether `slot` may be read on any reachable path from `start`
/// before being overwritten or returning.
fn is_local_live_from(method: &MethodProgram, start: usize, slot: usize) -> bool {
    let len = method.instructions.len();
    let mut visited = vec![false; len];
    let mut worklist = vec![start];
    while let Some(pos) = worklist.pop() {
        if pos >= len || visited[pos] {
            continue;
        }
        visited[pos] = true;
        let instruction = &method.instructions[pos];
        // Any exception raised at `pos` transfers control before a local write completes.
        for handler in &method.exception_handlers {
            if instruction.pc >= handler.start_pc
                && instruction.pc < handler.end_pc
                && !visited[handler.handler_index]
            {
                worklist.push(handler.handler_index);
            }
        }
        match instruction.op {
            Op::LoadInt(local)
            | Op::LoadFloat(local)
            | Op::LoadReference(local)
            | Op::Increment(local, _)
                if local == slot =>
            {
                return true;
            }
            Op::LoadLong(local) | Op::LoadDouble(local) if local == slot || local + 1 == slot => {
                return true;
            }
            Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local)
                if local == slot =>
            {
                continue;
            }
            Op::StoreLong(local) | Op::StoreDouble(local) if local == slot || local + 1 == slot => {
                continue;
            }
            _ => {}
        }
        match instruction.op {
            Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
            | Op::Throw => {}
            Op::Goto(target) => worklist.push(target),
            Op::CompareBranch(_, target)
            | Op::ZeroBranch(_, target)
            | Op::ReferenceCompareBranch(_, target)
            | Op::NullBranch(_, target) => {
                worklist.push(target);
                worklist.push(pos + 1);
            }
            Op::Switch(id) => {
                worklist.extend(method.switches[id].targets());
            }
            _ => worklist.push(pos + 1),
        }
    }
    false
}

fn matches_type(
    actual: VerificationValue,
    expected: VerificationValue,
    environment: &ClassEnvironment,
) -> bool {
    use VerificationValue::{Null, Reference};

    match (actual, expected) {
        (Null, Reference(_)) => true,
        (Reference(actual), Reference(expected)) => {
            // Legacy CLDC typechecking treats interface targets like Object
            // for class references. These maps never refine inferred state.
            environment.is_assignable(actual, expected)
                || !is_array_class(actual)
                    && environment
                        .class(expected)
                        .is_some_and(|info| info.is_interface)
        }
        _ => actual == expected,
    }
}

struct Reader<'a, 'method, 'class> {
    info: &'a [u8],
    method: &'method MethodProgram,
    class: &'method ClassFile<'class>,
    environment: &'method ClassEnvironment,
}

impl Reader<'_, '_, '_> {
    fn word(&mut self, pc: usize) -> Result<u16, PrepareError> {
        let (bytes, rest) = self
            .info
            .split_first_chunk::<2>()
            .ok_or_else(|| invalid(pc))?;
        self.info = rest;
        Ok(u16::from_be_bytes(*bytes))
    }

    fn types(
        &mut self,
        pc: usize,
        max_words: usize,
    ) -> Result<Vec<Option<VerificationValue>>, PrepareError> {
        let count = usize::from(self.word(pc)?);
        if count > max_words || count > self.info.len() {
            return Err(invalid(pc));
        }
        let mut types = Vec::with_capacity(count);
        let mut words = count;
        for _ in 0..count {
            let value = self.value(pc)?;
            if value.is_some_and(|value| value.is_wide()) {
                words += 1;
                if words > max_words {
                    return Err(invalid(pc));
                }
            }
            types.push(value);
        }
        Ok(types)
    }

    fn value(&mut self, pc: usize) -> Result<Option<VerificationValue>, PrepareError> {
        let (&tag, rest) = self.info.split_first().ok_or_else(|| invalid(pc))?;
        self.info = rest;
        let value = match tag {
            0 => return Ok(None),
            1 => VerificationValue::Int,
            2 => VerificationValue::Float,
            3 => VerificationValue::Double,
            4 => VerificationValue::Long,
            5 => VerificationValue::Null,
            6 if self.method.constructor => VerificationValue::UninitializedThis(self.method.owner),
            7 => {
                let index = self.word(pc)?;
                let name = referenced_class_name(self.class, index, pc).map_err(|_| invalid(pc))?;
                let class = self.environment.id_for_name(name).ok_or_else(|| {
                    error(
                        pc,
                        PrepareErrorKind::UnsupportedMethod("stack map type outside closed bundle"),
                    )
                })?;
                VerificationValue::Reference(class)
            }
            8 => {
                let site = usize::from(self.word(pc)?);
                let position = self
                    .method
                    .instructions
                    .binary_search_by_key(&site, |instruction| instruction.pc)
                    .map_err(|_| invalid(pc))?;
                let Op::AllocateObject(class) = self.method.instructions[position].op else {
                    return Err(invalid(pc));
                };
                VerificationValue::Uninitialized { site, class }
            }
            _ => return Err(invalid(pc)),
        };
        Ok(Some(value))
    }
}

fn invalid(pc: usize) -> PrepareError {
    error(pc, PrepareErrorKind::InvalidStackMap)
}

#[cfg(test)]
mod tests {
    use crate::classfile::{parse_class, Attribute, Constant};

    use super::*;
    use crate::execution::{rms_enumeration, ClassId, ReturnType, ValueType};

    #[test]
    fn legacy_stack_map_compares_interface_references_without_asserting_a_concrete_type() {
        let mut class = parse_class(include_bytes!(
            "../../../../tests/fixtures/compiled/FloatExecutionProof.class"
        ))
        .unwrap();
        let mut environment = ClassEnvironment::test_environment();
        let archive = crate::execution::classlib::open().unwrap();
        rms_enumeration::register_classes(&mut environment, &archive).unwrap();
        let code = Code {
            max_stack: 1,
            max_locals: 1,
            instructions: &[0x2a, 0xb0],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            vec![ValueType::Reference(ClassId::Object)],
            ReturnType::Reference(ClassId::Object),
            ClassId::User(0),
            false,
            false,
            true,
        )
        .unwrap();
        for (name, expected) in [
            (
                b"javax/microedition/rms/RecordEnumeration".as_slice(),
                Ok(()),
            ),
            (
                b"java/lang/String".as_slice(),
                Err(PrepareErrorKind::StackMapTypeMismatch),
            ),
        ] {
            let name_index = u16::try_from(class.constant_pool.len()).unwrap();
            class.constant_pool.push(Constant::Utf8(name));
            class.constant_pool.push(Constant::Class { name_index });
            let [high, low] = (name_index + 1).to_be_bytes();
            let info = [0, 1, 0, 1, 0, 1, 7, high, low, 0, 1, 7, high, low];
            let frames = decode(&info, &method, &class, &environment).unwrap();
            assert_eq!(
                method
                    .validate_with_environment(&[], &[], &environment, &[], &frames)
                    .map_err(|error| error.kind),
                expected,
            );
        }
    }

    #[test]
    fn extracts_only_legacy_stack_map_and_rejects_duplicates() {
        let mut class = parse_class(include_bytes!(
            "../../../../tests/fixtures/compiled/FloatExecutionProof.class"
        ))
        .unwrap();
        let name = |class: &mut ClassFile<'_>, name: &'static [u8]| {
            let index = class.constant_pool.len().try_into().unwrap();
            class.constant_pool.push(Constant::Utf8(name));
            index
        };
        let lines = name(&mut class, b"LineNumberTable");
        let modern = name(&mut class, b"StackMapTable");
        let legacy = name(&mut class, b"StackMap");
        let mut code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &[0x03, 0xac],
            exceptions: Vec::new(),
            attributes: vec![
                Attribute {
                    name_index: lines,
                    info_offset: 0,
                    info: &[0, 1, 0, 0, 0, 23],
                },
                Attribute {
                    name_index: modern,
                    info_offset: 0,
                    info: &[0, 0],
                },
            ],
        };
        assert_eq!(attribute(&class, &code), Ok(None));

        let map = Attribute {
            name_index: legacy,
            info_offset: 0,
            info: &[0, 0],
        };
        code.attributes.push(map.clone());
        assert_eq!(attribute(&class, &code), Ok(Some([0, 0].as_slice())));
        code.attributes.push(map);
        assert_eq!(attribute(&class, &code), Err(invalid(0)));
    }

    #[test]
    fn legacy_stack_map_accepts_dead_trailing_locals_and_rejects_live_top() {
        let mut class = parse_class(include_bytes!(
            "../../../../tests/fixtures/compiled/FloatExecutionProof.class"
        ))
        .unwrap();
        let environment = ClassEnvironment::test_environment();
        let code = Code {
            max_stack: 1,
            max_locals: 2,
            // 0: iload_1; 1: ifeq +3 (offset 4); 4: aload_0; 5: areturn
            instructions: &[0x1b, 0x99, 0x00, 0x03, 0x2a, 0xb0],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            vec![ValueType::Reference(ClassId::Object), ValueType::Int],
            ReturnType::Reference(ClassId::Object),
            ClassId::User(0),
            false,
            false,
            true,
        )
        .unwrap();

        let name_index = u16::try_from(class.constant_pool.len()).unwrap();
        class
            .constant_pool
            .push(Constant::Utf8(b"java/lang/Object"));
        class.constant_pool.push(Constant::Class { name_index });
        let [high, low] = (name_index + 1).to_be_bytes();

        // Frame at pc 4 declares live local 0 (Object) and omits dead trailing local 1.
        let valid_info = [0, 1, 0, 4, 0, 1, 7, high, low, 0, 0];
        let valid_frames = decode(&valid_info, &method, &class, &environment).unwrap();
        assert_eq!(
            valid_frames[0].locals,
            vec![Some(VerificationValue::Reference(ClassId::Object)), None]
        );
        assert!(method
            .validate_with_environment(&[], &[], &environment, &[], &valid_frames)
            .is_ok());

        // Frame at pc 4 with 0 declared locals marks live local 0 as Top -> must reject.
        let invalid_info = [0, 1, 0, 4, 0, 0, 0, 0];
        let invalid_frames = decode(&invalid_info, &method, &class, &environment).unwrap();
        assert_eq!(
            method
                .validate_with_environment(&[], &[], &environment, &[], &invalid_frames)
                .map_err(|err| err.kind),
            Err(PrepareErrorKind::StackMapTypeMismatch)
        );
    }
}
