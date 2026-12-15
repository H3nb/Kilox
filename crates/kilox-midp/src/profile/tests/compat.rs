// SPDX-License-Identifier: GPL-3.0-only
//! Focused regression tests for MIDlet preparation tolerance and native
//! exception propagation under `SchedulerMachine`.

use super::*;
use crate::classfile::{Code, ParseErrorKind};

#[test]
fn midlet_verifier_mode_allows_dead_bytecode_after_return_while_strict_rejects() {
    // iconst_0; ireturn; iconst_1 (dead instruction after return)
    let code = Code {
        max_stack: 1,
        max_locals: 0,
        instructions: &[0x03, 0xac, 0x04],
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode(&code, 0, false).expect("decodes dead bytecode");
    let env = ClassEnvironment::test_environment();
    assert_eq!(
        method
            .validate_with_environment_mode(&[], &[], &env, &[], &[], false)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InstructionsAfterReturn
    );
    assert_eq!(
        method.validate_with_environment_mode(&[], &[], &env, &[], &[], true),
        Ok(())
    );
}

#[test]
fn native_call_uncaught_guest_exception_unwinds_without_monitor_error() {
    let mut env = ClassEnvironment::test_environment();
    env.profile_factory = crate::profile::factory();
    let method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::NativeCall(NativeId::NokiaSoundCreateData.in_vm()),
            },
            Instruction {
                pc: 1,
                op: Op::ReturnInt,
            },
        ],
        code_len: 2,
        max_stack: 1,
        max_locals: 2,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"entry".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    // Ensure ClassId::NullPointerException is registered in the test environment.
    assert!(env.class(ClassId::NullPointerException).is_some());
    let idle = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::Push(0),
            },
            Instruction {
                pc: 1,
                op: Op::ReturnInt,
            },
        ],
        code_len: 2,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"idle".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let program = IntProgram {
        methods: vec![method, idle],
        entry: 0,
        entries: vec![0, 1],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut scheduler = SchedulerMachine::new(program).expect("valid scheduler");
    // Locals are None (null reference), so NokiaSoundCreateData throws
    // NullPointerException while this thread holds NO explicit monitor.
    match scheduler.step() {
        SchedulerStep::Uncaught { thread_id, .. } => assert_eq!(thread_id, 1),
        other => panic!("expected Uncaught exception from NativeCall, got {other:?}"),
    }
}

#[test]
fn parse_class_still_rejects_bad_magic_directly() {
    let err = parse_class(b"NOT_A_CLASS_FILE").unwrap_err();
    assert_eq!(err.kind, ParseErrorKind::BadMagic);
}

#[test]
fn item_notify_state_changed_is_registered_on_item_class() {
    let mut env = ClassEnvironment::test_environment();
    env.profile_factory = crate::profile::factory();
    env.enable_ui();
    form_binding::register_classes(&mut env, true);
    assert!(form_binding::register_methods(&mut env).is_ok());
    let item = env.class(env.midp_id(MidpClass::Item));
    assert!(item.is_some(), "Item registered");
    assert!(
        item.into_iter()
            .flat_map(|class| &class.methods)
            .any(|m| m.name == b"notifyStateChanged" && m.descriptor == b"()V"),
        "Item.notifyStateChanged()V must be declared"
    );
}

#[test]
fn midp_classlib_contains_tier1_pim_chapi_and_frame_positioning_apis() {
    let midp_jar = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../classlib/kilox-classlib-midp.jar"
    ));
    let archive = PackageArchive::open(midp_jar).expect("midp classlib archive");

    let has_method = |path: &str, name: &[u8], desc: &[u8]| -> bool {
        let bytes = archive.read(path).unwrap().expect("class present");
        let cf = parse_class(&bytes).expect("valid classfile");
        cf.methods.iter().any(|m| {
            cf.utf8_bytes(m.name_index) == Some(name)
                && cf.utf8_bytes(m.descriptor_index) == Some(desc)
        })
    };

    assert!(has_method(
        "javax/microedition/pim/PIMItem.class",
        b"getBoolean",
        b"(II)Z"
    ));
    assert!(has_method(
        "javax/microedition/pim/PIMList.class",
        b"getFieldDataType",
        b"(I)I"
    ));
    assert!(has_method(
        "javax/microedition/content/Invocation.class",
        b"open",
        b"(Z)Ljavax/microedition/io/Connection;"
    ));
    assert!(has_method(
        "javax/microedition/media/control/FramePositioningControl.class",
        b"seek",
        b"(I)I"
    ));
    assert!(has_method(
        "javax/microedition/media/control/FramePositioningControl.class",
        b"mapFrameToTime",
        b"(I)J"
    ));
}

