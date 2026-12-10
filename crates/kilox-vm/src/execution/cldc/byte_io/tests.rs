// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::archive::PackageArchive;
use crate::classfile::{parse_class, ClassFile, Code, Constant, Member};
use crate::execution::vm::{
    prepare_bundle_program, BundleMode, SchedulerMachine, MAX_FIELDS, MAX_OBJECTS,
};

fn fixture_bytes() -> Vec<Vec<u8>> {
    let archive = PackageArchive::open(include_bytes!(
        "../../../../../../tests/fixtures/byte-array-output-45_3.jar"
    ))
    .unwrap();
    [
        "ByteArrayOutputProof.class",
        "ExposedByteArrayOutput.class",
        "CountingOutput.class",
        "BulkCountingOutput.class",
    ]
    .into_iter()
    .map(|name| archive.read(name).unwrap().unwrap().into_owned())
    .collect()
}

fn add_constant<'a>(class: &mut ClassFile<'a>, constant: Constant<'a>) -> u16 {
    let index = class.constant_pool.len() as u16;
    class.constant_pool.push(constant);
    index
}

#[derive(Clone, Copy)]
enum WriteOverload {
    Byte,
    Array,
    Range,
}

fn output_stream_program(
    field_count: usize,
    allocate_baos: bool,
    overload: WriteOverload,
) -> IntProgram {
    let fixtures = fixture_bytes();
    let mut class = parse_class(&fixtures[2]).unwrap();
    assert!(field_count >= class.fields.len());

    let padding: Vec<_> = (0..field_count - class.fields.len())
        .map(|index| format!("padding{index}").into_bytes())
        .collect();
    let int_type = add_constant(&mut class, Constant::Utf8(b"I"));
    for name in &padding {
        let name_index = add_constant(&mut class, Constant::Utf8(name));
        class.fields.push(Member {
            access_flags: 2,
            name_index,
            descriptor_index: int_type,
            attributes: Vec::new(),
            code: None,
        });
    }

    let owner = class.this_class;
    let constructor_name = add_constant(&mut class, Constant::Utf8(b"<init>"));
    let constructor_descriptor = add_constant(&mut class, Constant::Utf8(b"(I)V"));
    let constructor_signature = add_constant(
        &mut class,
        Constant::NameAndType {
            name_index: constructor_name,
            descriptor_index: constructor_descriptor,
        },
    );
    let constructor = add_constant(
        &mut class,
        Constant::Methodref {
            class_index: owner,
            name_and_type_index: constructor_signature,
        },
    );

    let stream_name = add_constant(&mut class, Constant::Utf8(b"java/io/OutputStream"));
    let stream = add_constant(
        &mut class,
        Constant::Class {
            name_index: stream_name,
        },
    );
    let write_name = add_constant(&mut class, Constant::Utf8(b"write"));
    let descriptor: &[u8] = match overload {
        WriteOverload::Byte => b"(I)V",
        WriteOverload::Array => b"([B)V",
        WriteOverload::Range => b"([BII)V",
    };
    let write_descriptor = add_constant(&mut class, Constant::Utf8(descriptor));
    let write_signature = add_constant(
        &mut class,
        Constant::NameAndType {
            name_index: write_name,
            descriptor_index: write_descriptor,
        },
    );
    let write = add_constant(
        &mut class,
        Constant::Methodref {
            class_index: stream,
            name_and_type_index: write_signature,
        },
    );

    let [owner_hi, owner_lo] = owner.to_be_bytes();
    let [init_hi, init_lo] = constructor.to_be_bytes();
    let [write_hi, write_lo] = write.to_be_bytes();
    let mut instructions = if allocate_baos {
        let baos_name = add_constant(&mut class, Constant::Utf8(b"java/io/ByteArrayOutputStream"));
        let baos = add_constant(
            &mut class,
            Constant::Class {
                name_index: baos_name,
            },
        );
        let baos_init = add_constant(&mut class, Constant::Utf8(b"<init>"));
        let baos_init_descriptor = add_constant(&mut class, Constant::Utf8(b"()V"));
        let baos_init_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: baos_init,
                descriptor_index: baos_init_descriptor,
            },
        );
        let baos_constructor = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: baos,
                name_and_type_index: baos_init_signature,
            },
        );
        let byte_write_name = add_constant(&mut class, Constant::Utf8(b"write"));
        let byte_write_descriptor = add_constant(&mut class, Constant::Utf8(b"(I)V"));
        let byte_write_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: byte_write_name,
                descriptor_index: byte_write_descriptor,
            },
        );
        let byte_write = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: stream,
                name_and_type_index: byte_write_signature,
            },
        );
        let [baos_hi, baos_lo] = baos.to_be_bytes();
        let [ctor_hi, ctor_lo] = baos_constructor.to_be_bytes();
        let [write_hi, write_lo] = byte_write.to_be_bytes();
        vec![
            0xbb, baos_hi, baos_lo, 0x59, 0xb7, ctor_hi, ctor_lo, 0x4b, 0x2a, 0x10, 42, 0xb6,
            write_hi, write_lo, 0x10, 42, 0xac,
        ]
    } else {
        let mut instructions = vec![
            0xbb, owner_hi, owner_lo, 0x59, 0x02, 0xb7, init_hi, init_lo, 0x4b, 0x2a,
        ];
        match overload {
            WriteOverload::Byte => instructions.extend([0x10, 42]),
            WriteOverload::Array => instructions.extend([0x04, 0xbc, 0x08]),
            WriteOverload::Range => instructions.extend([0x04, 0xbc, 0x08, 0x03, 0x04]),
        }
        instructions.extend([0xb6, write_hi, write_lo, 0x10, 42, 0xac]);
        instructions
    };
    let name_index = add_constant(&mut class, Constant::Utf8(b"probe"));
    let descriptor_index = add_constant(&mut class, Constant::Utf8(b"()I"));
    class.methods.push(Member {
        access_flags: 9,
        name_index,
        descriptor_index,
        attributes: Vec::new(),
        code: Some(Code {
            max_stack: 4,
            max_locals: 1,
            instructions: &mut instructions,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        }),
    });

    prepare_bundle_program(
        &[class],
        &[(b"CountingOutput".as_slice(), b"probe", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap()
}

#[test]
fn output_stream_only_usage_does_not_reserve_baos_fields() {
    for overload in [
        WriteOverload::Byte,
        WriteOverload::Array,
        WriteOverload::Range,
    ] {
        let program = output_stream_program(MAX_FIELDS - 1, false, overload);
        assert_eq!(program.fields.len(), MAX_FIELDS - 1);
        assert!(program
            .class_environment
            .id_for_name(b"java/io/ByteArrayOutputStream")
            .is_none());

        let mut machine = IntMachine::new(program);
        assert_eq!(
            machine.run(10_000),
            Some(42),
            "failure: {:?}",
            machine.failure()
        );
    }
}

#[test]
fn direct_baos_allocation_keeps_virtual_output_dispatch() {
    let program = output_stream_program(4, true, WriteOverload::Byte);
    let stream = program
        .class_environment
        .id_for_name(b"java/io/ByteArrayOutputStream")
        .unwrap();
    let class = program.class_environment.class(stream).unwrap();
    let field_names: Vec<_> = class
        .instance_layout
        .iter()
        .map(|&slot| program.fields[slot].name.as_slice())
        .collect();
    assert_eq!(field_names, [b"buf".as_slice(), b"count", b"closed"]);

    let mut machine = IntMachine::new(program);
    assert_eq!(
        machine.run(10_000),
        Some(42),
        "failure: {:?}",
        machine.failure()
    );
}

fn add_probe<'a>(
    class: &mut ClassFile<'a>,
    symbolic_owner: &'a [u8],
    receiver_type: &'a [u8],
    instructions: &'a mut [u8],
) {
    let owner = add_constant(class, Constant::Utf8(symbolic_owner));
    let owner = add_constant(class, Constant::Class { name_index: owner });
    let field = add_constant(class, Constant::Utf8(b"count"));
    let int = add_constant(class, Constant::Utf8(b"I"));
    let signature = add_constant(
        class,
        Constant::NameAndType {
            name_index: field,
            descriptor_index: int,
        },
    );
    let field = add_constant(
        class,
        Constant::Fieldref {
            class_index: owner,
            name_and_type_index: signature,
        },
    );
    instructions[5..7].copy_from_slice(&field.to_be_bytes());
    let receiver = add_constant(class, Constant::Utf8(receiver_type));
    let receiver = add_constant(
        class,
        Constant::Class {
            name_index: receiver,
        },
    );
    instructions[2..4].copy_from_slice(&receiver.to_be_bytes());
    let name_index = add_constant(class, Constant::Utf8(b"probe"));
    let descriptor_index = add_constant(class, Constant::Utf8(b"()I"));
    class.methods.push(Member {
        access_flags: 9,
        name_index,
        descriptor_index,
        attributes: Vec::new(),
        code: Some(Code {
            max_stack: 1,
            max_locals: 0,
            instructions,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        }),
    });
}

#[test]
fn protected_field_access_checks_declaring_class_and_receiver() {
    let bytes = fixture_bytes();
    for (caller, symbolic, receiver, expected) in [
        (
            0,
            b"ExposedByteArrayOutput".as_slice(),
            b"ExposedByteArrayOutput".as_slice(),
            Some(PrepareErrorKind::InvalidFieldReference),
        ),
        (
            1,
            b"java/io/ByteArrayOutputStream".as_slice(),
            b"java/io/ByteArrayOutputStream".as_slice(),
            Some(PrepareErrorKind::TypeMismatch),
        ),
        (
            1,
            b"java/io/ByteArrayOutputStream".as_slice(),
            b"ExposedByteArrayOutput".as_slice(),
            None,
        ),
    ] {
        let mut code = [0x01, 0xc0, 0, 0, 0xb4, 0, 0, 0xac];
        let mut classes: Vec<_> = bytes
            .iter()
            .map(|bytes| parse_class(bytes).unwrap())
            .collect();
        add_probe(&mut classes[caller], symbolic, receiver, &mut code);
        let name = classes[caller].class_name_bytes().unwrap();
        let prepared = prepare_bundle_program(
            &classes,
            &[(name, b"probe", b"()I")],
            &[],
            BundleMode::Singleton,
        );
        match expected {
            Some(kind) => assert_eq!(prepared.unwrap_err().kind, kind),
            None => assert!(prepared.is_ok(), "{prepared:?}"),
        }
    }
}

#[test]
fn application_java_io_name_does_not_acquire_bootstrap_package_privilege() {
    let bytes = fixture_bytes();
    let mut code = [0x01, 0xc0, 0, 0, 0xb4, 0, 0, 0xac];
    let mut classes: Vec<_> = bytes
        .iter()
        .map(|bytes| parse_class(bytes).unwrap())
        .collect();
    let Constant::Class { name_index } =
        classes[0].constant_pool[usize::from(classes[0].this_class)]
    else {
        unreachable!()
    };
    classes[0].constant_pool[usize::from(name_index)] = Constant::Utf8(b"java/io/Intruder");
    add_probe(
        &mut classes[0],
        b"ExposedByteArrayOutput",
        b"ExposedByteArrayOutput",
        &mut code,
    );
    assert_eq!(
        prepare_bundle_program(
            &classes,
            &[(b"java/io/Intruder", b"probe", b"()I")],
            &[],
            BundleMode::Singleton
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidFieldReference
    );
}

#[test]
fn growth_object_exhaustion_keeps_old_bytes_fields_and_identity() {
    let program = IntProgram::prepare_class_bundle_from_jar(
        include_bytes!("../../../../../../tests/fixtures/byte-array-output-45_3.jar"),
        b"ByteArrayOutputProof",
        b"pressureAndRetainedAliases",
        b"()I",
    )
    .unwrap();
    let mut vm = IntMachine::new(program);
    for _ in 0..2_000 {
        let frame = vm.frames.last().unwrap();
        let method = &vm.program.methods[frame.method];
        if method.name == b"bufferFor"
            && method.instructions[frame.position].op == Op::NewArray(ArrayKind::Byte)
        {
            assert_eq!(frame.stack.last(), Some(&Value::Int(2)));
            while vm.objects.len() < MAX_OBJECTS {
                vm.allocate_array(ClassId::ByteArray, 0).unwrap();
            }
            let before = vm.objects.clone();
            let next_id = vm.next_object_id;
            assert_eq!(
                vm.step_with_scheduler_context_inner(0, None),
                Step::Failed(ExecutionError::ObjectLimitExceeded)
            );
            assert_eq!(vm.objects, before);
            assert_eq!(vm.next_object_id, next_id);
            return;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("output stream growth did not reach its allocation");
}

#[test]
fn platform_fields_share_the_existing_total_field_budget() {
    let bytes = fixture_bytes();
    let names: Vec<_> = (0..MAX_FIELDS)
        .map(|index| format!("padding{index}").into_bytes())
        .collect();
    let mut classes: Vec<_> = bytes
        .iter()
        .map(|bytes| parse_class(bytes).unwrap())
        .collect();
    let initial = classes
        .iter()
        .map(|class| class.fields.len())
        .sum::<usize>();
    let int = add_constant(&mut classes[0], Constant::Utf8(b"I"));
    for name in names.iter().take(MAX_FIELDS - 3 - initial) {
        let name_index = add_constant(&mut classes[0], Constant::Utf8(name));
        classes[0].fields.push(Member {
            access_flags: 2,
            name_index,
            descriptor_index: int,
            attributes: Vec::new(),
            code: None,
        });
    }
    let roots = [(
        b"ByteArrayOutputProof".as_slice(),
        b"checkpointGate".as_slice(),
        b"()I".as_slice(),
    )];
    let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
    assert_eq!(program.fields.len(), MAX_FIELDS);
    let name_index = add_constant(&mut classes[0], Constant::Utf8(b"oneTooMany"));
    classes[0].fields.push(Member {
        access_flags: 2,
        name_index,
        descriptor_index: int,
        attributes: Vec::new(),
        code: None,
    });
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("field count limit")
    );
}

#[test]
fn standard_sink_wraps_beyond_cap_without_array_limit_error() {
    let mut classes = [
        include_bytes!("../../../../../../tests/fixtures/compiled/PrintStreamMidlet.class")
            .as_slice(),
        include_bytes!("../../../../../../tests/fixtures/compiled/PrintProbeSink.class").as_slice(),
        include_bytes!("../../../../../../tests/fixtures/compiled/FlaggedPrintStream.class")
            .as_slice(),
    ]
    .into_iter()
    .map(|bytes| parse_class(bytes).unwrap())
    .collect::<Vec<_>>();
    // The sink only needs a CLDC constructor session. Reuse the PrintStream fixture with Object as its base.
    let probe = &mut classes[0];
    let superclass = usize::from(probe.super_class);
    let name_index = add_constant(probe, Constant::Utf8(b"java/lang/Object"));
    probe.constant_pool[superclass] = Constant::Class { name_index };
    let program = prepare_bundle_program(
        &classes,
        &[(b"printprobe/PrintStreamMidlet", b"<init>", b"()V")],
        &[],
        BundleMode::ConstructorSession,
    )
    .unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    let Value::Object(stream_id) = machine
        .engine
        .static_field_for_class(b"java/lang/System", b"out", b"Ljava/io/PrintStream;")
        .unwrap()
    else {
        unreachable!("standard out PrintStream");
    };
    let Value::Object(sink_id) = heap_object(&machine.engine.objects, stream_id)
        .unwrap()
        .instance_fields()
        .unwrap()[0]
    else {
        unreachable!("standard output sink");
    };
    let chunk = vec![b'x' as i8; 4096];
    let chunk_id = machine.engine.install_byte_array(chunk).unwrap();
    for _ in 0..32 {
        assert!(machine
            .engine
            .call_byte_io(
                IoCall::WriteRange,
                &[
                    Value::Object(sink_id),
                    Value::Object(chunk_id),
                    Value::Int(0),
                    Value::Int(4096),
                ],
            )
            .is_ok());
    }
    assert!(machine.standard_output().unwrap().len() <= standard_streams::MAX_STANDARD_SINK_BYTES);
}
