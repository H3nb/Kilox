// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::profile::vm::MidpClass;

#[test]
fn sprite_reference_keeps_unrelated_display_bootstrap_dormant() {
    let bundles = [
        ClasslibBundle::Cldc,
        crate::midp_profile_bundle(),
        ClasslibBundle::StaticArchive(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../classlib/kilox-classlib-midp.jar"
        ))),
    ];
    let program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/sprite-layer-45_3.jar"
        )),
        b"SpriteLayerProof",
        b"run",
        b"()I",
        &bundles,
    )
    .unwrap();
    let environment = &program.class_environment;
    assert!(environment
        .by_name
        .contains_key(b"javax/microedition/lcdui/game/Layer".as_slice()));
    assert!(environment
        .by_name
        .contains_key(b"javax/microedition/lcdui/game/Sprite".as_slice()));
    for class in [
        MidpClass::Display,
        MidpClass::Displayable,
        MidpClass::Canvas,
        MidpClass::GameCanvas,
    ] {
        assert!(environment.midp_classes().get(class).is_none());
    }
}

#[test]
fn platform_image_and_graphics_subclassing_is_an_explicit_subset_rejection() {
    let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    for name in [
        b"javax/microedition/lcdui/Image".as_slice(),
        b"javax/microedition/lcdui/Graphics",
    ] {
        let mut class = original.clone();
        let name_index = class.constant_pool.len() as u16;
        class.constant_pool.push(Constant::Utf8(name));
        class.super_class = class.constant_pool.len() as u16;
        class.constant_pool.push(Constant::Class { name_index });
        let mut string_literals = Vec::new();
        assert!(matches!(
            build_class_environment(
                crate::profile::factory(),
                &[class],
                false,
                false,
                &mut string_literals
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UnsupportedMethod(_)
        ));
    }
}

#[test]
fn dangling_graphics_callback_arguments_do_not_consume_activation_identity() {
    let archive = PackageArchive::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/lcdui-callback-arguments-45_3.jar"
    )))
    .unwrap();
    let program = IntProgram::prepare_constructor_bundle_from_archive_with_classlibs(
        &archive,
        b"DrawingCallbackProof",
        &[CallbackEntry {
            receiver_class: b"DrawingCallbackProof",
            name: b"paint",
            descriptor: b"(Ljavax/microedition/lcdui/Graphics;)V",
        }],
        &profile_bundles(),
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program).unwrap();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().unwrap();
    let fork = vm.engine.fork_detached();
    assert_eq!(
        vm.engine.resolve_host_handle(receiver),
        Some(receiver.object_id)
    );
    assert_eq!(fork.resolve_host_handle(receiver), None);
    assert_eq!(
        fork, vm.engine,
        "timeline scope does not change VM equality"
    );
    let graphics = vm
        .instance_object_field(
            receiver,
            b"graphics",
            b"Ljavax/microedition/lcdui/Graphics;",
        )
        .unwrap();
    let image = vm
        .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    let before = vm.engine.fork_detached();
    for handle in [receiver, image] {
        assert_eq!(
            vm.activate_typed_callback(0, receiver, b"paint", CallbackArgument::Graphics(handle)),
            Err(SchedulerActivationError::InvalidArgument),
        );
        assert_eq!(vm.engine, before);
        assert_eq!(
            vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(handle)),
            Err(SchedulerActivationError::InvalidArgument),
        );
        assert_eq!(vm.engine, before);
    }
    assert_eq!(
        vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(graphics)),
        Ok(2)
    );
}