#[test]
fn framework_size_changed_overflow_unwinds_as_guest_error_only_for_size_changed() {
    let mut env = ClassEnvironment::test_environment();
    env.profile_factory = crate::profile::factory();
    env.enable_ui();
    let method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::Push(0),
            },
            Instruction {
                pc: 1,
                op: Op::ReturnInt,
            },
        ],
        code_len: 2,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"entry".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let program = IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut machine = IntMachine::new(program);
    let mut ui = ui::UiState::new(crate::surface::Surface::new(16, 16, 0).expect("surface"));
    ui.active = Some(ui::UiActivation {
        context: 4,
        displayable: ObjectId(1),
        kind: 3, // keyPressed: must still fail with CallDepthExceeded
        graphics: None,
        delivery: None,
    });
    let profile = machine.profile.midp_mut();
    assert!(profile.is_some(), "Canvas machine must have a MIDP profile");
    if let Some(profile) = profile {
        profile.ui = Some(ui);
    }
    assert_eq!(
        machine.step_exception(Step::Failed(ExecutionError::CallDepthExceeded), 4, 0, false,),
        Step::Failed(ExecutionError::CallDepthExceeded)
    );

    machine
        .profile
        .ui_mut()
        .expect("ui")
        .active
        .as_mut()
        .expect("active")
        .kind = 0; // framework sizeChanged
    match machine.step_exception(Step::Failed(ExecutionError::CallDepthExceeded), 4, 0, false) {
        Step::Uncaught(id) => {
            let obj = heap_object(&machine.objects, id).expect("Error object");
            assert_eq!(obj.class, ClassId::Error);
        }
        other => {
            panic!("expected Uncaught Error for framework sizeChanged overflow, got {other:?}")
        }
    }
}

#[test]
fn lazy_link_descriptors_allow_unresolved_only_in_midlet_mode() {
    let env = ClassEnvironment::test_environment();

    // MIDlet linking preserves the outer array even when its component is absent.
    for (descriptor, expected) in [
        (b"Lcom/vendor/Missing;".as_slice(), ClassId::Object),
        (b"[[Lcom/vendor/Missing;", ClassId::ObjectArray),
    ] {
        let parse = |lazy| lazy_link::parse_field_descriptor_in_mode(descriptor, &env, lazy);
        assert_eq!(parse(false), None);
        assert_eq!(parse(true), Some(ValueType::Reference(expected)));
    }
    // Malformed descriptors are still rejected even in midlet mode.
    for bad in [
        b"L;".as_slice(),
        b"Lcom.vendor.Bad;",
        b"Lcom//Bad;",
        b"Lcom/Bad",
    ] {
        assert_eq!(
            lazy_link::parse_field_descriptor_in_mode(bad, &env, true),
            None,
            "malformed descriptor {:?} must fail",
            std::str::from_utf8(bad)
        );
    }

    // Method descriptor with missing parameter & return class.
    let sig = b"(ILcom/vendor/Missing;[Lcom/vendor/Missing;)Lcom/vendor/Ret;";
    assert_eq!(
        lazy_link::parse_reference_descriptor_in_mode(sig, &env, false),
        None
    );
    assert_eq!(
        lazy_link::parse_reference_descriptor_in_mode(sig, &env, true),
        Some((
            vec![
                ValueType::Int,
                ValueType::Reference(ClassId::Object),
                ValueType::Reference(ClassId::ObjectArray),
            ],
            ReturnType::Reference(ClassId::Object),
        ))
    );
    let array_result =
        |lazy| lazy_link::parse_reference_descriptor_in_mode(b"()[Lcom/vendor/Ret;", &env, lazy);
    assert_eq!(array_result(false), None);
    assert_eq!(
        array_result(true),
        Some((vec![], ReturnType::Reference(ClassId::ObjectArray)))
    );
}

