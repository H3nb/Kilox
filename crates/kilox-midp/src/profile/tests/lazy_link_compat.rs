// SPDX-License-Identifier: GPL-3.0-only
//! Focused regressions for Track 2 `BundleMode::MidletSession` lazy linking
//! and verifier compatibility (and strict-mode / nearby-invalid boundaries).

use super::*;
use kilox_classfile::classfile::{ExceptionHandler, Member};

struct TestClass<'a> {
    pool: Vec<Constant<'a>>,
    this_class: u16,
    super_class: u16,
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

    fn add_super_init(&mut self, access_flags: u16) {
        let super_init = self.methodref(self.super_class, b"<init>", b"()V");
        let code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
        code[2..4].copy_from_slice(&super_init.to_be_bytes());
        self.method(access_flags, b"<init>", b"()V", 1, 1, code, Vec::new());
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
            interfaces: Vec::new(),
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

fn prepare_midlet(classes: &[ClassFile<'_>], name: &[u8]) -> Result<IntProgram, PrepareError> {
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
}

fn run_midlet_start_app(prog: IntProgram) -> SchedulerMachine {
    let mut vm = SchedulerMachine::new(prog).expect("valid scheduler");
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().expect("MIDlet receiver");
    assert_eq!(
        vm.spawn_callback(receiver, b"startApp", CallbackArgument::None),
        Ok(2)
    );
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    vm
}

#[test]
fn guarded_guest_midlet_creation_runs_untaken_throws_security_exception_and_rejects_invalid() {
    enum Case {
        GuardedUntaken,
        GuardedCaught,
        GuardedUncaught,
        UnconditionalEntry,
        AbstractMidlet,
    }

    let build = |case: Case| -> ClassFile<'static> {
        let mut c = TestClass::new(b"GuardedMidlet", b"javax/microedition/midlet/MIDlet");
        let sec_exc = c.class(b"java/lang/SecurityException");
        let super_init = c.methodref(c.super_class, b"<init>", b"()V");
        let self_init = c.methodref(c.this_class, b"<init>", b"()V");
        let inst_ref = c.fieldref(c.this_class, b"inst", b"LGuardedMidlet;");
        let trace_ref = c.fieldref(c.this_class, b"trace", b"I");
        c.field(0x0009, b"inst", b"LGuardedMidlet;");
        c.field(0x0009, b"trace", b"I");

        let init_code = if matches!(case, Case::GuardedUntaken) {
            patch(
                &[0x2a, 0xb7, 0, 0, 0x2a, 0xb3, 0, 0, 0xb1],
                &[(2, super_init), (6, inst_ref)],
            )
        } else {
            patch(&[0x2a, 0xb7, 0, 0, 0xb1], &[(2, super_init)])
        };
        c.method(0x0001, b"<init>", b"()V", 2, 1, init_code, Vec::new());

        let (start_code, start_handlers) = match case {
            Case::GuardedUntaken | Case::GuardedUncaught => (
                patch(
                    &[
                        0xb2, 0, 0, 0xc7, 0, 9, 0xbb, 0, 0, 0xb7, 0, 0, 0x10, 42, 0xb3, 0, 0, 0xb1,
                    ],
                    &[
                        (1, inst_ref),
                        (7, c.this_class),
                        (10, self_init),
                        (15, trace_ref),
                    ],
                ),
                Vec::new(),
            ),
            Case::GuardedCaught => (
                patch(
                    &[
                        0xb2, 0, 0, 0xc7, 0, 9, 0xbb, 0, 0, 0xb7, 0, 0, 0xb1, 0x57, 0x10, 77, 0xb3,
                        0, 0, 0xb1,
                    ],
                    &[
                        (1, inst_ref),
                        (7, c.this_class),
                        (10, self_init),
                        (17, trace_ref),
                    ],
                ),
                vec![ExceptionHandler {
                    start_pc: 6,
                    end_pc: 12,
                    handler_pc: 13,
                    catch_type: sec_exc,
                }],
            ),
            Case::UnconditionalEntry => (
                patch(
                    &[0xbb, 0, 0, 0xb7, 0, 0, 0xb1],
                    &[(1, c.this_class), (4, self_init)],
                ),
                Vec::new(),
            ),
            Case::AbstractMidlet => (
                patch(
                    &[0xb2, 0, 0, 0xc7, 0, 9, 0xbb, 0, 0, 0xb7, 0, 0, 0xb1],
                    &[(1, inst_ref), (7, c.super_class), (10, super_init)],
                ),
                Vec::new(),
            ),
        };
        c.method(
            0x0004,
            b"startApp",
            b"()V",
            2,
            1,
            start_code,
            start_handlers,
        );
        c.add_empty_pause_destroy();
        c.finish()
    };

    let vm = run_midlet_start_app(
        prepare_midlet(&[build(Case::GuardedUntaken)], b"GuardedMidlet").expect("guarded untaken"),
    );
    assert_eq!(vm.engine.static_field(b"trace", b"I"), Some(Value::Int(42)));

    let vm = run_midlet_start_app(
        prepare_midlet(&[build(Case::GuardedCaught)], b"GuardedMidlet").expect("guarded caught"),
    );
    assert_eq!(vm.engine.static_field(b"trace", b"I"), Some(Value::Int(77)));

    let vm = run_midlet_start_app(
        prepare_midlet(&[build(Case::GuardedUncaught)], b"GuardedMidlet")
            .expect("guarded uncaught"),
    );
    let Some(SchedulerTerminalOutcome::Uncaught(exc_id)) = vm.thread_terminal_outcome(2) else {
        panic!("expected uncaught SecurityException");
    };
    assert_eq!(
        heap_object(&vm.engine.objects, exc_id).map(|o| o.class),
        Some(ClassId::SecurityException)
    );

    assert_eq!(
        prepare_midlet(&[build(Case::UnconditionalEntry)], b"GuardedMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("guest MIDlet creation unsupported")
    );
    assert_eq!(
        prepare_midlet(&[build(Case::AbstractMidlet)], b"GuardedMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn cross_package_field_and_static_method_linkage_defer_only_in_midlet_mode() {
    let mut target = TestClass::new(b"pkg_b/Target", b"java/lang/Object");
    target.field(0x0000, b"pkgSecret", b"I");
    target.add_super_init(0x0001);
    target.method(0x0002, b"privInstance", b"()V", 0, 1, &[0xb1], Vec::new());
    let target = target.finish();

    let build_strict_caller = |field_case: bool| -> ClassFile<'static> {
        let mut c = TestClass::new(b"pkg_a/StrictCaller", b"java/lang/Object");
        let target_cls = c.class(b"pkg_b/Target");
        let field_ref = c.fieldref(target_cls, b"pkgSecret", b"I");
        let method_ref = c.methodref(target_cls, b"privInstance", b"()V");
        let code = if field_case {
            patch(
                &[0x03, 0x99, 0, 8, 0x01, 0xb4, 0, 0, 0xac, 0x08, 0xac],
                &[(6, field_ref)],
            )
        } else {
            patch(
                &[0x03, 0x99, 0, 6, 0xb8, 0, 0, 0x08, 0xac],
                &[(5, method_ref)],
            )
        };
        c.method(0x0009, b"entry", b"()I", 2, 0, code, Vec::new());
        c.finish()
    };

    assert_eq!(
        prepare_bundle_program(
            &[target.clone(), build_strict_caller(true)],
            &[(b"pkg_a/StrictCaller", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidFieldReference
    );
    assert_eq!(
        prepare_bundle_program(
            &[target.clone(), build_strict_caller(false)],
            &[(b"pkg_a/StrictCaller", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidMethodReference
    );

    let build_midlet_caller = |mode: u8| -> ClassFile<'static> {
        let mut c = TestClass::new(b"pkg_a/LinkMidlet", b"javax/microedition/midlet/MIDlet");
        let target_cls = c.class(b"pkg_b/Target");
        let field_ref = c.fieldref(target_cls, b"pkgSecret", b"I");
        let method_ref = c.methodref(target_cls, b"privInstance", b"()V");
        let flag_ref = c.fieldref(c.this_class, b"flag", b"I");
        c.field(0x0009, b"flag", b"I");
        c.add_super_init(0x0001);
        let start_code = match mode {
            0 => patch(
                &[
                    0xb2, 0, 0, 0x99, 0, 11, 0x01, 0xb4, 0, 0, 0x57, 0xb8, 0, 0, 0x10, 11, 0xb3, 0,
                    0, 0xb1,
                ],
                &[
                    (1, flag_ref),
                    (8, field_ref),
                    (12, method_ref),
                    (17, flag_ref),
                ],
            ),
            1 => patch(
                &[0xb2, 0, 0, 0x9a, 0, 6, 0xb8, 0, 0, 0xb1],
                &[(1, flag_ref), (7, method_ref)],
            ),
            _ => patch(&[0xb8, 0, 0, 0xb1], &[(1, method_ref)]),
        };
        c.method(0x0004, b"startApp", b"()V", 2, 1, start_code, Vec::new());
        c.add_empty_pause_destroy();
        c.finish()
    };

    let vm = run_midlet_start_app(
        prepare_midlet(
            &[target.clone(), build_midlet_caller(0)],
            b"pkg_a/LinkMidlet",
        )
        .expect("guarded midlet prepares"),
    );
    assert_eq!(vm.engine.static_field(b"flag", b"I"), Some(Value::Int(11)));

    let vm = run_midlet_start_app(
        prepare_midlet(
            &[target.clone(), build_midlet_caller(1)],
            b"pkg_a/LinkMidlet",
        )
        .expect("guarded taken prepares"),
    );
    let Some(SchedulerTerminalOutcome::Uncaught(exc_id)) = vm.thread_terminal_outcome(2) else {
        panic!("expected uncaught Error");
    };
    assert_eq!(
        heap_object(&vm.engine.objects, exc_id).map(|o| o.class),
        Some(ClassId::Error)
    );
    assert_eq!(
        prepare_midlet(&[target, build_midlet_caller(2)], b"pkg_a/LinkMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn non_entry_type_mismatch_defers_in_midlet_mode_while_entry_strict_and_structural_errors_fail() {
    let build_orphan_thread = |structural_underflow: bool| -> ClassFile<'static> {
        let mut c = TestClass::new(b"OrphanThread", b"java/lang/Thread");
        let midlet = c.class(b"javax/microedition/midlet/MIDlet");
        let outer_field = c.fieldref(c.this_class, b"outer", b"Lmissing/Outer;");
        let notify = c.methodref(midlet, b"notifyDestroyed", b"()V");
        c.field(0x0010, b"outer", b"Lmissing/Outer;");
        c.add_super_init(0x0001);
        let run_code: &'static [u8] = if structural_underflow {
            &[0x57, 0xb1]
        } else {
            patch(
                &[0x2a, 0xb4, 0, 0, 0xb6, 0, 0, 0xb1],
                &[(2, outer_field), (5, notify)],
            )
        };
        c.method(0x0001, b"run", b"()V", 2, 1, run_code, Vec::new());
        c.finish()
    };

    let build_host_midlet = |mode: u8| -> ClassFile<'static> {
        let mut c = TestClass::new(b"HostMidlet", b"javax/microedition/midlet/MIDlet");
        let orphan = c.class(b"OrphanThread");
        let orphan_init = c.methodref(orphan, b"<init>", b"()V");
        let orphan_run = c.methodref(orphan, b"run", b"()V");
        let notify = c.methodref(c.super_class, b"notifyDestroyed", b"()V");
        let broken_ref = c.methodref(c.this_class, b"broken", b"()Ljava/lang/String;");
        c.add_super_init(0x0001);
        let start_code: &'static [u8] = match mode {
            0 => &[0xb1],
            1 => patch(
                &[0xbb, 0, 0, 0x59, 0xb7, 0, 0, 0xb6, 0, 0, 0xb1],
                &[(1, orphan), (5, orphan_init), (8, orphan_run)],
            ),
            2 => patch(&[0x03, 0xb6, 0, 0, 0xb1], &[(2, notify)]),
            _ => patch(&[0xb8, 0, 0, 0x57, 0xb1], &[(1, broken_ref)]),
        };
        c.method(0x0004, b"startApp", b"()V", 2, 1, start_code, Vec::new());
        c.add_empty_pause_destroy();
        if mode == 3 {
            c.method(
                0x0009,
                b"broken",
                b"()Ljava/lang/String;",
                1,
                0,
                &[0x04, 0xb0],
                Vec::new(),
            );
        }
        c.finish()
    };

    let vm = run_midlet_start_app(
        prepare_midlet(
            &[build_host_midlet(0), build_orphan_thread(false)],
            b"HostMidlet",
        )
        .expect("orphan TypeMismatch deferred"),
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );

    let vm = run_midlet_start_app(
        prepare_midlet(
            &[build_host_midlet(1), build_orphan_thread(false)],
            b"HostMidlet",
        )
        .expect("deferred method prepares"),
    );
    let Some(SchedulerTerminalOutcome::Uncaught(exc_id)) = vm.thread_terminal_outcome(2) else {
        panic!("expected uncaught Error");
    };
    assert_eq!(
        heap_object(&vm.engine.objects, exc_id).map(|o| o.class),
        Some(ClassId::Error)
    );

    assert_eq!(
        prepare_midlet(&[build_host_midlet(2)], b"HostMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::TypeMismatch
    );
    assert_eq!(
        prepare_midlet(
            &[build_host_midlet(0), build_orphan_thread(true)],
            b"HostMidlet",
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::StackUnderflow
    );
    assert_eq!(
        prepare_midlet(&[build_host_midlet(3)], b"HostMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassReference
    );

    let mut s = TestClass::new(b"StrictType", b"java/lang/Object");
    let bad_ref = s.methodref(s.this_class, b"deadHelper", b"()Ljava/lang/String;");
    let entry = patch(
        &[0x03, 0x99, 0, 7, 0xb8, 0, 0, 0x57, 0x04, 0xac],
        &[(5, bad_ref)],
    );
    s.method(0x0009, b"entry", b"()I", 2, 0, entry, Vec::new());
    s.method(
        0x0009,
        b"deadHelper",
        b"()Ljava/lang/String;",
        1,
        0,
        &[0x04, 0xb0],
        Vec::new(),
    );
    assert_eq!(
        prepare_bundle_program(
            &[s.finish()],
            &[(b"StrictType", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::TypeMismatch
    );
}

#[test]
fn synchronized_constructor_remains_rejected_in_midlet_mode() {
    let mut c = TestClass::new(b"SyncCtorMidlet", b"javax/microedition/midlet/MIDlet");
    c.add_super_init(0x0021);
    c.method(0x0004, b"startApp", b"()V", 0, 1, &[0xb1], Vec::new());
    c.add_empty_pause_destroy();
    assert_eq!(
        prepare_midlet(&[c.finish()], b"SyncCtorMidlet")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("constructor outside supported void subset")
    );
}
