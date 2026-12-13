// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::profile::vm::MidpClass;

#[test]
fn platform_request_and_gcf_share_one_connection_not_found_exception() {
    let fixture = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/compiled/PlatformRequestMidlet.class"
    ));
    let with_gcf = parse_class(fixture).unwrap();
    let mut without_gcf = with_gcf.clone();
    for constant in &mut without_gcf.constant_pool {
        if matches!(constant, Constant::Utf8(name) if *name == http_connection::NOT_FOUND_NAME) {
            *constant = Constant::Utf8(b"java/io/IOException");
        }
    }
    for (class, gcf) in [(with_gcf, true), (without_gcf, false)] {
        let classes = [class];
        assert!(
            crate::profile::midp_profile::linker::lifecycle::references_midlet_platform_request(
                &classes
            )
        );
        assert_eq!(http_connection::referenced(&classes), gcf);
        let (environment, _) = build_class_environment(
            crate::profile::factory(),
            &classes,
            true,
            true,
            &mut Vec::new(),
        )
        .unwrap();
        let exceptions: Vec<_> = environment
            .users
            .iter()
            .filter(|class| {
                Some(class.id)
                    == environment
                        .midp_classes()
                        .get(MidpClass::ConnectionNotFoundException)
            })
            .collect();
        assert_eq!(exceptions.len(), 1);
        assert_eq!(exceptions[0].superclass, Some(ClassId::IoException));
    }
}

fn prepare_host_request(entry: &[u8]) -> IntProgram {
    IntProgram::prepare_reference_program_from_bytes(HOST_REQUEST, entry, b"()I")
        .expect("prepare original synthetic host-request fixture")
}

#[derive(Debug, PartialEq, Eq)]
struct HostMachineSnapshot {
    frames: Vec<IntFrame>,
    objects: Vec<ObjectRecord>,
    next_object_id: u64,
    static_fields: Vec<Value>,
    outcome: MachineOutcome,
    pending_host_call: Option<PendingHostCall>,
    next_request_sequence: u64,
    host_binding: HostBindingState,
}

fn host_state_snapshot(machine: &IntMachine) -> HostMachineSnapshot {
    HostMachineSnapshot {
        frames: machine.frames.clone(),
        objects: machine.objects.to_vec(),
        next_object_id: machine.next_object_id,
        static_fields: machine.static_fields.clone(),
        outcome: machine.outcome,
        pending_host_call: machine.pending_host_call,
        next_request_sequence: machine.next_request_sequence,
        host_binding: machine.host_binding,
    }
}

#[test]
fn native_echo_suspends_at_call_and_preserves_the_stack_prefix() {
    let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
    assert_eq!(machine.run(100), None);
    assert_eq!(machine.frame_pc(0), Some(3));
    let before = host_state_snapshot(&machine);
    assert_eq!(
        machine.step(),
        Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
    );
    assert_eq!(host_state_snapshot(&machine), before);

    let mut provider = test_provider(1, 2);
    assert_eq!(machine.bind_host(&mut provider), Ok(None));
    let Step::HostRequested(request) = machine.step() else {
        panic!("native invocation must suspend and return one request")
    };
    assert_eq!(request.operation, HostOperation::Echo);
    assert_eq!(request.argument, 7);
    assert_eq!(machine.frame_pc(0), Some(6));
    assert_eq!(machine.operand_stack(), &[Value::Int(5)]);
    assert_eq!(machine.step(), Step::AwaitingHost);
    assert_eq!(machine.run(100), None);
    assert_eq!(machine.pending_host_request(), Some(request));
    let before_mismatch = host_state_snapshot(&machine);
    assert_eq!(
        machine.complete_host_request(request.token, 8),
        Err(HostEventError::MismatchedEchoResult)
    );
    assert_eq!(host_state_snapshot(&machine), before_mismatch);
    machine
        .complete_host_request(request.token, 7)
        .expect("matching echo result resumes the saved call");
    assert_eq!(machine.frame_pc(0), Some(6));
    assert_eq!(machine.operand_stack(), &[Value::Int(5), Value::Int(7)]);
    assert_eq!(machine.run(10), Some(12));
}