#[test]
fn op_linkage_error_verifies_and_throws_no_class_def_found_error() {
    let env = ClassEnvironment::test_environment();
    let method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LinkageError(0),
            },
            // Catch handler at pc=1 catches NoClassDefFoundError and returns 77.
            Instruction { pc: 1, op: Op::Pop },
            Instruction {
                pc: 2,
                op: Op::Push(77),
            },
            Instruction {
                pc: 3,
                op: Op::ReturnInt,
            },
        ],
        code_len: 4,
        max_stack: 2,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"caught".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: vec![ExceptionHandlerProgram {
            start_pc: 0,
            end_pc: 1,
            handler_index: 1,
            catch_class: Some(ClassId::NoClassDefFoundError),
        }],
        native_hook: None,
        switches: Vec::new(),
    };
    assert_eq!(
        method.validate_with_environment_mode(&[], &[], &env, &[], &[], true),
        Ok(())
    );
    let mut machine = IntMachine::new(IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env.clone(),
        string_literals: Vec::new(),
    });
    assert_eq!(machine.run(16), Some(77));

    // Without a catch handler, Op::LinkageError unwinds as uncaught NoClassDefFoundError.
    let uncaught_method = MethodProgram {
        instructions: vec![Instruction {
            pc: 0,
            op: Op::LinkageError(0),
        }],
        code_len: 1,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"uncaught".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let mut machine = IntMachine::new(IntProgram {
        methods: vec![uncaught_method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    });
    match machine.step() {
        Step::Uncaught(id) => {
            let obj = heap_object(&machine.objects, id).expect("thrown exception object");
            assert_eq!(obj.class, ClassId::NoClassDefFoundError);
        }
        other => panic!("expected Uncaught NoClassDefFoundError, got {other:?}"),
    }
}

#[test]
fn op_instance_of_missing_verifies_and_returns_false_for_null_and_object() {
    let env = ClassEnvironment::test_environment();
    let method = MethodProgram {
        instructions: vec![
            // null instanceof <missing> => 0
            Instruction {
                pc: 0,
                op: Op::PushNull,
            },
            Instruction {
                pc: 1,
                op: Op::InstanceOfMissing,
            },
            // new Object() instanceof <missing> => 0 (using a StringLiteral as a live object)
            Instruction {
                pc: 2,
                op: Op::StringLiteral(0),
            },
            Instruction {
                pc: 3,
                op: Op::InstanceOfMissing,
            },
            Instruction { pc: 4, op: Op::Add },
            Instruction {
                pc: 5,
                op: Op::ReturnInt,
            },
        ],
        code_len: 6,
        max_stack: 2,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"check".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    assert_eq!(
        method.validate_with_environment_mode(&[], &[], &env, &[], &[], true),
        Ok(())
    );
    let mut machine = IntMachine::new(IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: vec![JavaString::from_owned_units(
            b"hello".iter().map(|&b| u16::from(b)).collect(),
        )
        .expect("valid literal")],
    });
    assert_eq!(machine.run(16), Some(0));
}

#[test]
fn entry_linkage_check_flags_unconditional_failure_but_allows_guarded_paths() {
    let mk =
        |instructions: Vec<Instruction>, handlers: Vec<ExceptionHandlerProgram>| MethodProgram {
            code_len: instructions.len(),
            instructions,
            max_stack: 2,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"m".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: handlers,
            native_hook: None,
            switches: Vec::new(),
        };
    let mut visited = std::collections::BTreeSet::new();

    // Unconditional call -> LinkageError at pc=0 must be flagged.
    let methods = vec![
        mk(
            vec![
                Instruction {
                    pc: 0,
                    op: Op::Call(1),
                },
                Instruction {
                    pc: 1,
                    op: Op::ReturnVoid,
                },
            ],
            Vec::new(),
        ),
        mk(
            vec![Instruction {
                pc: 0,
                op: Op::LinkageError(0),
            }],
            Vec::new(),
        ),
    ];
    assert!(lazy_link::entry_unconditionally_fails_linkage(
        &methods,
        0,
        &mut visited
    ));

    // Guarded by try/catch must be allowed.
    visited.clear();
    let guarded_try = vec![mk(
        vec![
            Instruction {
                pc: 0,
                op: Op::LinkageError(0),
            },
            Instruction {
                pc: 1,
                op: Op::ReturnVoid,
            },
        ],
        vec![ExceptionHandlerProgram {
            start_pc: 0,
            end_pc: 1,
            handler_index: 1,
            catch_class: None,
        }],
    )];
    assert!(!lazy_link::entry_unconditionally_fails_linkage(
        &guarded_try,
        0,
        &mut visited
    ));

    // Guarded by conditional branch must be allowed.
    visited.clear();
    let guarded_branch = vec![mk(
        vec![
            Instruction {
                pc: 0,
                op: Op::Push(0),
            },
            Instruction {
                pc: 1,
                op: Op::ZeroBranch(Comparison::Equal, 3),
            },
            Instruction {
                pc: 2,
                op: Op::LinkageError(0),
            },
            Instruction {
                pc: 3,
                op: Op::ReturnVoid,
            },
        ],
        Vec::new(),
    )];
    assert!(!lazy_link::entry_unconditionally_fails_linkage(
        &guarded_branch,
        0,
        &mut visited
    ));
}

#[test]
fn stack_map_missing_object_class_resolves_to_object_only_in_midlet_mode() {
    let mut class = parse_class(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/compiled/FloatExecutionProof.class"
    )))
    .expect("fixture class");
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
    .expect("decoded method");
    let utf8_index = u16::try_from(class.constant_pool.len()).expect("cp index");
    class
        .constant_pool
        .push(crate::classfile::Constant::Utf8(b"com/vendor/Missing"));
    let class_index = u16::try_from(class.constant_pool.len()).expect("cp index");
    class.constant_pool.push(crate::classfile::Constant::Class {
        name_index: utf8_index,
    });
    let [hi, lo] = class_index.to_be_bytes();
    let info = [0, 1, 0, 1, 0, 1, 7, hi, lo, 0, 1, 7, hi, lo];

    assert_eq!(
        stack_map::decode(&info, &method, &class, &environment, false)
            .err()
            .map(|e| e.kind),
        Some(PrepareErrorKind::UnsupportedMethod(
            "stack map type outside closed bundle"
        ))
    );
    let frames = stack_map::decode(&info, &method, &class, &environment, true)
        .expect("midlet mode maps missing StackMap class to Object");
    assert_eq!(
        method.validate_with_environment_mode(&[], &[], &environment, &[], &frames, true),
        Ok(())
    );
}

