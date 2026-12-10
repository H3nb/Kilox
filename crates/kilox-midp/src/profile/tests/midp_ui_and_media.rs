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
