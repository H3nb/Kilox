// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn push_utf8<'a>(pool: &mut Vec<Constant<'a>>, bytes: &'a [u8]) -> u16 {
    let index = pool.len() as u16;
    pool.push(Constant::Utf8(bytes));
    index
}

fn push_class<'a>(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
    let utf8 = push_utf8(pool, name);
    let index = pool.len() as u16;
    pool.push(Constant::Class { name_index: utf8 });
    index
}

fn push_methodref<'a>(
    pool: &mut Vec<Constant<'a>>,
    class_index: u16,
    name: &'a [u8],
    descriptor: &'a [u8],
) -> u16 {
    let name_index = push_utf8(pool, name);
    let descriptor_index = push_utf8(pool, descriptor);
    let nat = pool.len() as u16;
    pool.push(Constant::NameAndType {
        name_index,
        descriptor_index,
    });
    let index = pool.len() as u16;
    pool.push(Constant::Methodref {
        class_index,
        name_and_type_index: nat,
    });
    index
}

fn simple_method<'a>(
    pool: &mut Vec<Constant<'a>>,
    access_flags: u16,
    name: &'a [u8],
    descriptor: &'a [u8],
    max_stack: u16,
    max_locals: u16,
    instructions: &'a [u8],
) -> Member<'a> {
    let name_index = push_utf8(pool, name);
    let descriptor_index = push_utf8(pool, descriptor);
    Member {
        access_flags,
        name_index,
        descriptor_index,
        attributes: Vec::new(),
        code: Some(Code {
            max_stack,
            max_locals,
            instructions,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        }),
    }
}