#[test]
fn resource_path_collapses_redundant_slashes_while_preserving_guards() {
    let env = ClassEnvironment::test_environment();
    let jstr = |s: &str| {
        JavaString::from_owned_units(s.encode_utf16().collect()).expect("valid JavaString")
    };
    assert_eq!(
        class_reflection::resource_path(&env, ClassId::Object, &jstr("//0")),
        Some("0".to_owned())
    );
    assert_eq!(
        class_reflection::resource_path(&env, ClassId::Object, &jstr("///res//img.png")),
        Some("res/img.png".to_owned())
    );
    assert_eq!(
        class_reflection::resource_path(&env, ClassId::Object, &jstr("res//sub//a.dat")),
        Some("java/lang/res/sub/a.dat".to_owned())
    );
    for rejected in ["", "/", "//", "/dir/", "/a/b.class", "/../escape.txt"] {
        assert_eq!(
            class_reflection::resource_path(&env, ClassId::Object, &jstr(rejected)),
            None,
            "path {rejected:?} must remain rejected"
        );
    }
}

#[test]
fn initial_canvas_startup_yields_when_start_app_polls_is_shown() {
    let env = ClassEnvironment::test_environment();
    let start_app = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::Push(0),
            },
            Instruction {
                pc: 1,
                op: Op::ReturnInt,
            },
        ],
        code_len: 2,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"startApp".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let idle = start_app.clone();
    let program = IntProgram {
        methods: vec![start_app, idle],
        entry: 0,
        entries: vec![0, 1],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut scheduler = SchedulerMachine::new(program).expect("valid scheduler");
    scheduler.set_foreground_override(None);
    let mut ui = ui::UiState::new(crate::surface::Surface::new(16, 16, 0).expect("surface"));
    let canvas_id = ObjectId(7);
    ui.started = true;
    ui.desired_foreground = true;
    ui.pending = Some(Some(canvas_id));
    ui.canvases.push(ui::CanvasState::new(canvas_id));
    assert!(scheduler.initial_canvas_startup(&ui).is_some());
    ui.startup_polled_shown = true;
    assert!(scheduler.initial_canvas_startup(&ui).is_none());
}

