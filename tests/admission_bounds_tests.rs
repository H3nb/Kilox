// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    classfile::parse_class,
    execution::{
        PackageProgramError, PrepareErrorKind, ReferenceProgramError, SchedulerRunStop, Value,
    },
    session::{MidletError, MidletRuntime, SessionError},
    surface::Surface,
};
use std::io::Write;

const CLASS: &[u8] = b"AdmissionProbe";

fn words(bytes: &mut Vec<u8>, values: &[u16]) {
    bytes.extend(values.iter().flat_map(|word| word.to_be_bytes()));
}

fn utf8(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.push(1);
    words(bytes, &[value.len().try_into().unwrap()]);
    bytes.extend(value);
}

fn constant(bytes: &mut Vec<u8>, tag: u8, operands: &[u16]) {
    bytes.push(tag);
    words(bytes, operands);
}

fn method(bytes: &mut Vec<u8>, declaration: [u16; 3], frame: [u16; 2], code: &[u8], handlers: u16) {
    words(bytes, &declaration);
    words(bytes, &[1, 5]); // one Code attribute, CP index 5
    let attribute_bytes = (12 + code.len() + 8 * usize::from(handlers)) as u32;
    bytes.extend(attribute_bytes.to_be_bytes());
    words(bytes, &frame);
    bytes.extend((code.len() as u32).to_be_bytes());
    bytes.extend(code);
    words(bytes, &[handlers]);
    for _ in 0..handlers {
        words(bytes, &[0, 2, 2, 0]); // catch-all covering [0, 2), then handler at 2
    }
    words(bytes, &[0]); // Code attributes
}

fn probe(
    descriptor: &[u8],
    target_flags: u16,
    target_locals: u16,
    start: &[u8],
    start_stack: u16,
    handlers: u16,
) -> Vec<u8> {
    let mut bytes = 0xcafe_babeu32.to_be_bytes().to_vec();
    words(&mut bytes, &[0, 48, 22]);
    utf8(&mut bytes, CLASS); // 1
    constant(&mut bytes, 7, &[1]);
    utf8(&mut bytes, b"javax/microedition/midlet/MIDlet");
    constant(&mut bytes, 7, &[3]);
    utf8(&mut bytes, b"Code"); // 5
    utf8(&mut bytes, b"<init>");
    utf8(&mut bytes, b"()V");
    constant(&mut bytes, 12, &[6, 7]);
    constant(&mut bytes, 10, &[4, 8]); // MIDlet.<init>
    utf8(&mut bytes, b"startApp"); // 10
    utf8(&mut bytes, b"pauseApp");
    utf8(&mut bytes, b"destroyApp");
    utf8(&mut bytes, b"(Z)V");
    utf8(&mut bytes, b"target");
    utf8(&mut bytes, descriptor); // 15
    constant(&mut bytes, 12, &[14, 15]);
    constant(&mut bytes, 10, &[2, 16]); // AdmissionProbe.target
    utf8(&mut bytes, b"answer");
    utf8(&mut bytes, b"I");
    constant(&mut bytes, 12, &[18, 19]); // 20
    constant(&mut bytes, 9, &[2, 20]); // AdmissionProbe.answer
    words(&mut bytes, &[0x21, 2, 4, 0, 1]); // class header, one field
    words(&mut bytes, &[0x0009, 18, 19, 0]); // public static int answer
    words(&mut bytes, &[5]); // methods
    method(&mut bytes, [1, 6, 7], [1, 1], &[0x2a, 0xb7, 0, 9, 0xb1], 0);
    method(&mut bytes, [4, 10, 7], [start_stack, 1], start, handlers);
    method(&mut bytes, [4, 11, 7], [0, 1], &[0xb1], 0);
    method(&mut bytes, [4, 12, 13], [0, 2], &[0xb1], 0);
    let target_code = if descriptor == b"()I" {
        [0x10, 42, 0xac] // bipush 42; ireturn
    } else {
        [0x15, 254, 0xac] // iload 254; ireturn
    };
    method(
        &mut bytes,
        [target_flags, 14, 15],
        [1, target_locals],
        &target_code,
        0,
    );
    words(&mut bytes, &[0]); // class attributes
    bytes
}

fn open(class: &[u8]) -> Result<MidletRuntime, MidletError> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = archive.new_file("AdmissionProbe.class").start().unwrap();
    let mut content = config.wrap(entry);
    content.write_all(class).unwrap();
    let (entry, descriptor) = content.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let jar = archive.finish().unwrap();
    MidletRuntime::new(&jar, CLASS, Surface::new(1, 1, 0).unwrap())
}

fn prepare_error(class: &[u8]) -> PrepareErrorKind {
    let Err(MidletError::Session(SessionError::Program(PackageProgramError::Program(
        ReferenceProgramError::Prepare(error),
    )))) = open(class)
    else {
        panic!("expected a VM preparation error");
    };
    error.kind
}

fn starting(class: &[u8]) -> MidletRuntime {
    let mut vm = open(class).unwrap();
    vm.run(100).unwrap();
    vm.request_start().unwrap();
    vm
}

