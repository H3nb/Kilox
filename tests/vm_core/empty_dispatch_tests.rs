// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};

const FINISH: (&[u8], &[u8]) = (b"finish", b"(I)I");

fn machine() -> IntMachine {
    let classes: &[&[u8]] = &[
        include_bytes!("../fixtures/compiled/EmptyDispatchProof.class"),
        include_bytes!("../fixtures/compiled/EmptyVirtual.class"),
        include_bytes!("../fixtures/compiled/EmptyInterface.class"),
    ];
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            classes,
            b"EmptyDispatchProof",
            b"answer",
            b"()I",
        )
        .unwrap(),
    )
}

fn assert_null_faults(vm: &IntMachine) {
    assert_eq!(vm.frame_method_signature(1), Some(FINISH));
    let mut methods = Vec::new();
    for field in [b"virtualFault".as_slice(), b"interfaceFault".as_slice()] {
        let Some(Value::Object(id)) = vm.static_field(field, b"Ljava/lang/NullPointerException;")
        else {
            panic!("missing caught NullPointerException");
        };
        assert_eq!(
            vm.exception_class_name(id),
            Some("java.lang.NullPointerException")
        );
        let trace = vm.throwable_trace(id).unwrap();
        assert_eq!(trace.len(), 2);
        assert_eq!(trace[1].pc(), 7);
        methods.push(trace[1].method_id());
    }
    assert_ne!(methods[0], methods[1]);
}

fn after_null_dispatch() -> IntMachine {
    let mut vm = machine();
    for _ in 0..200 {
        if vm.frame_method_signature(1) == Some(FINISH) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_null_faults(&vm);

    vm
}

#[test]
fn null_calls_with_no_concrete_receivers_keep_both_dispatch_traces() {
    let mut vm = after_null_dispatch();
    assert_eq!(vm.run(200), Some(42));
}

#[test]
fn declared_interface_method_without_implementation_faults_at_dispatch() {
    let concrete = include_bytes!("../fixtures/compiled/ConcreteInterface.class");
    let method_name = b"forward";
    let mut missing = concrete.to_vec();
    // Simulate a suite compiled against an earlier version of the interface.
    let position = missing
        .windows(method_name.len())
        .position(|bytes| bytes == method_name)
        .unwrap();
    missing[position..position + method_name.len()].copy_from_slice(b"renamed");

    let prepare = |implementation: &[u8]| {
        IntMachine::new(
            IntProgram::prepare_class_bundle_from_bytes(
                &[
                    include_bytes!("../fixtures/compiled/EmptyDispatchProof.class"),
                    include_bytes!("../fixtures/compiled/EmptyVirtual.class"),
                    include_bytes!("../fixtures/compiled/EmptyInterface.class"),
                    implementation,
                ],
                b"EmptyDispatchProof",
                b"concreteInterfaceCall",
                b"()I",
            )
            .unwrap(),
        )
    };
    assert_eq!(prepare(concrete).run(200), Some(36));
    let mut vm = prepare(&missing);
    for _ in 0..200 {
        if vm.static_field(b"linkageFault", b"Ljava/lang/Error;") != Some(Value::Null) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    let Some(Value::Object(fault)) = vm.static_field(b"linkageFault", b"Ljava/lang/Error;") else {
        panic!("missing caught linkage fault");
    };
    assert_eq!(vm.exception_class_name(fault), Some("java.lang.Error"));
    assert_eq!(vm.throwable_trace(fault).unwrap().last().unwrap().pc(), 7);
    let mut restored = vm.fork_detached();
    assert_eq!(restored.throwable_trace(fault), vm.throwable_trace(fault));
    assert_eq!(restored.run(200), Some(42));
}