#[test]
fn package_input_fast_helpers_match_read_eof_and_bounds_contracts() {
    use std::sync::Arc;
    let mut state = crate::execution::cldc::package_input::State::from_restored(
        "res.bin".to_owned(),
        4,
        0,
        0,
        Arc::new(vec![0x10, 0x20, 0xfe, 0xff]),
    )
    .expect("valid state");
    assert_eq!(state.available_fast(), Some(4));
    assert_eq!(state.read_byte_fast(), Some(0x10));
    assert_eq!(state.available_fast(), Some(3));

    let mut buf = [0i8; 4];
    // Out-of-bounds must return None without mutating cursor or buffer.
    assert_eq!(state.read_range_fast(&mut buf, -1, 2), None);
    assert_eq!(state.read_range_fast(&mut buf, 3, 2), None);
    assert_eq!(state.available_fast(), Some(3));

    // Partial read advances cursor and preserves unsigned->i8 byte mapping.
    assert_eq!(state.read_range_fast(&mut buf, 1, 2), Some(2));
    assert_eq!(buf, [0, 0x20, -2, 0]);
    assert_eq!(state.read_byte_fast(), Some(0xff));
    assert_eq!(state.read_byte_fast(), Some(-1));
    assert_eq!(state.read_range_fast(&mut buf, 0, 2), Some(-1));
    // Bounds check still rejects OOB even at EOF (matches PackageInputStream contract).
    assert_eq!(state.read_range_fast(&mut buf, 4, 1), None);
}

#[test]
fn classlib_bundles_contain_tier4_nokia_orientation_samsung_and_message_digest_apis() {
    let cldc_jar = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../classlib/kilox-classlib-cldc.jar"
    ));
    let midp_jar = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../classlib/kilox-classlib-midp.jar"
    ));
    let cldc = PackageArchive::open(cldc_jar).expect("cldc classlib archive");
    let midp = PackageArchive::open(midp_jar).expect("midp classlib archive");

    let has_method = |archive: &PackageArchive<'_>, path: &str, name: &[u8], desc: &[u8]| -> bool {
        let bytes = archive.read(path).unwrap().expect("class present");
        let cf = parse_class(&bytes).expect("valid classfile");
        cf.methods.iter().any(|m| {
            cf.utf8_bytes(m.name_index) == Some(name)
                && cf.utf8_bytes(m.descriptor_index) == Some(desc)
        })
    };

    assert!(has_method(
        &cldc,
        "java/security/MessageDigest.class",
        b"getInstance",
        b"(Ljava/lang/String;)Ljava/security/MessageDigest;"
    ));
    assert!(has_method(
        &cldc,
        "java/security/MessageDigest.class",
        b"digest",
        b"([BII)I"
    ));
    assert!(has_method(
        &midp,
        "com/nokia/mid/ui/lcdui/DisplayStateListener.class",
        b"displayActive",
        b"(Ljavax/microedition/lcdui/Display;)V"
    ));
    assert!(has_method(
        &midp,
        "com/nokia/mid/ui/lcdui/LCDUIUtils.class",
        b"setDisplayStateListener",
        b"(Ljavax/microedition/lcdui/Display;Lcom/nokia/mid/ui/lcdui/DisplayStateListener;)V"
    ));
    assert!(has_method(
        &midp,
        "com/nokia/mid/ui/orientation/Orientation.class",
        b"getDisplayOrientation",
        b"()I"
    ));
    assert!(has_method(
        &midp,
        "com/nokia/mid/ui/VirtualKeyboard.class",
        b"getHeight",
        b"()I"
    ));
    assert!(has_method(
        &midp,
        "com/samsung/util/SMS.class",
        b"isSupported",
        b"()Z"
    ));
}
