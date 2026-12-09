// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn object_init_program() -> MethodProgram {
    MethodProgram {
        owner: ClassId::Object,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        max_stack: 1,
        max_locals: 1,
        code_len: 1,
        instructions: vec![Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        switches: Vec::new(),
        exception_handlers: Vec::new(),
        native_hook: None,
    }
}

fn method_with_uninit_handler(handler_index: usize) -> MethodProgram {
    MethodProgram {
        owner: ClassId::User(0),
        name: b"run".to_vec(),
        descriptor: b"()I".to_vec(),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        max_stack: 2,
        max_locals: 1,
        code_len: 10,
        instructions: [
            Op::AllocateObject(ClassId::Object),
            Op::StoreReference(0),
            Op::Push(1),
            Op::Pop,
            Op::Goto(6),
            Op::Pop,
            Op::LoadReference(0),
            Op::Call(0),
            Op::Push(42),
            Op::ReturnInt,
        ]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect(),
        switches: Vec::new(),
        exception_handlers: vec![ExceptionHandlerProgram {
            start_pc: 2,
            end_pc: 5,
            handler_index,
            catch_class: Some(ClassId::NullPointerException),
        }],
        native_hook: None,
    }
}

#[test]
fn forward_exception_handler_allows_uninitialized_local_when_not_mutated() {
    let methods = [object_init_program()];
    let valid = method_with_uninit_handler(5);
    assert!(valid.validate(&methods, &[]).is_ok());

    let backward = method_with_uninit_handler(0);
    assert_eq!(
        backward.validate(&methods, &[]).unwrap_err().kind,
        PrepareErrorKind::InconsistentStackJoin
    );
}

#[test]
fn constructor_allows_putfield_on_this_declared_field_before_super() {
    let methods = [object_init_program()];
    let fields = [
        FieldProgram {
            owner: ClassId::User(0),
            name: b"this$0".to_vec(),
            descriptor: b"Ljava/lang/Object;".to_vec(),
            value_type: ValueType::Reference(ClassId::Object),
            constant_value: None,
            access_flags: 0x0010,
            is_static: false,
            slot: 0,
        },
        FieldProgram {
            owner: ClassId::Object,
            name: b"superField".to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot: 0,
        },
    ];
    let valid_ctor = MethodProgram {
        owner: ClassId::User(0),
        name: b"<init>".to_vec(),
        descriptor: b"(Ljava/lang/Object;)V".to_vec(),
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        parameters: vec![ValueType::Reference(ClassId::Object)],
        return_type: ReturnType::Void,
        max_stack: 2,
        max_locals: 2,
        code_len: 5,
        instructions: [
            Op::LoadReference(0),
            Op::LoadReference(1),
            Op::PutField(0, ClassId::User(0)),
            Op::LoadReference(0),
            Op::Call(0),
            Op::ReturnVoid,
        ]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect(),
        switches: Vec::new(),
        exception_handlers: Vec::new(),
        native_hook: None,
    };
    assert!(valid_ctor.validate(&methods, &fields).is_ok());

    let mut super_field_ctor = valid_ctor;
    super_field_ctor.instructions[1].op = Op::Push(7);
    super_field_ctor.instructions[2].op = Op::PutField(1, ClassId::Object);
    assert_eq!(
        super_field_ctor
            .validate(&methods, &fields)
            .unwrap_err()
            .kind,
        PrepareErrorKind::TypeMismatch
    );
}

#[test]
fn return_instructions_discard_extra_stack_entries() {
    let mut int_return = object_init_program();
    int_return.name = b"retInt".to_vec();
    int_return.descriptor = b"()I".to_vec();
    int_return.is_static = true;
    int_return.constructor = false;
    int_return.return_type = ReturnType::Int;
    int_return.max_stack = 2;
    int_return.instructions = [Op::Push(9), Op::Push(42), Op::ReturnInt]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect();
    assert!(int_return.validate(&[], &[]).is_ok());

    let mut ref_return = int_return.clone();
    ref_return.name = b"retRef".to_vec();
    ref_return.descriptor = b"()Ljava/lang/Object;".to_vec();
    ref_return.return_type = ReturnType::Reference(ClassId::Object);
    ref_return.instructions = [Op::Push(9), Op::PushNull, Op::ReturnReference]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect();
    assert!(ref_return.validate(&[], &[]).is_ok());

    let mut void_return = int_return;
    void_return.name = b"retVoid".to_vec();
    void_return.descriptor = b"()V".to_vec();
    void_return.return_type = ReturnType::Void;
    void_return.instructions = [Op::Push(9), Op::ReturnVoid]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect();
    assert!(void_return.validate(&[], &[]).is_ok());
}