#[test]
fn midp_bundle_rejects_shadowing_profile_classes() {
    let class = parse_class(REFERENCE_IDENTITY).unwrap();
    let entry = class_index(&class, b"ReferenceIdentity");
    for name in [
        b"javax/microedition/lcdui/Image".as_slice(),
        b"javax/microedition/lcdui/Graphics",
    ] {
        let mut shadow = class.clone();
        let Constant::Class { name_index } = shadow.constant_pool[usize::from(entry)] else {
            unreachable!()
        };
        shadow.constant_pool[usize::from(name_index)] = Constant::Utf8(name);
        assert_eq!(
            prepare_bundle_program_with_classlibs(
                &[shadow.clone()],
                &[(name, b"evaluate", b"()I")],
                &[],
                BundleMode::Singleton,
                &profile_bundles(),
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::InvalidClassReference
        );
        assert_eq!(
            build_class_environment(
                crate::profile::factory(),
                &[shadow],
                false,
                false,
                &mut Vec::new(),
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::InvalidClassReference
        );
    }
}

#[test]
fn display_best_image_dimensions_cover_all_types_and_catchable_illegal_arguments() {
    use kilox_classfile::classfile::{ExceptionHandler, Member};

    fn utf8<'a>(pool: &mut Vec<Constant<'a>>, bytes: &'a [u8]) -> u16 {
        let idx = pool.len() as u16;
        pool.push(Constant::Utf8(bytes));
        idx
    }
    fn class_cp<'a>(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
        let name_index = utf8(pool, name);
        let idx = pool.len() as u16;
        pool.push(Constant::Class { name_index });
        idx
    }
    fn methodref<'a>(
        pool: &mut Vec<Constant<'a>>,
        class_index: u16,
        name: &'a [u8],
        desc: &'a [u8],
    ) -> u16 {
        let (name_index, descriptor_index) = (utf8(pool, name), utf8(pool, desc));
        let nat = pool.len() as u16;
        pool.push(Constant::NameAndType {
            name_index,
            descriptor_index,
        });
        let idx = pool.len() as u16;
        pool.push(Constant::Methodref {
            class_index,
            name_and_type_index: nat,
        });
        idx
    }
    fn fieldref<'a>(
        pool: &mut Vec<Constant<'a>>,
        class_index: u16,
        name: &'a [u8],
        desc: &'a [u8],
    ) -> (u16, u16, u16) {
        let (name_index, descriptor_index) = (utf8(pool, name), utf8(pool, desc));
        let nat = pool.len() as u16;
        pool.push(Constant::NameAndType {
            name_index,
            descriptor_index,
        });
        let idx = pool.len() as u16;
        pool.push(Constant::Fieldref {
            class_index,
            name_and_type_index: nat,
        });
        (idx, name_index, descriptor_index)
    }

    let mut pool = vec![Constant::Unusable];
    let this_class = class_cp(&mut pool, b"BestImageMidlet");
    let super_class = class_cp(&mut pool, b"javax/microedition/midlet/MIDlet");
    let display_class = class_cp(&mut pool, b"javax/microedition/lcdui/Display");
    let iae_class = class_cp(&mut pool, b"java/lang/IllegalArgumentException");
    let super_init = methodref(&mut pool, super_class, b"<init>", b"()V");
    let get_display = methodref(
        &mut pool,
        display_class,
        b"getDisplay",
        b"(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
    );
    let best_w = methodref(&mut pool, display_class, b"getBestImageWidth", b"(I)I");
    let best_h = methodref(&mut pool, display_class, b"getBestImageHeight", b"(I)I");

    let field_names: [&[u8]; 10] = [
        b"listW", b"listH", b"choiceW", b"choiceH", b"alertW", b"alertH", b"badW", b"badH",
        b"afterW", b"afterH",
    ];
    let mut fields = Vec::new();
    let mut frefs = Vec::new();
    for &fname in &field_names {
        let (fref, name_index, descriptor_index) = fieldref(&mut pool, this_class, fname, b"I");
        frefs.push(fref);
        fields.push(Member {
            access_flags: 0x0001,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: None,
        });
    }

    // Build <init>()V:
    //   super();
    //   Display d = Display.getDisplay(this);  // local 1
    //   this.listW = d.getBestImageWidth(1);   this.listH = d.getBestImageHeight(1);
    //   this.choiceW = d.getBestImageWidth(2); this.choiceH = d.getBestImageHeight(2);
    //   this.alertW = d.getBestImageWidth(3);  this.alertH = d.getBestImageHeight(3);
    //   try { d.getBestImageWidth(0); } catch (IllegalArgumentException e) { this.badW = 1; }
    //   try { d.getBestImageHeight(4); } catch (IllegalArgumentException e) { this.badH = 1; }
    //   this.afterW = d.getBestImageWidth(3);  this.afterH = d.getBestImageHeight(1);
    let mut code = Vec::new();
    let emit_u16 = |buf: &mut Vec<u8>, v: u16| buf.extend_from_slice(&v.to_be_bytes());
    let emit_call = |buf: &mut Vec<u8>, arg_op: u8, mref: u16, fref: u16| {
        buf.extend_from_slice(&[0x2a, 0x2b, arg_op, 0xb6]);
        emit_u16(buf, mref);
        buf.push(0xb5);
        emit_u16(buf, fref);
    };

    code.extend_from_slice(&[0x2a, 0xb7]);
    emit_u16(&mut code, super_init);
    code.extend_from_slice(&[0x2a, 0xb8]);
    emit_u16(&mut code, get_display);
    code.push(0x4c); // astore_1

    emit_call(&mut code, 0x04, best_w, frefs[0]); // LIST_ELEMENT = 1
    emit_call(&mut code, 0x04, best_h, frefs[1]);
    emit_call(&mut code, 0x05, best_w, frefs[2]); // CHOICE_GROUP_ELEMENT = 2
    emit_call(&mut code, 0x05, best_h, frefs[3]);
    emit_call(&mut code, 0x06, best_w, frefs[4]); // ALERT = 3
    emit_call(&mut code, 0x06, best_h, frefs[5]);

    // try { d.getBestImageWidth(0); pop; goto +9 } catch (IAE) { pop; this.badW = 1; }
    let try1_start = code.len() as u16;
    code.extend_from_slice(&[0x2b, 0x03, 0xb6]);
    emit_u16(&mut code, best_w);
    let try1_end = code.len() as u16;
    code.extend_from_slice(&[0x57, 0xa7, 0x00, 0x09]); // pop; goto after catch1 (9 bytes from goto pc)
    let catch1_pc = code.len() as u16;
    code.extend_from_slice(&[0x57, 0x2a, 0x04, 0xb5]); // pop; aload_0; iconst_1; putfield badW
    emit_u16(&mut code, frefs[6]);

    // try { d.getBestImageHeight(4); pop; goto +9 } catch (IAE) { pop; this.badH = 1; }
    let try2_start = code.len() as u16;
    code.extend_from_slice(&[0x2b, 0x07, 0xb6]);
    emit_u16(&mut code, best_h);
    let try2_end = code.len() as u16;
    code.extend_from_slice(&[0x57, 0xa7, 0x00, 0x09]);
    let catch2_pc = code.len() as u16;
    code.extend_from_slice(&[0x57, 0x2a, 0x04, 0xb5]);
    emit_u16(&mut code, frefs[7]);

    // Valid calls after catching IllegalArgumentException.
    emit_call(&mut code, 0x06, best_w, frefs[8]); // ALERT width
    emit_call(&mut code, 0x04, best_h, frefs[9]); // LIST_ELEMENT height
    code.push(0xb1); // return

    let init_code: &'static [u8] = Box::leak(code.into_boxed_slice());
    let exceptions = vec![
        ExceptionHandler {
            start_pc: try1_start,
            end_pc: try1_end,
            handler_pc: catch1_pc,
            catch_type: iae_class,
        },
        ExceptionHandler {
            start_pc: try2_start,
            end_pc: try2_end,
            handler_pc: catch2_pc,
            catch_type: iae_class,
        },
    ];
    let make_method = |pool: &mut Vec<Constant<'static>>,
                       flags: u16,
                       name: &'static [u8],
                       desc: &'static [u8],
                       stack: u16,
                       locals: u16,
                       instructions: &'static [u8],
                       excs: Vec<ExceptionHandler>| Member {
        access_flags: flags,
        name_index: utf8(pool, name),
        descriptor_index: utf8(pool, desc),
        attributes: Vec::new(),
        code: Some(Code {
            max_stack: stack,
            max_locals: locals,
            instructions,
            exceptions: excs,
            attributes: Vec::new(),
        }),
    };
    let methods = vec![
        make_method(
            &mut pool, 0x0001, b"<init>", b"()V", 3, 2, init_code, exceptions,
        ),
        make_method(
            &mut pool,
            0x0004,
            b"startApp",
            b"()V",
            0,
            1,
            &[0xb1],
            Vec::new(),
        ),
        make_method(
            &mut pool,
            0x0004,
            b"pauseApp",
            b"()V",
            0,
            1,
            &[0xb1],
            Vec::new(),
        ),
        make_method(
            &mut pool,
            0x0004,
            b"destroyApp",
            b"(Z)V",
            0,
            2,
            &[0xb1],
            Vec::new(),
        ),
    ];
    let class = ClassFile {
        minor_version: 0,
        major_version: 45,
        constant_pool: pool,
        access_flags: 0x0021,
        this_class,
        super_class,
        interfaces: Vec::new(),
        fields,
        methods,
        attributes: Vec::new(),
    };

    let program = prepare_bundle_program_with_classlibs(
        &[class],
        &[(b"BestImageMidlet", b"<init>", b"()V")],
        &[],
        BundleMode::MidletSession,
        &profile_bundles(),
    )
    .expect("MIDlet prepares");
    let mut vm = SchedulerMachine::new(program).expect("valid scheduler");
    let surface = crate::surface::Surface::new(240, 320, 0).expect("surface");
    vm.configure_ui(surface);
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().expect("constructor completed");

    let field_i32 = |name: &[u8]| -> i32 {
        match vm.instance_field(receiver, name, b"I") {
            Some(Value::Int(v)) => v,
            other => panic!(
                "expected int field {:?}, got {other:?}",
                String::from_utf8_lossy(name)
            ),
        }
    };
    let font_h = crate::graphics::text::BitmapFont::system().height();
    let expected_alert_w = 240 - 2 * 4; // 232
    let expected_alert_h = ((320 - (font_h + 8)) / 2) as i32;
    assert_ne!(expected_alert_w, expected_alert_h);

    assert_eq!(field_i32(b"listW"), 16);
    assert_eq!(field_i32(b"listH"), 16);
    assert_eq!(field_i32(b"choiceW"), 16);
    assert_eq!(field_i32(b"choiceH"), 16);
    assert_eq!(field_i32(b"alertW"), expected_alert_w);
    assert_eq!(field_i32(b"alertH"), expected_alert_h);
    assert_eq!(field_i32(b"badW"), 1);
    assert_eq!(field_i32(b"badH"), 1);
    assert_eq!(field_i32(b"afterW"), expected_alert_w);
    assert_eq!(field_i32(b"afterH"), 16);
}
