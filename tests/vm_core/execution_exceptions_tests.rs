// SPDX-License-Identifier: GPL-3.0-only
//! WP02: original Java 1.4 class -> checked integer subset -> VM-owned frame.
//! Not CLDC verification: fixtures have no legacy StackMap preverification.

use kilox::classfile::{parse_class, Constant, ParseErrorKind};
use kilox::execution::{IntMachine, IntProgram, PrepareError, PrepareErrorKind, Step, Value};

const THROWABLE_IDENTITY: &[u8] = include_bytes!("../fixtures/compiled/ThrowableIdentity.class");
const EXCEPTION_IDENTITY: &[u8] = include_bytes!("../fixtures/compiled/ExceptionIdentity.class");

use super::execution_tests::*;

#[test]
fn original_throwable_identity_preserves_aliases_and_null_through_helpers() {
    let class = parse_class(THROWABLE_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.object_count(), 0);
    assert_eq!(vm.run(256), Some(0));
    assert_eq!(vm.object_count(), 2);
    assert_eq!(vm.result(), Some(0));
}

#[test]
fn original_exception_identity_catches_local_and_rethrown_objects() {
    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    assert_eq!(vm.run(200), Some(0));
    assert_eq!(vm.result(), Some(0));
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.uncaught_exception(), None);
}

#[test]
fn object_typed_rethrow_helper_is_rejected_before_machine_creation() {
    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let object_descriptor_index = class.constant_pool.len() as u16;
    class
        .constant_pool
        .push(Constant::Utf8(b"(Ljava/lang/Object;)V"));

    let rethrow_member_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"rethrow"))
        .unwrap();
    class.methods[rethrow_member_index].descriptor_index = object_descriptor_index;

    let rethrow_name_and_type_index = class
        .constant_pool
        .iter()
        .find_map(|constant| {
            let Constant::Methodref {
                class_index,
                name_and_type_index,
            } = constant
            else {
                return None;
            };
            let Constant::Class { name_index } = class.constant_pool.get(*class_index as usize)?
            else {
                return None;
            };
            let Constant::NameAndType {
                name_index: method_name,
                ..
            } = class.constant_pool.get(*name_and_type_index as usize)?
            else {
                return None;
            };
            (class.utf8_bytes(*name_index) == Some(b"ExceptionIdentity")
                && class.utf8_bytes(*method_name) == Some(b"rethrow"))
            .then_some(*name_and_type_index)
        })
        .unwrap();
    let rethrow_name_index = match &class.constant_pool[rethrow_name_and_type_index as usize] {
        Constant::NameAndType { name_index, .. } => *name_index,
        _ => unreachable!("rethrow reference uses a name-and-type constant"),
    };
    class.constant_pool[rethrow_name_and_type_index as usize] = Constant::NameAndType {
        name_index: rethrow_name_index,
        descriptor_index: object_descriptor_index,
    };

    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 1,
            kind: PrepareErrorKind::TypeMismatch,
        }
    );
}

#[test]
fn exception_handler_keeps_object_identity_and_creation_trace_across_call_frames() {
    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(9) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(9));
    let Value::Object(thrown) = vm.frames()[0].locals()[0].unwrap() else {
        panic!("expected Throwable local before its first throw");
    };
    let creation_trace = vm.throwable_trace(thrown).unwrap().to_vec();
    assert_eq!(vm.step(), Step::Advanced { next_pc: 10 });
    assert_eq!(vm.operand_stack(), &[Value::Object(thrown)]);
    assert_eq!(vm.frames()[0].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(19) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(19));
    assert!(matches!(vm.step(), Step::Advanced { .. }));
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.frame_pc(0), Some(22));
    assert_eq!(vm.frame_pc(1), Some(0));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(vm.frames()[1].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 24 });
    assert_eq!(vm.frames().len(), 1);
    assert_eq!(vm.frame_pc(0), Some(24));
    assert_eq!(vm.operand_stack(), &[Value::Object(thrown)]);
    assert_eq!(vm.frames()[0].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));

    assert_eq!(vm.run(100), Some(0));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));
}

#[test]
fn exception_table_order_and_pc_range_boundaries_are_honored() {
    let catch_all = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, 0);
    let class = parse_class(&catch_all).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    let inclusive_start = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 0, 9);
    let class = parse_class(&inclusive_start).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    let exclusive_end = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 1, 9);
    let class = parse_class(&exclusive_end).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(100), None);
    assert!(vm.uncaught_exception().is_some());

    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let code_len = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap()
        .code
        .as_ref()
        .unwrap()
        .instructions
        .len() as u16;
    let end_at_code_length = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 1, code_len);
    let class = parse_class(&end_at_code_length).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    // Give the second row the first row's range and an alternate result handler.
    let duplicate = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 0, 8);
    let duplicate = replace_handler_field(&duplicate, b"evaluate", 1, 1, 10);
    let duplicate = replace_handler_field(&duplicate, b"evaluate", 1, 2, 24);
    let duplicate = replace_code_byte(&duplicate, b"evaluate", 13, 0xa6);
    let class = parse_class(&duplicate).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(1));

    let reversed = swap_exception_handlers(&duplicate, b"evaluate", 0, 1);
    let class = parse_class(&reversed).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));
}

