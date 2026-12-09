// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn cldc_runnable_dispatch_continues_through_guest_run() {
    let class_files = [RUNNABLE_PROOF, RUNNABLE_ACTION];
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &class_files,
        b"RunnableProof",
        b"dispatch",
        b"()I",
    )
    .unwrap();
    let environment = &program.class_environment;
    let runnable = environment
        .id_for_name(b"java/lang/Runnable")
        .expect("bootstrap Runnable is registered");
    let action = environment
        .id_for_name(b"RunnableAction")
        .expect("fixture implementation is in the closed bundle");
    let declaration = environment.class(runnable).expect("Runnable metadata");
    assert!(declaration.is_interface && declaration.is_abstract);
    assert_eq!(declaration.methods.len(), 1);
    assert_eq!(declaration.methods[0].name, b"run");
    assert_eq!(declaration.methods[0].descriptor, b"()V");
    assert_eq!(declaration.methods[0].access_flags, 0x0401);
    assert!(program.call_sites.iter().any(|site| {
        site.kind == CallKind::Interface
            && site.owner == runnable
            && site.name == b"run"
            && site.descriptor == b"()V"
            && site.targets.iter().any(|(class, _)| *class == action)
    }));

    let mut source = IntMachine::new(program);
    let mut reached_callback = false;
    for _ in 0..100 {
        if source.frames().len() == 2
            && source.frame_owner_name(1) == Some(b"RunnableAction".as_slice())
            && source.frame_method_signature(1) == Some((b"run".as_slice(), b"()V".as_slice()))
            && source.frame_pc(1).is_some_and(|pc| pc > 0)
        {
            reached_callback = true;
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert!(
        reached_callback,
        "guest Runnable.run()V frame was not reached"
    );
    assert_eq!(source.frame_pc(1), Some(3));
    assert_eq!(source.fork_detached().run(1_000), Some(42));
}

#[test]
fn independently_owned_invocation_state() {
    let program = verified(&[0x05, 0x06, 0x60, 0xac], 2).unwrap();
    let mut first = IntMachine::new(program.clone());
    let second = IntMachine::new(program);
    assert_eq!(first.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(first.operand_stack(), &[Value::Int(2)]);
    assert_eq!(second.pc(), 0);
    assert_eq!(second.operand_stack(), &[] as &[Value]);
    assert_eq!(first.run(3), Some(5));
}
