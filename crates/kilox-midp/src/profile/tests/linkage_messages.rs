// SPDX-License-Identifier: GPL-3.0-only
//! Focused regressions for universal missing class / linkage detail messages
//! on `NoClassDefFoundError` and `ClassNotFoundException`.

use super::*;
use kilox_classfile::classfile::{ExceptionHandler, Member};

struct TestClass<'a> {
    pool: Vec<Constant<'a>>,
    this_class: u16,
    super_class: u16,
    interfaces: Vec<u16>,
    fields: Vec<Member<'a>>,
    methods: Vec<Member<'a>>,
}

impl<'a> TestClass<'a> {
    fn new(name: &'a [u8], super_name: &'a [u8]) -> Self {
        let mut pool = vec![Constant::Unusable];
        let this_class = Self::push_class(&mut pool, name);
        let super_class = Self::push_class(&mut pool, super_name);
        Self {
            pool,
            this_class,
            super_class,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
        }
    }

    fn push_utf8(pool: &mut Vec<Constant<'a>>, bytes: &'a [u8]) -> u16 {
        let idx = pool.len() as u16;
        pool.push(Constant::Utf8(bytes));
        idx
    }

    fn push_class(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
        let name_index = Self::push_utf8(pool, name);
        let idx = pool.len() as u16;
        pool.push(Constant::Class { name_index });
        idx
    }

    fn class(&mut self, name: &'a [u8]) -> u16 {
        Self::push_class(&mut self.pool, name)
    }

    fn string_const(&mut self, value: &'a [u8]) -> u16 {
        let string_index = Self::push_utf8(&mut self.pool, value);
        let idx = self.pool.len() as u16;
        self.pool.push(Constant::String { string_index });
        idx
    }

    fn add_interface(&mut self, name: &'a [u8]) {
        let iface = self.class(name);
        self.interfaces.push(iface);
    }

    fn nat(&mut self, name: &'a [u8], desc: &'a [u8]) -> u16 {
        let name_index = Self::push_utf8(&mut self.pool, name);
        let descriptor_index = Self::push_utf8(&mut self.pool, desc);
        let idx = self.pool.len() as u16;
        self.pool.push(Constant::NameAndType {
            name_index,
            descriptor_index,
        });
        idx
    }

    fn methodref(&mut self, class_index: u16, name: &'a [u8], desc: &'a [u8]) -> u16 {
        let name_and_type_index = self.nat(name, desc);
        let idx = self.pool.len() as u16;
        self.pool.push(Constant::Methodref {
            class_index,
            name_and_type_index,
        });
        idx
    }

    fn fieldref(&mut self, class_index: u16, name: &'a [u8], desc: &'a [u8]) -> u16 {
        let name_and_type_index = self.nat(name, desc);
        let idx = self.pool.len() as u16;
        self.pool.push(Constant::Fieldref {
            class_index,
            name_and_type_index,
        });
        idx
    }

    fn field(&mut self, access_flags: u16, name: &'a [u8], desc: &'a [u8]) {
        let name_index = Self::push_utf8(&mut self.pool, name);
        let descriptor_index = Self::push_utf8(&mut self.pool, desc);
        self.fields.push(Member {
            access_flags,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn method(
        &mut self,
        access_flags: u16,
        name: &'a [u8],
        desc: &'a [u8],
        max_stack: u16,
        max_locals: u16,
        instructions: &'a [u8],
        exceptions: Vec<ExceptionHandler>,
    ) {
        let name_index = Self::push_utf8(&mut self.pool, name);
        let descriptor_index = Self::push_utf8(&mut self.pool, desc);
        self.methods.push(Member {
            access_flags,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: Some(Code {
                max_stack,
                max_locals,
                instructions,
                exceptions,
                attributes: Vec::new(),
            }),
        });
    }

    fn add_super_init(&mut self) {
        let super_init = self.methodref(self.super_class, b"<init>", b"()V");
        let code = patch(&[0x2a, 0xb7, 0, 0, 0xb1], &[(2, super_init)]);
        self.method(0x0001, b"<init>", b"()V", 1, 1, code, Vec::new());
    }

    fn add_empty_pause_destroy(&mut self) {
        self.method(0x0004, b"pauseApp", b"()V", 0, 1, &[0xb1], Vec::new());
        self.method(0x0004, b"destroyApp", b"(Z)V", 0, 2, &[0xb1], Vec::new());
    }

    fn finish(self) -> ClassFile<'a> {
        ClassFile {
            minor_version: 0,
            major_version: 47,
            constant_pool: self.pool,
            access_flags: 0x0021,
            this_class: self.this_class,
            super_class: self.super_class,
            interfaces: self.interfaces,
            fields: self.fields,
            methods: self.methods,
            attributes: Vec::new(),
        }
    }
}

fn patch(bytes: &[u8], patches: &[(usize, u16)]) -> &'static [u8] {
    let buf: &'static mut [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    for &(off, val) in patches {
        buf[off..off + 2].copy_from_slice(&val.to_be_bytes());
    }
    buf
}