#[test]
fn native_hook_admission_distinguishes_invalid_and_unsupported_flags() {
    let original = crate::classfile::parse_class(HOST_REQUEST).unwrap();
    let hook_index = original
        .methods
        .iter()
        .position(|method| original.utf8_bytes(method.name_index) == Some(b"hostEcho"))
        .unwrap();

    let mut ignored_reserved = original.clone();
    ignored_reserved.methods[hook_index].access_flags |= 0x0040;
    assert!(IntProgram::prepare_reference_program(&ignored_reserved, b"evaluate", b"()I").is_ok());

    for extra_flag in [0x0001, 0x0010, 0x0020, 0x0800] {
        let mut unsupported = original.clone();
        unsupported.methods[hook_index].access_flags |= extra_flag;
        assert!(matches!(
            IntProgram::prepare_reference_program(&unsupported, b"evaluate", b"()I"),
            Err(PrepareError {
                kind: PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset"),
                ..
            })
        ));
    }

    let mut conflicting_visibility = original.clone();
    conflicting_visibility.methods[hook_index].access_flags |= 0x0003;
    assert_eq!(
        IntProgram::prepare_reference_program(&conflicting_visibility, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    let mut abstract_native = original.clone();
    abstract_native.methods[hook_index].access_flags |= 0x0400;
    assert_eq!(
        IntProgram::prepare_reference_program(&abstract_native, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    let mut native_with_code = original;
    native_with_code.methods[hook_index].code = Some(Code {
        max_stack: 0,
        max_locals: 1,
        instructions: &[],
        exceptions: Vec::new(),
        attributes: Vec::new(),
    });
    assert_eq!(
        IntProgram::prepare_reference_program(&native_with_code, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidNativeMethod
    );

    let ordinary_code = [0x10, 9, 0xac];
    let mut ordinary_named_hook = crate::classfile::parse_class(HOST_REQUEST).unwrap();
    let ordinary_hook_index = ordinary_named_hook
        .methods
        .iter()
        .position(|method| ordinary_named_hook.utf8_bytes(method.name_index) == Some(b"hostEcho"))
        .unwrap();
    ordinary_named_hook.methods[ordinary_hook_index].access_flags &= !0x0100;
    ordinary_named_hook.methods[ordinary_hook_index].code = Some(Code {
        max_stack: 1,
        max_locals: 1,
        instructions: &ordinary_code,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    });
    let ordinary_program =
        IntProgram::prepare_reference_program(&ordinary_named_hook, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(ordinary_program).run(20), Some(14));
}

#[test]
fn callback_owner_activation_and_sequence_are_checked_independently() {
    let mut machine = IntMachine::new(prepare_host_request(b"twice"));
    let mut provider = test_provider(11, 12);
    machine.bind_host(&mut provider).unwrap();
    assert_eq!(machine.run(100), None);
    let first = machine.pending_host_request().unwrap();
    assert_eq!(first.token.sequence(), 1);
    machine.complete_host_request(first.token, 7).unwrap();
    assert_eq!(machine.run(100), None);
    let second = machine.pending_host_request().unwrap();
    assert_eq!(second.token.owner(), first.token.owner());
    assert_eq!(second.token.activation(), first.token.activation());
    assert_eq!(second.token.sequence(), 2);

    let before = host_state_snapshot(&machine);
    let wrong_owner = HostToken {
        owner: HostIdentity::new([99; 16]),
        activation: second.token.activation,
        sequence: second.token.sequence,
    };
    let wrong_activation = HostToken {
        owner: second.token.owner,
        activation: HostIdentity::new([98; 16]),
        sequence: second.token.sequence,
    };
    assert_eq!(
        machine.complete_host_request(wrong_owner, 7),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(
        machine.complete_host_request(wrong_activation, 7),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(
        machine.complete_host_request(first.token, 7),
        Err(HostEventError::StaleToken),
        "sequence 1 cannot satisfy sequence 2"
    );
    assert_eq!(host_state_snapshot(&machine), before);
    machine.complete_host_request(second.token, 7).unwrap();
    assert_eq!(machine.run(10), Some(14));
    assert_eq!(
        machine.complete_host_request(second.token, 7),
        Err(HostEventError::NoPendingRequest)
    );
}

#[test]
fn detached_fork_drops_callback_authority_and_rebind_reissues_only_pure_calls() {
    let mut original = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut original_provider = test_provider(21, 22);
    original.bind_host(&mut original_provider).unwrap();
    assert_eq!(original.run(100), None);
    let original_request = original.pending_host_request().unwrap();

    let mut detached = original.fork_detached();
    assert_ne!(
        detached, original,
        "active authority participates in equality"
    );
    assert_eq!(detached.pending_host_request(), None);
    assert_eq!(
        detached.complete_host_request(original_request.token, 7),
        Err(HostEventError::NoCallbackAuthority)
    );
    let mut detached_provider = test_provider(23, 24);
    let rebound = detached
        .bind_host(&mut detached_provider)
        .unwrap()
        .expect("pure pending call is reissued on binding");
    assert_ne!(rebound.token, original_request.token);
    assert_eq!(original.pending_host_request(), Some(original_request));

    original
        .complete_host_request(original_request.token, 7)
        .unwrap();
    detached.complete_host_request(rebound.token, 7).unwrap();
    assert_eq!(original.run(10), Some(12));
    assert_eq!(detached.run(10), Some(12));

    let mut unsupported = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut unsupported_provider = test_provider(31, 32);
    unsupported.bind_host(&mut unsupported_provider).unwrap();
    assert_eq!(unsupported.run(100), None);
    let mut detached_unsupported = unsupported.fork_detached();
    let mut forbidden_provider = test_provider(33, 34);
    assert_eq!(
        detached_unsupported.bind_host(&mut forbidden_provider),
        Err(HostBindingError::UnsupportedPendingResource)
    );
    assert_eq!(detached_unsupported.pending_host_request(), None);
}

#[test]
fn retired_host_binding_rejects_late_callbacks_without_mutation() {
    let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut provider = test_provider(25, 26);
    machine.bind_host(&mut provider).unwrap();
    assert_eq!(machine.run(100), None);
    let request = machine.pending_host_request().unwrap();

    machine.retire_host().unwrap();
    assert_eq!(machine.pending_host_request(), None);
    let mut fork = machine.fork_detached();
    assert_eq!(fork, machine, "forking a retired machine preserves closure");
    assert_eq!(
        fork.bind_host(&mut provider),
        Err(HostBindingError::Retired)
    );
    let before = host_state_snapshot(&machine);
    assert_eq!(
        machine.complete_host_request(request.token, 7),
        Err(HostEventError::NoCallbackAuthority)
    );
    assert_eq!(host_state_snapshot(&machine), before);
    assert_eq!(
        machine.bind_host(&mut provider),
        Err(HostBindingError::Retired)
    );
    assert_eq!(host_state_snapshot(&machine), before);
}

#[test]
fn exhausted_sequence_and_missing_binding_are_nonterminal_stops() {
    let mut missing = IntMachine::new(prepare_host_request(b"evaluate"));
    assert_eq!(missing.run(100), None);
    let pc = missing.frame_pc(0);
    assert_eq!(
        missing.step(),
        Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
    );
    assert_eq!(missing.frame_pc(0), pc);
    assert_eq!(missing.outcome, MachineOutcome::Running);

    let mut exhausted = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut provider = test_provider(41, 42);
    exhausted.bind_host(&mut provider).unwrap();
    while exhausted.frame_pc(0) != Some(3) {
        assert!(matches!(exhausted.step(), Step::Advanced { .. }));
    }
    exhausted.next_request_sequence = u64::MAX;
    let before = host_state_snapshot(&exhausted);
    assert_eq!(
        exhausted.step(),
        Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted)
    );
    assert_eq!(exhausted.run(100), None);
    assert_eq!(host_state_snapshot(&exhausted), before);
    assert_eq!(exhausted.outcome, MachineOutcome::Running);
}

#[test]
fn pending_echo_fork_preserves_long_caller_prefix() {
    let mut source = IntMachine::new(prepare_host_request(b"longPrefix"));
    let mut source_provider = test_provider(55, 56);
    source.bind_host(&mut source_provider).unwrap();
    assert_eq!(source.run(100), None);
    let source_request = source.pending_host_request().unwrap();
    assert_eq!(source_request.operation, HostOperation::Echo);
    assert_eq!(source.operand_stack(), &[Value::Long(5)]);
    let mut target = source.fork_detached();
    let mut target_provider = test_provider(57, 58);
    let rebound = target.bind_host(&mut target_provider).unwrap().unwrap();
    assert_ne!(rebound.token, source_request.token);
    assert_eq!(target.operand_stack(), &[Value::Long(5)]);
    target.complete_host_request(rebound.token, 7).unwrap();
    assert_eq!(target.run(10), Some(12));
}

#[test]
fn unsupported_host_requests_can_be_cancelled_or_failed() {
    let mut active = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut active_provider = test_provider(83, 84);
    active.bind_host(&mut active_provider).unwrap();
    assert_eq!(active.run(100), None);
    let request = active.pending_host_request().unwrap();
    assert_eq!(request.operation, HostOperation::UnsupportedResource);
    active.cancel_host_request(request.token).unwrap();
    assert_eq!(
        active.host_terminal_outcome(),
        Some(HostTerminalOutcome::Cancelled)
    );
    assert_eq!(
        active.cancel_host_request(request.token),
        Err(HostEventError::NoPendingRequest)
    );
    assert_eq!(active.run(10), None);

    let mut failed = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut failed_provider = test_provider(85, 86);
    failed.bind_host(&mut failed_provider).unwrap();
    assert_eq!(failed.run(100), None);
    let failed_request = failed.pending_host_request().unwrap();
    let wrong_token = HostToken {
        sequence: failed_request.token.sequence() + 1,
        ..failed_request.token
    };
    let before = host_state_snapshot(&failed);
    assert_eq!(
        failed.fail_host_request(wrong_token, 23),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(host_state_snapshot(&failed), before);
    failed.fail_host_request(failed_request.token, 23).unwrap();
    assert_eq!(
        failed.host_terminal_outcome(),
        Some(HostTerminalOutcome::Failed(23))
    );
    assert_eq!(
        failed.fail_host_request(failed_request.token, 23),
        Err(HostEventError::NoPendingRequest)
    );
}

#[test]
fn midlet_mode_defers_unresolved_invokevirtual_linkage_error_until_executed() {
    use kilox_classfile::classfile::Member;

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
    fn member<'a>(
        pool: &mut Vec<Constant<'a>>,
        flags: u16,
        name: &'a [u8],
        desc: &'a [u8],
        stack: u16,
        locals: u16,
        code: &'a [u8],
    ) -> Member<'a> {
        let (name_index, descriptor_index) = (utf8(pool, name), utf8(pool, desc));
        Member {
            access_flags: flags,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: Some(Code {
                max_stack: stack,
                max_locals: locals,
                instructions: code,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            }),
        }
    }

    let build_midlet = |execute_missing: bool| -> ClassFile<'static> {
        let mut pool = vec![Constant::Unusable];
        let this_class = class_cp(&mut pool, b"LinkageVirtualMidlet");
        let super_class = class_cp(&mut pool, b"javax/microedition/midlet/MIDlet");
        let super_init = methodref(&mut pool, super_class, b"<init>", b"()V");
        let obj_class = class_cp(&mut pool, b"java/lang/Object");
        let missing_ref = methodref(&mut pool, obj_class, b"missingVirtual", b"()V");

        // pc 0: aload_0; pc 1: invokespecial MIDlet.<init>; pc 4: iconst_{0|1};
        // pc 5: ifeq +7 -> pc 12 (return); pc 8: aload_0; pc 9: invokevirtual missingVirtual; pc 12: return
        let cond = if execute_missing { 0x04 } else { 0x03 };
        let init_code = Box::leak(Box::new([
            0x2a, 0xb7, 0, 0, cond, 0x99, 0x00, 0x07, 0x2a, 0xb6, 0, 0, 0xb1,
        ]));
        init_code[2..4].copy_from_slice(&super_init.to_be_bytes());
        init_code[10..12].copy_from_slice(&missing_ref.to_be_bytes());

        let methods = vec![
            member(&mut pool, 0x0001, b"<init>", b"()V", 2, 1, init_code),
            member(&mut pool, 0x0004, b"startApp", b"()V", 0, 1, &[0xb1]),
            member(&mut pool, 0x0004, b"pauseApp", b"()V", 0, 1, &[0xb1]),
            member(&mut pool, 0x0004, b"destroyApp", b"(Z)V", 0, 2, &[0xb1]),
        ];
        ClassFile {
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
        }
    };

    // Guarded path skips unresolved invokevirtual and completes constructor cleanly.
    let guarded_program = prepare_bundle_program_with_classlibs(
        &[build_midlet(false)],
        &[(b"LinkageVirtualMidlet", b"<init>", b"()V")],
        &[],
        BundleMode::MidletSession,
        &profile_bundles(),
    )
    .expect("guarded MIDlet prepares");
    let mut guarded = SchedulerMachine::new(guarded_program).expect("valid scheduler");
    assert_eq!(guarded.run(1_000), SchedulerRunStop::Complete);
    assert!(guarded.launch_receiver().is_some());

    // Active path throws NoClassDefFoundError at exact PC 9.
    let active_program = prepare_bundle_program_with_classlibs(
        &[build_midlet(true)],
        &[(b"LinkageVirtualMidlet", b"<init>", b"()V")],
        &[],
        BundleMode::MidletSession,
        &profile_bundles(),
    )
    .expect("active MIDlet prepares");
    let mut active = SchedulerMachine::new(active_program).expect("valid scheduler");
    assert_eq!(active.run(1_000), SchedulerRunStop::Complete);
    let root_id = active.contexts[0].id;
    let Some(SchedulerTerminalOutcome::Uncaught(exc_id)) = active.thread_terminal_outcome(root_id)
    else {
        panic!(
            "expected uncaught NoClassDefFoundError, got {:?}",
            active.thread_terminal_outcome(root_id)
        );
    };
    let exc_obj = heap_object(&active.engine.objects, exc_id).expect("exception object");
    assert_eq!(exc_obj.class, ClassId::NoClassDefFoundError);
    let top_pc = exc_obj
        .throwable_trace
        .as_deref()
        .and_then(|t| t.first())
        .map(|f| f.pc);
    assert_eq!(top_pc, Some(9));
}