#[test]
fn exception_table_rejects_invalid_boundaries_types_and_excess_entries() {
    // The end lies in the invokestatic operand bytes rather than at an opcode.
    let invalid_end = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 1, 21);
    let class = parse_class(&invalid_end).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 21,
            kind: PrepareErrorKind::InvalidExceptionHandler,
        }
    );

    let invalid_target = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 2, 21);
    let class = parse_class(&invalid_target).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 21,
            kind: PrepareErrorKind::InvalidExceptionHandler,
        }
    );

    let integer_throw = replace_code_byte(EXCEPTION_IDENTITY, b"evaluate", 8, 0x04);
    let class = parse_class(&integer_throw).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 9,
            kind: PrepareErrorKind::TypeMismatch,
        }
    );

    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let object_index = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"java/lang/Object")
            }
            _ => false,
        })
        .unwrap() as u16;
    let object_catch = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, object_index);
    let class = parse_class(&object_catch).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidExceptionHandler
    );

    let guest_class_index = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"ExceptionIdentity")
            }
            _ => false,
        })
        .unwrap() as u16;
    let unsupported_catch =
        replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, guest_class_index);
    let class = parse_class(&unsupported_catch).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedExceptionHandler(
            "catch class outside the supported hierarchy"
        )
    );

    let evaluate_name_index = class
        .constant_pool
        .iter()
        .position(|constant| matches!(constant, Constant::Utf8(name) if *name == b"evaluate"))
        .unwrap() as u16;
    let wrong_catch_kind =
        replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, evaluate_name_index);
    assert!(matches!(
        parse_class(&wrong_catch_kind).unwrap_err().kind,
        ParseErrorKind::InvalidReference {
            expected: "Class catch type",
            ..
        }
    ));

    // A handler covering an incomplete constructor whose uninitialized local is
    // live at handler entry is rejected by data-flow verification.
    let protected_constructor = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 0, 4);
    let protected_constructor = replace_handler_field(&protected_constructor, b"evaluate", 0, 1, 7);
    let class = parse_class(&protected_constructor).unwrap();
    assert!(IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").is_err());

    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let entry_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    let template = class.methods[entry_index].code.as_ref().unwrap().exceptions[0].clone();
    {
        let handlers = &mut class.methods[entry_index].code.as_mut().unwrap().exceptions;
        while handlers.len() < 32 {
            handlers.push(template.clone());
        }
    }
    assert!(IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").is_ok());
    class.methods[entry_index]
        .code
        .as_mut()
        .unwrap()
        .exceptions
        .push(template);
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedExceptionHandler("handler count limit")
    );
}

#[test]
fn null_athrow_dispatches_a_guest_npe_to_the_existing_handler() {
    let null_throw = replace_code_byte(EXCEPTION_IDENTITY, b"evaluate", 8, 0x01);
    let class = parse_class(&null_throw).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(9) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(9));
    assert_eq!(vm.operand_stack(), &[Value::Null]);
    let object_count_before = vm.object_count();

    assert_eq!(vm.step(), Step::Advanced { next_pc: 10 });
    let [Value::Object(exception)] = vm.operand_stack() else {
        panic!("the matching handler receives the synthesized NPE");
    };
    assert_eq!(
        vm.exception_class_name(*exception),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(vm.object_count(), object_count_before + 1);
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.result(), None);
    assert_eq!(vm.uncaught_exception(), None);
}

#[test]
fn uncaught_throw_retains_the_same_completed_throwable_identity() {
    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let entry_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    let handlers = &mut class.methods[entry_index].code.as_mut().unwrap().exceptions;
    handlers[1].start_pc = 18;
    handlers[1].end_pc = 19;
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(19) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(19));
    let Value::Object(id) = vm.frames()[0].locals()[0].unwrap() else {
        panic!("expected the allocated Throwable identity")
    };
    let trace = vm.throwable_trace(id).unwrap().to_vec();

    assert!(matches!(vm.step(), Step::Advanced { .. })); // enter rethrow helper
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // aload_0
    assert_eq!(vm.step(), Step::Uncaught(id));
    assert!(vm.frames().is_empty());
    assert_eq!(vm.result(), None);
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.uncaught_exception(), Some(id));
    assert_eq!(vm.throwable_trace(id), Some(trace.as_slice()));
    assert_eq!(vm.step(), Step::AlreadyUncaught(id));
}