fn prepare_midlet(classes: &[ClassFile<'_>], name: &[u8]) -> IntProgram {
    let callbacks = [
        (b"startApp".as_slice(), b"()V".as_slice()),
        (b"pauseApp", b"()V"),
        (b"destroyApp", b"(Z)V"),
    ]
    .map(|(cb, descriptor)| CallbackEntry {
        receiver_class: name,
        name: cb,
        descriptor,
    });
    prepare_bundle_program_with_classlibs(
        classes,
        &[(name, b"<init>", b"()V")],
        &callbacks,
        BundleMode::MidletSession,
        &profile_bundles(),
    )
    .expect("midlet bundle prepares")
}

fn run_start_app(prog: IntProgram) -> SchedulerMachine {
    let mut vm = SchedulerMachine::new(prog).expect("valid scheduler");
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().expect("MIDlet receiver");
    assert_eq!(
        vm.spawn_callback(receiver, b"startApp", CallbackArgument::None),
        Ok(2)
    );
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    vm
}

fn read_static_string(vm: &SchedulerMachine, field_name: &[u8]) -> Option<String> {
    let Value::Object(id) = vm.static_field(field_name, b"Ljava/lang/String;")? else {
        return None;
    };
    let obj = heap_object(&vm.engine.objects, id)?;
    let ObjectBody::String { value, .. } = &obj.body else {
        return None;
    };
    Some(String::from_utf16_lossy(value.as_units()))
}

/// Builds a MIDlet whose `startApp()` catches `catch_class` around `try_body`
/// (guarded by a static zero flag so entry linkage screening permits it), and
/// stores `e.getMessage()` into static `capturedMsg` and `e.toString()` into
/// static `capturedStr`.
fn build_catching_midlet(
    name: &'static [u8],
    catch_class_name: &'static [u8],
    emit_try: impl FnOnce(&mut TestClass<'static>) -> Vec<u8>,
) -> ClassFile<'static> {
    let mut c = TestClass::new(name, b"javax/microedition/midlet/MIDlet");
    c.field(0x0009, b"guard", b"I");
    c.field(0x0009, b"capturedMsg", b"Ljava/lang/String;");
    c.field(0x0009, b"capturedStr", b"Ljava/lang/String;");
    let guard_ref = c.fieldref(c.this_class, b"guard", b"I");
    let msg_ref = c.fieldref(c.this_class, b"capturedMsg", b"Ljava/lang/String;");
    let str_ref = c.fieldref(c.this_class, b"capturedStr", b"Ljava/lang/String;");
    let catch_cls = c.class(catch_class_name);
    let throwable_cls = c.class(b"java/lang/Throwable");
    let get_msg = c.methodref(throwable_cls, b"getMessage", b"()Ljava/lang/String;");
    let to_str = c.methodref(throwable_cls, b"toString", b"()Ljava/lang/String;");
    c.add_super_init();

    let try_body = emit_try(&mut c);
    // Prefix: getstatic guard; ifne +end -> skipped when guard == 0 (never jumps,
    // just makes entry prefix conditional so prepare-time check allows it).
    // Bytecode layout:
    //   0: getstatic guard
    //   3: ifne handler_return (patched to final return)
    //   6: <try_body>
    //   6 + try_body.len(): return
    //   handler_pc:
    //     astore_1
    //     aload_1; invokevirtual Throwable.getMessage; putstatic capturedMsg
    //     aload_1; invokevirtual Throwable.toString;   putstatic capturedStr
    //     return
    let mut code = Vec::new();
    code.extend_from_slice(&[0xb2, 0, 0]);
    code[1..3].copy_from_slice(&guard_ref.to_be_bytes());
    let ifne_pos = code.len();
    code.extend_from_slice(&[0x9a, 0, 0]);
    let try_start = code.len() as u16;
    code.extend_from_slice(&try_body);
    let try_end = code.len() as u16;
    let normal_ret = code.len();
    code.push(0xb1);
    let handler_pc = code.len() as u16;
    let branch_off = (normal_ret - ifne_pos) as i16;
    code[ifne_pos + 1..ifne_pos + 3].copy_from_slice(&branch_off.to_be_bytes());
    code.push(0x4c); // astore_1
    code.push(0x2b); // aload_1
    code.push(0xb6);
    code.extend_from_slice(&get_msg.to_be_bytes());
    code.push(0xb3);
    code.extend_from_slice(&msg_ref.to_be_bytes());
    code.push(0x2b); // aload_1
    code.push(0xb6);
    code.extend_from_slice(&to_str.to_be_bytes());
    code.push(0xb3);
    code.extend_from_slice(&str_ref.to_be_bytes());
    code.push(0xb1);

    let leaked: &'static [u8] = Box::leak(code.into_boxed_slice());
    c.method(
        0x0004,
        b"startApp",
        b"()V",
        4,
        2,
        leaked,
        vec![ExceptionHandler {
            start_pc: try_start,
            end_pc: try_end,
            handler_pc,
            catch_type: catch_cls,
        }],
    );
    c.add_empty_pause_destroy();
    c.finish()
}

#[test]
fn unresolved_direct_class_sets_no_class_def_found_error_message() {
    let midlet = build_catching_midlet(
        b"DirectMissingMidlet",
        b"java/lang/NoClassDefFoundError",
        |c| {
            let missing = c.class(b"com/example/Missing");
            let mut out = vec![0xbb];
            out.extend_from_slice(&missing.to_be_bytes());
            out.push(0x57); // pop (unreachable)
            out
        },
    );
    let vm = run_start_app(prepare_midlet(&[midlet], b"DirectMissingMidlet"));
    assert_eq!(
        read_static_string(&vm, b"capturedMsg").as_deref(),
        Some("com/example/Missing")
    );
    assert_eq!(
        read_static_string(&vm, b"capturedStr").as_deref(),
        Some("java.lang.NoClassDefFoundError: com/example/Missing")
    );
}

#[test]
fn dropped_guest_classes_propagate_missing_interface_and_superclass_reasons() {
    let mut iface_adapter = TestClass::new(b"Adapter", b"java/lang/Object");
    iface_adapter.add_interface(b"com/nokia/mid/midlet/InvocationListener");
    iface_adapter.add_super_init();
    let iface_adapter = iface_adapter.finish();

    let mut bad_base = TestClass::new(b"BadBase", b"com/vendor/MissingBase");
    bad_base.add_super_init();
    let bad_base = bad_base.finish();

    let mut bad_child = TestClass::new(b"BadChild", b"BadBase");
    bad_child.add_super_init();
    let bad_child = bad_child.finish();

    let test_case = |midlet_name: &'static [u8], target: &'static [u8]| -> Option<String> {
        let midlet = build_catching_midlet(midlet_name, b"java/lang/NoClassDefFoundError", |c| {
            let cls = c.class(target);
            let mut out = vec![0xbb];
            out.extend_from_slice(&cls.to_be_bytes());
            out.push(0x57);
            out
        });
        let vm = run_start_app(prepare_midlet(
            &[
                midlet,
                iface_adapter.clone(),
                bad_base.clone(),
                bad_child.clone(),
            ],
            midlet_name,
        ));
        read_static_string(&vm, b"capturedMsg")
    };

    assert_eq!(
        test_case(b"DropIfaceMidlet", b"Adapter").as_deref(),
        Some("Adapter (missing interface com/nokia/mid/midlet/InvocationListener)")
    );
    assert_eq!(
        test_case(b"DropSuperMidlet", b"BadBase").as_deref(),
        Some("BadBase (missing superclass com/vendor/MissingBase)")
    );
    assert_eq!(
        test_case(b"DropChildMidlet", b"BadChild").as_deref(),
        Some("BadChild (extends dropped BadBase (missing superclass com/vendor/MissingBase))")
    );
}

#[test]
fn missing_field_and_method_on_existing_class_format_member_detail() {
    let field_midlet = build_catching_midlet(
        b"MissingFieldMidlet",
        b"java/lang/NoClassDefFoundError",
        |c| {
            let obj = c.class(b"java/lang/Object");
            let fref = c.fieldref(obj, b"missingField", b"I");
            let mut out = vec![0xb2]; // getstatic
            out.extend_from_slice(&fref.to_be_bytes());
            out.push(0x57);
            out
        },
    );
    let vm = run_start_app(prepare_midlet(&[field_midlet], b"MissingFieldMidlet"));
    assert_eq!(
        read_static_string(&vm, b"capturedMsg").as_deref(),
        Some("java/lang/Object.missingFieldI")
    );

    let method_midlet = build_catching_midlet(
        b"MissingMethodMidlet",
        b"java/lang/NoClassDefFoundError",
        |c| {
            let obj = c.class(b"java/lang/Object");
            let mref = c.methodref(obj, b"missingMethod", b"()V");
            let mut out = vec![0x2a, 0xb6]; // aload_0; invokevirtual
            out.extend_from_slice(&mref.to_be_bytes());
            out
        },
    );
    let vm = run_start_app(prepare_midlet(&[method_midlet], b"MissingMethodMidlet"));
    assert_eq!(
        read_static_string(&vm, b"capturedMsg").as_deref(),
        Some("java/lang/Object.missingMethod()V")
    );
}

#[test]
fn class_for_name_sets_class_not_found_message_and_dropped_reason() {
    let mut dropped = TestClass::new(b"DroppedApi", b"java/lang/Object");
    dropped.add_interface(b"com/vendor/AbsentIface");
    dropped.add_super_init();
    let dropped = dropped.finish();

    let query = |midlet_name: &'static [u8], query_str: &'static [u8]| -> Option<String> {
        let midlet = build_catching_midlet(midlet_name, b"java/lang/ClassNotFoundException", |c| {
            let str_idx = c.string_const(query_str);
            let cls_cls = c.class(b"java/lang/Class");
            let for_name = c.methodref(
                cls_cls,
                b"forName",
                b"(Ljava/lang/String;)Ljava/lang/Class;",
            );
            let mut out = vec![0x13]; // ldc_w
            out.extend_from_slice(&str_idx.to_be_bytes());
            out.push(0xb8); // invokestatic Class.forName
            out.extend_from_slice(&for_name.to_be_bytes());
            out.push(0x57);
            out
        });
        let vm = run_start_app(prepare_midlet(&[midlet, dropped.clone()], midlet_name));
        read_static_string(&vm, b"capturedMsg")
    };

    assert_eq!(
        query(b"ForNameMissingMidlet", b"com.example.Missing").as_deref(),
        Some("com.example.Missing")
    );
    assert_eq!(
        query(b"ForNameDroppedMidlet", b"DroppedApi").as_deref(),
        Some("DroppedApi (missing interface com/vendor/AbsentIface)")
    );
}

#[test]
fn linkage_error_falls_back_to_null_message_when_heap_only_fits_exception_record() {
    let mut c = TestClass::new(b"TightHeapMidlet", b"javax/microedition/midlet/MIDlet");
    c.field(0x0009, b"guard", b"I");
    let guard_ref = c.fieldref(c.this_class, b"guard", b"I");
    let missing = c.class(b"com/example/Missing");
    c.add_super_init();
    let start_code = patch(
        &[0xb2, 0, 0, 0x9a, 0, 7, 0xbb, 0, 0, 0x57, 0xb1],
        &[(1, guard_ref), (7, missing)],
    );
    c.method(0x0004, b"startApp", b"()V", 2, 1, start_code, Vec::new());
    c.add_empty_pause_destroy();

    let prog = prepare_midlet(&[c.finish()], b"TightHeapMidlet");
    let mut vm = SchedulerMachine::new(prog).expect("valid scheduler");
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().expect("MIDlet receiver");
    assert_eq!(
        vm.spawn_callback(receiver, b"startApp", CallbackArgument::None),
        Ok(2)
    );
    // Shrink object_records so only 1 slot remains for NoClassDefFoundError itself
    // (not enough for a second detail String object).
    let exact_one_slot = vm.engine.objects.len() + 1;
    vm.engine.heap_limits.object_records = exact_one_slot;

    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    let ex = vm
        .thread_uncaught_exception(2)
        .expect("must still throw NoClassDefFoundError instead of OOM");
    assert_eq!(
        vm.exception_class_name(ex),
        Some("java.lang.NoClassDefFoundError")
    );
    assert_eq!(vm.throwable_message_string(ex), None);
}
