// SPDX-License-Identifier: GPL-3.0-only

use crate::classfile::{parse_class, Attribute, Constant};

use super::*;
use crate::execution::vm::{ClassId, ReturnType, ValueType};

#[test]
fn legacy_stack_map_compares_interface_references_without_asserting_a_concrete_type() {
    let mut class = parse_class(include_bytes!(
        "../../../../../../../tests/fixtures/compiled/FloatExecutionProof.class"
    ))
    .unwrap();
    let environment = ClassEnvironment::test_environment();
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
        (b"java/lang/Runnable".as_slice(), Ok(())),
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
        let frames = decode(&info, &method, &class, &environment, false).unwrap();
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
        "../../../../../../../tests/fixtures/compiled/FloatExecutionProof.class"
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
        "../../../../../../../tests/fixtures/compiled/FloatExecutionProof.class"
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
    let valid_frames = decode(&valid_info, &method, &class, &environment, false).unwrap();
    assert_eq!(
        valid_frames[0].locals,
        vec![Some(VerificationValue::Reference(ClassId::Object)), None]
    );
    assert!(method
        .validate_with_environment(&[], &[], &environment, &[], &valid_frames)
        .is_ok());

    // Frame at pc 4 with 0 declared locals marks live local 0 as Top -> must reject.
    let invalid_info = [0, 1, 0, 4, 0, 0, 0, 0];
    let invalid_frames = decode(&invalid_info, &method, &class, &environment, false).unwrap();
    assert_eq!(
        method
            .validate_with_environment(&[], &[], &environment, &[], &invalid_frames)
            .map_err(|err| err.kind),
        Err(PrepareErrorKind::StackMapTypeMismatch)
    );
}