#[test]
fn invokespecial_allows_non_private_method_in_same_class() {
    let mut pool = vec![Constant::Unusable];
    let this_class = push_class(&mut pool, b"SameSpec");
    let super_class = push_class(&mut pool, b"java/lang/Object");
    let obj_init = push_methodref(&mut pool, super_class, b"<init>", b"()V");
    let self_init = push_methodref(&mut pool, this_class, b"<init>", b"()V");
    let self_helper = push_methodref(&mut pool, this_class, b"helper", b"()I");

    let init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
    init_code[2..4].copy_from_slice(&obj_init.to_be_bytes());
    let helper_code: &[u8] = &[0x10, 42, 0xac];
    let entry_code = Box::leak(Box::new([0xbb, 0, 0, 0x59, 0xb7, 0, 0, 0xb7, 0, 0, 0xac]));
    entry_code[1..3].copy_from_slice(&this_class.to_be_bytes());
    entry_code[5..7].copy_from_slice(&self_init.to_be_bytes());
    entry_code[8..10].copy_from_slice(&self_helper.to_be_bytes());

    let methods = vec![
        simple_method(&mut pool, 0x0001, b"<init>", b"()V", 1, 1, init_code),
        simple_method(&mut pool, 0x0001, b"helper", b"()I", 1, 1, helper_code),
        simple_method(&mut pool, 0x0009, b"entry", b"()I", 2, 0, entry_code),
    ];
    let class = ClassFile {
        minor_version: 0,
        major_version: 45,
        constant_pool: pool,
        access_flags: 0x0021,
        this_class,
        super_class,
        interfaces: Vec::new(),
        fields: Vec::new(),
        methods,
        attributes: Vec::new(),
    };
    let program = prepare_bundle_program(
        &[class],
        &[(b"SameSpec", b"entry", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap();
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(1_000), Some(42));
}

#[test]
fn invokevirtual_routes_same_class_private_method_and_rejects_cross_class_private() {
    let mut p_pool = vec![Constant::Unusable];
    let p_this = push_class(&mut p_pool, b"Parent");
    let p_super = push_class(&mut p_pool, b"java/lang/Object");
    let p_obj_init = push_methodref(&mut p_pool, p_super, b"<init>", b"()V");
    let p_secret = push_methodref(&mut p_pool, p_this, b"secret", b"()I");
    let p_init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
    p_init_code[2..4].copy_from_slice(&p_obj_init.to_be_bytes());
    let p_read_code = Box::leak(Box::new([0x2a, 0xb6, 0, 0, 0xac]));
    p_read_code[2..4].copy_from_slice(&p_secret.to_be_bytes());
    let parent = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![
            simple_method(&mut p_pool, 0x0001, b"<init>", b"()V", 1, 1, p_init_code),
            simple_method(
                &mut p_pool,
                0x0002,
                b"secret",
                b"()I",
                1,
                1,
                &[0x10, 77, 0xac],
            ),
            simple_method(
                &mut p_pool,
                0x0001,
                b"readSecret",
                b"()I",
                1,
                1,
                p_read_code,
            ),
        ],
        constant_pool: p_pool,
        access_flags: 0x0021,
        this_class: p_this,
        super_class: p_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let mut c_pool = vec![Constant::Unusable];
    let c_this = push_class(&mut c_pool, b"Child");
    let c_super = push_class(&mut c_pool, b"Parent");
    let c_super_init = push_methodref(&mut c_pool, c_super, b"<init>", b"()V");
    let c_init_ref = push_methodref(&mut c_pool, c_this, b"<init>", b"()V");
    let c_read_ref = push_methodref(&mut c_pool, c_super, b"readSecret", b"()I");
    let c_secret_ref = push_methodref(&mut c_pool, c_super, b"secret", b"()I");
    let c_init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
    c_init_code[2..4].copy_from_slice(&c_super_init.to_be_bytes());
    let c_entry_code = Box::leak(Box::new([0xbb, 0, 0, 0x59, 0xb7, 0, 0, 0xb6, 0, 0, 0xac]));
    c_entry_code[1..3].copy_from_slice(&c_this.to_be_bytes());
    c_entry_code[5..7].copy_from_slice(&c_init_ref.to_be_bytes());
    c_entry_code[8..10].copy_from_slice(&c_read_ref.to_be_bytes());
    let c_bad_code = Box::leak(Box::new([0x01, 0xb6, 0, 0, 0xac]));
    c_bad_code[2..4].copy_from_slice(&c_secret_ref.to_be_bytes());
    let child = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![
            simple_method(&mut c_pool, 0x0001, b"<init>", b"()V", 1, 1, c_init_code),
            simple_method(
                &mut c_pool,
                0x0001,
                b"secret",
                b"()I",
                1,
                1,
                &[0x10, 99, 0xac],
            ),
            simple_method(&mut c_pool, 0x0009, b"entry", b"()I", 2, 0, c_entry_code),
            simple_method(&mut c_pool, 0x0009, b"bad", b"()I", 1, 0, c_bad_code),
        ],
        constant_pool: c_pool,
        access_flags: 0x0021,
        this_class: c_this,
        super_class: c_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let classes = [parent, child];
    let program = prepare_bundle_program(
        &classes,
        &[(b"Child", b"entry", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap();
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(1_000), Some(77));

    assert_eq!(
        prepare_bundle_program(
            &classes,
            &[(b"Child", b"bad", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidMethodReference
    );
}

#[test]
fn constructor_putfield_before_super_executes_at_runtime() {
    let mut pool = vec![Constant::Unusable];
    let this_class = push_class(&mut pool, b"InnerInit");
    let super_class = push_class(&mut pool, b"java/lang/Object");
    let obj_init = push_methodref(&mut pool, super_class, b"<init>", b"()V");
    let self_init = push_methodref(&mut pool, this_class, b"<init>", b"(I)V");

    let field_name = push_utf8(&mut pool, b"x");
    let field_desc = push_utf8(&mut pool, b"I");
    let field_nat = {
        let idx = pool.len() as u16;
        pool.push(Constant::NameAndType {
            name_index: field_name,
            descriptor_index: field_desc,
        });
        idx
    };
    let field_ref = {
        let idx = pool.len() as u16;
        pool.push(Constant::Fieldref {
            class_index: this_class,
            name_and_type_index: field_nat,
        });
        idx
    };

    // <init>(I)V: aload_0; iload_1; putfield x; aload_0; invokespecial Object.<init>; return
    let init_code = Box::leak(Box::new([0x2a, 0x1b, 0xb5, 0, 0, 0x2a, 0xb7, 0, 0, 0xb1]));
    init_code[3..5].copy_from_slice(&field_ref.to_be_bytes());
    init_code[7..9].copy_from_slice(&obj_init.to_be_bytes());

    // entry()I: new InnerInit; dup; bipush 55; invokespecial <init>(I)V; getfield x; ireturn
    let entry_code = Box::leak(Box::new([
        0xbb, 0, 0, 0x59, 0x10, 55, 0xb7, 0, 0, 0xb4, 0, 0, 0xac,
    ]));
    entry_code[1..3].copy_from_slice(&this_class.to_be_bytes());
    entry_code[7..9].copy_from_slice(&self_init.to_be_bytes());
    entry_code[10..12].copy_from_slice(&field_ref.to_be_bytes());

    let class = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![
            simple_method(&mut pool, 0x0001, b"<init>", b"(I)V", 2, 2, init_code),
            simple_method(&mut pool, 0x0009, b"entry", b"()I", 3, 0, entry_code),
        ],
        fields: vec![Member {
            access_flags: 0x0012,
            name_index: field_name,
            descriptor_index: field_desc,
            attributes: Vec::new(),
            code: None,
        }],
        constant_pool: pool,
        access_flags: 0x0021,
        this_class,
        super_class,
        interfaces: Vec::new(),
        attributes: Vec::new(),
    };
    let program = prepare_bundle_program(
        std::slice::from_ref(&class),
        &[(b"InnerInit", b"entry", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap();
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(1_000), Some(55));

    // Subclass constructing through InnerInit.<init>(I)V must also allow InnerInit's
    // pre-super putfield on its own declared field (JVMS §4.10.1.9).
    let mut sub_pool = vec![Constant::Unusable];
    let sub_this = push_class(&mut sub_pool, b"InnerSub");
    let sub_super = push_class(&mut sub_pool, b"InnerInit");
    let super_init = push_methodref(&mut sub_pool, sub_super, b"<init>", b"(I)V");
    let sub_init_ref = push_methodref(&mut sub_pool, sub_this, b"<init>", b"(I)V");
    let sub_init_code = Box::leak(Box::new([0x2a, 0x1b, 0xb7, 0, 0, 0xb1]));
    sub_init_code[3..5].copy_from_slice(&super_init.to_be_bytes());
    let sub_get_x = push_methodref(&mut sub_pool, sub_super, b"getX", b"()I");
    let sub_entry_code = Box::leak(Box::new([
        0xbb, 0, 0, 0x59, 0x10, 66, 0xb7, 0, 0, 0xb6, 0, 0, 0xac,
    ]));
    sub_entry_code[1..3].copy_from_slice(&sub_this.to_be_bytes());
    sub_entry_code[7..9].copy_from_slice(&sub_init_ref.to_be_bytes());
    sub_entry_code[10..12].copy_from_slice(&sub_get_x.to_be_bytes());
    let sub = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![
            simple_method(
                &mut sub_pool,
                0x0001,
                b"<init>",
                b"(I)V",
                2,
                2,
                sub_init_code,
            ),
            simple_method(
                &mut sub_pool,
                0x0009,
                b"entry",
                b"()I",
                3,
                0,
                sub_entry_code,
            ),
        ],
        fields: Vec::new(),
        constant_pool: sub_pool,
        access_flags: 0x0021,
        this_class: sub_this,
        super_class: sub_super,
        interfaces: Vec::new(),
        attributes: Vec::new(),
    };
    let mut base = class;
    let get_x_code = Box::leak(Box::new([0x2a, 0xb4, 0, 0, 0xac]));
    get_x_code[2..4].copy_from_slice(&field_ref.to_be_bytes());
    let get_x = simple_method(
        &mut base.constant_pool,
        0x0001,
        b"getX",
        b"()I",
        1,
        1,
        get_x_code,
    );
    base.methods.push(get_x);
    let sub_program = prepare_bundle_program(
        &[base, sub],
        &[(b"InnerSub", b"entry", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap();
    let mut sub_machine = IntMachine::new(sub_program);
    assert_eq!(sub_machine.run(1_000), Some(66));
}

#[test]
fn bundled_cldc_program_runs_with_no_profile() -> Result<(), String> {
    let classes = [ClasslibBundle::ProfileArchive {
        bytes: include_bytes!("../../../../../../../classlib/kilox-classlib-cldc.jar"),
        profile: ProfileFactory::default(),
    }];
    let program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        include_bytes!("../../../../../../../tests/fixtures/arraycopy-45_3.jar"),
        b"ArrayCopyProof",
        b"shiftRight",
        b"()I",
        &classes,
    )
    .map_err(|error| format!("{error:?}"))?;
    let mut machine = IntMachine::new(program);
    assert!(machine.profile.as_any().is::<NoProfile>());
    assert_eq!(machine.run(1_000), Some(3));
    Ok(())
}

fn push_interface_methodref<'a>(
    pool: &mut Vec<Constant<'a>>,
    class_index: u16,
    name: &'a [u8],
    descriptor: &'a [u8],
) -> u16 {
    let name_index = push_utf8(pool, name);
    let descriptor_index = push_utf8(pool, descriptor);
    let nat = pool.len() as u16;
    pool.push(Constant::NameAndType {
        name_index,
        descriptor_index,
    });
    let index = pool.len() as u16;
    pool.push(Constant::InterfaceMethodref {
        class_index,
        name_and_type_index: nat,
    });
    index
}

#[test]
fn invokevirtual_unresolved_symbolic_fails_strict_at_pc() {
    let mut pool = vec![Constant::Unusable];
    let this_class = push_class(&mut pool, b"SymVirtual");
    let super_class = push_class(&mut pool, b"java/lang/Object");
    let missing_ref = push_methodref(&mut pool, super_class, b"missingMethod", b"()I");

    // active()I: pc 0: nop; pc 1: aconst_null; pc 2: invokevirtual missingMethod; pc 5: ireturn
    let active_code = Box::leak(Box::new([0x00, 0x01, 0xb6, 0, 0, 0xac]));
    active_code[3..5].copy_from_slice(&missing_ref.to_be_bytes());

    let class = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![simple_method(
            &mut pool,
            0x0009,
            b"active",
            b"()I",
            2,
            0,
            active_code,
        )],
        constant_pool: pool,
        access_flags: 0x0021,
        this_class,
        super_class,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let strict_err = prepare_bundle_program(
        &[class],
        &[(b"SymVirtual", b"active", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap_err();
    assert_eq!(strict_err.kind, PrepareErrorKind::UnresolvedMethod);
    assert_eq!(strict_err.pc, 2);
}

#[test]
fn invokevirtual_without_concrete_target_fails_at_pc_while_interface_defers() {
    let mut base_pool = vec![Constant::Unusable];
    let base_this = push_class(&mut base_pool, b"AbstractBase");
    let base_super = push_class(&mut base_pool, b"java/lang/Object");
    let base_name = push_utf8(&mut base_pool, b"work");
    let base_desc = push_utf8(&mut base_pool, b"()I");
    let base = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![Member {
            access_flags: 0x0401, // public abstract
            name_index: base_name,
            descriptor_index: base_desc,
            attributes: Vec::new(),
            code: None,
        }],
        constant_pool: base_pool,
        access_flags: 0x0421, // public abstract
        this_class: base_this,
        super_class: base_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    // Concrete subclass that fails to implement abstract `work()I`.
    let mut bad_sub_pool = vec![Constant::Unusable];
    let bad_sub_this = push_class(&mut bad_sub_pool, b"BrokenSub");
    let bad_sub_super = push_class(&mut bad_sub_pool, b"AbstractBase");
    let bad_sub = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: Vec::new(),
        constant_pool: bad_sub_pool,
        access_flags: 0x0021,
        this_class: bad_sub_this,
        super_class: bad_sub_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let mut iface_pool = vec![Constant::Unusable];
    let iface_this = push_class(&mut iface_pool, b"EmptyIface");
    let iface_super = push_class(&mut iface_pool, b"java/lang/Object");
    let iface_name = push_utf8(&mut iface_pool, b"ping");
    let iface_desc = push_utf8(&mut iface_pool, b"()I");
    let iface = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![Member {
            access_flags: 0x0401,
            name_index: iface_name,
            descriptor_index: iface_desc,
            attributes: Vec::new(),
            code: None,
        }],
        constant_pool: iface_pool,
        access_flags: 0x0601, // public interface abstract
        this_class: iface_this,
        super_class: iface_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let mut caller_pool = vec![Constant::Unusable];
    let caller_this = push_class(&mut caller_pool, b"Caller");
    let caller_super = push_class(&mut caller_pool, b"java/lang/Object");
    let base_ref = push_class(&mut caller_pool, b"AbstractBase");
    let iface_ref = push_class(&mut caller_pool, b"EmptyIface");
    let work_ref = push_methodref(&mut caller_pool, base_ref, b"work", b"()I");
    let ping_ref = push_interface_methodref(&mut caller_pool, iface_ref, b"ping", b"()I");

    // callVirtual()I: pc 0: nop; pc 1: aconst_null; pc 2: invokevirtual AbstractBase.work; pc 5: ireturn
    let virt_code = Box::leak(Box::new([0x00, 0x01, 0xb6, 0, 0, 0xac]));
    virt_code[3..5].copy_from_slice(&work_ref.to_be_bytes());
    // callIface()I: pc 0: iconst_0; pc 1: ifeq +10 (pc 11); pc 4: aconst_null; pc 5: invokeinterface EmptyIface.ping 1 0; pc 10: ireturn; pc 11: bipush 31; pc 13: ireturn
    let iface_code = Box::leak(Box::new([
        0x03, 0x99, 0x00, 0x0a, 0x01, 0xb9, 0, 0, 1, 0, 0xac, 0x10, 31, 0xac,
    ]));
    iface_code[6..8].copy_from_slice(&ping_ref.to_be_bytes());

    let caller = ClassFile {
        minor_version: 0,
        major_version: 45,
        methods: vec![
            simple_method(
                &mut caller_pool,
                0x0009,
                b"callVirtual",
                b"()I",
                2,
                0,
                virt_code,
            ),
            simple_method(
                &mut caller_pool,
                0x0009,
                b"callIface",
                b"()I",
                2,
                0,
                iface_code,
            ),
        ],
        constant_pool: caller_pool,
        access_flags: 0x0021,
        this_class: caller_this,
        super_class: caller_super,
        interfaces: Vec::new(),
        fields: Vec::new(),
        attributes: Vec::new(),
    };

    let classes = [base, bad_sub, iface, caller];
    let err = prepare_bundle_program(
        &classes,
        &[(b"Caller", b"callVirtual", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap_err();
    assert_eq!(err.kind, PrepareErrorKind::UnresolvedMethod);
    assert_eq!(err.pc, 2);

    let iface_program = prepare_bundle_program(
        &classes,
        &[(b"Caller", b"callIface", b"()I")],
        &[],
        BundleMode::Singleton,
    )
    .unwrap();
    let mut machine = IntMachine::new(iface_program);
    assert_eq!(machine.run(1_000), Some(31));
}
