// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::classfile::{Code, Constant, Member};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    prepare_bundle_program_with_classlibs, BundleMode, ClasslibBundle, NativeFault,
};

#[test]
fn item_preferred_size_validation_executes_cleanly() {
    let mut pool = vec![Constant::Unusable];
    fn add<'a>(pool: &mut Vec<Constant<'a>>, c: Constant<'a>) -> u16 {
        let idx = pool.len() as u16;
        pool.push(c);
        idx
    }
    fn add_class<'a>(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
        let ni = add(pool, Constant::Utf8(name));
        add(pool, Constant::Class { name_index: ni })
    }
    fn add_method<'a>(
        pool: &mut Vec<Constant<'a>>,
        class_index: u16,
        name: &'a [u8],
        desc: &'a [u8],
    ) -> u16 {
        let ni = add(pool, Constant::Utf8(name));
        let di = add(pool, Constant::Utf8(desc));
        let nat = add(
            pool,
            Constant::NameAndType {
                name_index: ni,
                descriptor_index: di,
            },
        );
        add(
            pool,
            Constant::Methodref {
                class_index,
                name_and_type_index: nat,
            },
        )
    }
    let this_class = add_class(&mut pool, b"FormExtrasProbe");
    let super_class = add_class(&mut pool, b"javax/microedition/midlet/MIDlet");
    let midlet_init = add_method(&mut pool, super_class, b"<init>", b"()V");
    let _form_class = add_class(&mut pool, b"javax/microedition/lcdui/Form");
    let _string_item_class = add_class(&mut pool, b"javax/microedition/lcdui/StringItem");
    let init_n = add(&mut pool, Constant::Utf8(b"<init>"));
    let init_d = add(&mut pool, Constant::Utf8(b"()V"));
    let start_n = add(&mut pool, Constant::Utf8(b"startApp"));
    let pause_n = add(&mut pool, Constant::Utf8(b"pauseApp"));
    let destroy_n = add(&mut pool, Constant::Utf8(b"destroyApp"));
    let destroy_d = add(&mut pool, Constant::Utf8(b"(Z)V"));
    let init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
    init_code[2..4].copy_from_slice(&midlet_init.to_be_bytes());
    let class = ClassFile {
        minor_version: 0,
        major_version: 45,
        constant_pool: pool,
        access_flags: 0x0021,
        this_class,
        super_class,
        interfaces: Vec::new(),
        fields: Vec::new(),
        methods: vec![
            Member {
                access_flags: 0x0001,
                name_index: init_n,
                descriptor_index: init_d,
                attributes: Vec::new(),
                code: Some(Code {
                    max_stack: 1,
                    max_locals: 1,
                    instructions: init_code,
                    exceptions: Vec::new(),
                    attributes: Vec::new(),
                }),
            },
            Member {
                access_flags: 0x0004,
                name_index: start_n,
                descriptor_index: init_d,
                attributes: Vec::new(),
                code: Some(Code {
                    max_stack: 0,
                    max_locals: 1,
                    instructions: &[0xb1],
                    exceptions: Vec::new(),
                    attributes: Vec::new(),
                }),
            },
            Member {
                access_flags: 0x0004,
                name_index: pause_n,
                descriptor_index: init_d,
                attributes: Vec::new(),
                code: Some(Code {
                    max_stack: 0,
                    max_locals: 1,
                    instructions: &[0xb1],
                    exceptions: Vec::new(),
                    attributes: Vec::new(),
                }),
            },
            Member {
                access_flags: 0x0004,
                name_index: destroy_n,
                descriptor_index: destroy_d,
                attributes: Vec::new(),
                code: Some(Code {
                    max_stack: 0,
                    max_locals: 2,
                    instructions: &[0xb1],
                    exceptions: Vec::new(),
                    attributes: Vec::new(),
                }),
            },
        ],
        attributes: Vec::new(),
    };
    let midp_bundle = ClasslibBundle::StaticArchive(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../classlib/kilox-classlib-midp.jar"
    )));
    let program = prepare_bundle_program_with_classlibs(
        &[class],
        &[(b"FormExtrasProbe", b"<init>", b"()V")],
        &[],
        BundleMode::MidletSession,
        &[
            ClasslibBundle::Cldc,
            midp_bundle,
            crate::midp_profile_bundle(),
        ],
    )
    .unwrap();
    let probe_id = program
        .class_environment
        .id_for_name(b"javax/microedition/lcdui/StringItem")
        .unwrap();
    let mut machine = IntMachine::new(program);
    let item_id = machine.allocate_object(probe_id).unwrap();

    assert!(matches!(
        machine.call_form(
            Call::ItemSetPreferredSize,
            &[Value::Object(item_id), Value::Int(-2), Value::Int(10)],
        ),
        Err(NativeFault::Guest(ClassId::IllegalArgumentException))
    ));
    assert!(machine
        .call_form(
            Call::ItemSetPreferredSize,
            &[Value::Object(item_id), Value::Int(100), Value::Int(30)],
        )
        .is_ok());
    assert_eq!(
        machine
            .call_form(Call::ItemGetPreferredWidth, &[Value::Object(item_id)])
            .ok()
            .flatten(),
        Some(Value::Int(120))
    );
}