fn answer(vm: &MidletRuntime) -> Option<Value> {
    vm.session().scheduler().static_field(b"answer", b"I")
}

fn call_probe(instance: bool, excess: bool, max_stack: u16, target_locals: u16) -> Vec<u8> {
    let mut desc = vec![b'('];
    let mut code = Vec::new();
    if instance {
        code.push(0x2a); // aload_0, the receiver
    }
    for (parameter, push) in [(b'J', 0x09), (b'D', 0x0e)]
        .into_iter()
        .cycle()
        .take(if instance { 126 } else { 127 })
    {
        desc.push(parameter);
        code.push(push); // lconst_0 or dconst_0, two slots each
    }
    if instance {
        desc.push(b'I');
        code.push(0x03); // iconst_0
    }
    desc.push(b'I');
    code.extend([0x10, 42]); // bipush 42, the highest-index parameter
    if excess {
        desc.push(b'I');
        code.push(0x03);
    }
    desc.extend(b")I");
    let invoke = if instance { 0xb6 } else { 0xb8 };
    code.extend([invoke, 0, 17, 0xb3, 0, 21, 0xb1]); // call; putstatic answer; return
    let flags = if instance { 0x0001 } else { 0x0009 };
    probe(&desc, flags, target_locals, &code, max_stack, 0)
}

#[test]
fn jvm_argument_slot_boundary_executes_with_a_deep_operand_stack() {
    for instance in [false, true] {
        let class = call_probe(instance, false, 255, 255);
        let with_deep_operand_stack = || {
            let mut vm = starting(&class);
            let mut depth = 0;
            for _ in 0..200 {
                vm.step().unwrap();
                let scheduler = vm.session().scheduler();
                depth = scheduler
                    .thread_ids()
                    .filter_map(|id| scheduler.thread_frames(id)?.last())
                    .map(|frame| frame.operand_stack().len())
                    .max()
                    .unwrap_or(0);
                if depth > 100 {
                    break;
                }
            }
            assert!(depth > 100);
            assert_eq!(answer(&vm), Some(Value::Int(0)));
            vm
        };
        let mut vm = with_deep_operand_stack();
        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = vm.checkpoint().unwrap();
            let mut restored = open(&class).unwrap();
            restored.restore_checkpoint(&image).unwrap();
            assert_eq!(restored.checkpoint().unwrap(), image);
        }
        let mut restored = with_deep_operand_stack();
        assert_eq!(restored.run(1_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(answer(&restored), Some(Value::Int(42)));
        for _ in 0..200 {
            vm.step().unwrap();
            if answer(&vm) == Some(Value::Int(42)) {
                break;
            }
        }
        assert_eq!(answer(&vm), Some(Value::Int(42)));
    }
    assert!(matches!(
        prepare_error(&call_probe(false, true, 256, 256)),
        PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset")
    ));
    assert!(matches!(
        prepare_error(&call_probe(true, true, 256, 256)),
        PrepareErrorKind::UnsupportedMethod("descriptor exceeds JVM parameter slots")
    ));
}

#[test]
fn operand_stack_and_locals_obey_declared_and_host_bounds() {
    assert_eq!(
        prepare_error(&call_probe(false, false, 254, 255)),
        PrepareErrorKind::StackOverflow
    );
    assert_eq!(
        prepare_error(&call_probe(false, false, 256, 254)),
        PrepareErrorKind::InvalidLocal
    );
    let mut vm = starting(&call_probe(false, false, 256, 512));
    assert_eq!(vm.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(answer(&vm), Some(Value::Int(42)));
    for (stack, locals) in [(257, 512), (256, 513)] {
        assert_eq!(
            prepare_error(&call_probe(false, false, stack, locals)),
            PrepareErrorKind::UnsupportedMethod("resource budget exceeded")
        );
    }
}

#[test]
fn short_midlet_admits_the_full_classfile_exception_table_count() {
    let start = [0x01, 0xbf, 0x57, 0x10, 42, 0xb3, 0, 21, 0xb1];
    // aconst_null; athrow; pop the caught NPE; answer = 42; return
    let class = probe(b"()I", 9, 0, &start, 1, u16::MAX);
    let parsed = parse_class(&class).unwrap();
    assert_eq!(
        parsed.methods[1].code.as_ref().unwrap().exceptions.len(),
        usize::from(u16::MAX)
    );
    let mut vm = starting(&class);
    assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
    assert_eq!(answer(&vm), Some(Value::Int(42)));

    let mut long_start = start.to_vec();
    long_start.resize(usize::from(u16::MAX), 0); // maximum JVMS code_length
    let class = probe(b"()I", 9, 0, &long_start, 1, 257);
    assert_eq!(
        prepare_error(&class),
        PrepareErrorKind::UnsupportedExceptionHandler("handler verification budget exceeded")
    );

    // Even a handler that immediately pops its exception needs one stack slot.
    let class = probe(b"()I", 9, 0, &[0x00, 0xb1, 0x57, 0xb1], 0, 1);
    assert_eq!(prepare_error(&class), PrepareErrorKind::StackOverflow);
}
