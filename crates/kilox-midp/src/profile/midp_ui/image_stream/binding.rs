// SPDX-License-Identifier: GPL-3.0-only

use super::{Call, CHUNK_HEADER_BYTES, PNG_HEADER_BYTES, SEGMENT_BYTES, SEGMENT_COUNT};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    error, ArrayKind, BundleMethodQueue, ClassEnvironment, ClassId, Comparison, Instruction,
    MethodProgram, MidpClass, Op, PrepareError, PrepareErrorKind, ReturnType, ValueType,
};
use kilox_vm::execution::cldc::byte_io;

const NAME: &[u8] = b"createImage";
const DESCRIPTOR: &[u8] = b"(Ljava/io/InputStream;)Ljavax/microedition/lcdui/Image;";
const READ_NAME: &[u8] = b"readImageBytes";
const READ_DESCRIPTOR: &[u8] = b"(Ljava/io/InputStream;[Ljava/lang/Object;II)V";
const JPEG_NAME: &[u8] = b"readJpeg";
const JPEG_DESCRIPTOR: &[u8] =
    b"(Ljava/io/InputStream;[Ljava/lang/Object;I)Ljavax/microedition/lcdui/Image;";
pub(crate) fn resolves(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    (owner, name, descriptor) == (b"javax/microedition/lcdui/Image", NAME, DESCRIPTOR)
}

fn generated(method: &MethodProgram, owner: ClassId) -> bool {
    method.owner == owner
        && method.is_static
        && matches!(
            (method.name.as_slice(), method.descriptor.as_slice()),
            (NAME, DESCRIPTOR) | (READ_NAME, READ_DESCRIPTOR) | (JPEG_NAME, JPEG_DESCRIPTOR)
        )
}

pub(crate) fn enqueue(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let owner = queue.environment.midp_id(MidpClass::Image);
    if let Some(id) = queue.methods.iter().position(|method| {
        method
            .as_ref()
            .is_some_and(|m| generated(m, owner) && m.name == NAME)
    }) {
        return Ok(id);
    }
    let bulk = byte_io::virtual_site(queue, ClassId::InputStream, b"read", b"([BII)I", pc)?;
    let single = byte_io::virtual_site(queue, ClassId::InputStream, b"read", b"()I", pc)?;
    queue
        .methods
        .try_reserve(3)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let read = queue.methods.len();
    queue.methods.push(Some(read_until(
        bulk,
        single,
        owner,
        queue.environment,
        pc,
    )?));
    let factory = queue.methods.len();
    let jpeg = factory + 1;
    queue.methods.push(Some(factory_method(
        read,
        jpeg,
        owner,
        queue.environment,
        pc,
    )?));
    queue
        .methods
        .push(Some(read_jpeg(read, owner, queue.environment, pc)?));
    Ok(factory)
}

fn factory_method(
    read: usize,
    jpeg: usize,
    owner: ClassId,
    environment: &mut ClassEnvironment,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    const INIT: usize = 4;
    const NEXT_CHUNK_PC: usize = 26;
    const DECODE: usize = 51;
    const JPEG: usize = 55;
    let ops = [
        Op::LoadReference(0),
        Op::NullBranch(false, INIT),
        Op::PushNull,
        Op::Throw,
        Op::Push(SEGMENT_COUNT as i32),
        Op::NewArray(ArrayKind::Reference),
        Op::StoreReference(1),
        // JPEG's two-byte signature fits before the longer PNG header.
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::Push(0),
        Op::Push(2),
        Op::Call(read),
        Op::Push(2),
        Op::StoreInt(2),
        Op::LoadReference(1),
        Call::IsJpeg.op(environment, pc)?,
        Op::ZeroBranch(Comparison::NotEqual, JPEG),
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::Push(PNG_HEADER_BYTES as i32),
        Op::Call(read),
        Op::LoadReference(1),
        Call::CheckHeader.op(environment, pc)?,
        Op::Push(PNG_HEADER_BYTES as i32),
        Op::StoreInt(2),
        // Read the next PNG chunk header, then the declared data and CRC.
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(2),
        Op::Push(CHUNK_HEADER_BYTES as i32),
        Op::Add,
        Op::Call(read),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Call::ChunkEnd.op(environment, pc)?,
        Op::StoreInt(3),
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::Push(CHUNK_HEADER_BYTES as i32),
        Op::Add,
        Op::LoadInt(3),
        Op::Call(read),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Call::IsEndChunk.op(environment, pc)?,
        Op::ZeroBranch(Comparison::NotEqual, DECODE),
        Op::LoadInt(3),
        Op::StoreInt(2),
        Op::Goto(NEXT_CHUNK_PC),
        Op::LoadReference(1),
        Op::LoadInt(3),
        Call::Decode.op(environment, pc)?,
        Op::ReturnReference,
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::Call(jpeg),
        Op::ReturnReference,
    ];
    Ok(method(
        owner,
        (NAME, DESCRIPTOR, 0x0009),
        4,
        5,
        vec![ValueType::Reference(ClassId::InputStream)],
        ReturnType::Reference(owner),
        &ops,
    ))
}

fn read_jpeg(
    read: usize,
    owner: ClassId,
    environment: &mut ClassEnvironment,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    const PREFIX: usize = 0;
    const MARKER: usize = 15;
    const DECODE: usize = 57;
    let next_byte = [
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(2),
        Op::Push(1),
        Op::Add,
        Op::Call(read),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Call::ByteAt.op(environment, pc)?,
        Op::StoreInt(3),
        Op::Increment(2, 1),
    ];
    // Scan for 0xff, skip repeated 0xff fill bytes, then handle the marker code.
    let ops = [
        next_byte.as_slice(),
        &[
            Op::LoadInt(3),
            Op::Push(0xff),
            Op::CompareBranch(Comparison::NotEqual, PREFIX),
        ],
        &next_byte,
        &[
            Op::LoadInt(3),
            Op::Push(0xff),
            Op::CompareBranch(Comparison::Equal, MARKER),
            Op::LoadInt(3),
            Op::Push(0xd9),
            Op::CompareBranch(Comparison::Equal, DECODE),
            Op::LoadInt(3),
            Call::JpegHasLength.op(environment, pc)?,
            Op::ZeroBranch(Comparison::Equal, PREFIX),
            Op::LoadReference(0),
            Op::LoadReference(1),
            Op::LoadInt(2),
            Op::LoadInt(2),
            Op::Push(2),
            Op::Add,
            Op::Call(read),
            Op::LoadReference(1),
            Op::LoadInt(2),
            Call::JpegSegmentEnd.op(environment, pc)?,
            Op::StoreInt(3),
            Op::LoadReference(0),
            Op::LoadReference(1),
            Op::LoadInt(2),
            Op::Push(2),
            Op::Add,
            Op::LoadInt(3),
            Op::Call(read),
            Op::LoadInt(3),
            Op::StoreInt(2),
            Op::Goto(PREFIX),
            Op::LoadReference(1),
            Op::LoadInt(2),
            Call::Decode.op(environment, pc)?,
            Op::ReturnReference,
        ],
    ]
    .concat();
    use ValueType::{Int, Reference};
    Ok(method(
        owner,
        (JPEG_NAME, JPEG_DESCRIPTOR, 0x000a),
        4,
        5,
        vec![
            Reference(ClassId::InputStream),
            Reference(ClassId::ObjectArray),
            Int,
        ],
        ReturnType::Reference(owner),
        &ops,
    ))
}

fn read_until(
    bulk: usize,
    single: usize,
    owner: ClassId,
    environment: &mut ClassEnvironment,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    const ADVANCE: usize = 24;
    const SINGLE: usize = 30;
    const DONE: usize = 39;
    let ops = [
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::CompareBranch(Comparison::Equal, DONE),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Call::ReadSize.op(environment, pc)?,
        Op::StoreInt(7),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Call::Segment.op(environment, pc)?,
        Op::StoreReference(4),
        Op::LoadInt(2),
        Op::Push(SEGMENT_BYTES as i32),
        Op::Remainder,
        Op::StoreInt(5),
        Op::LoadReference(0),
        Op::LoadReference(4),
        Op::LoadInt(5),
        Op::LoadInt(7),
        Op::CallInstance(bulk),
        Op::StoreInt(6),
        Op::LoadInt(6),
        Op::Push(0),
        Op::CompareBranch(Comparison::Equal, SINGLE),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::LoadInt(6),
        Call::Advance.op(environment, pc)?,
        Op::StoreInt(2),
        Op::Goto(0),
        // A zero bulk result must not spin forever.
        Op::LoadReference(4),
        Op::LoadInt(5),
        Op::LoadReference(0),
        Op::CallInstance(single),
        Call::CheckByte.op(environment, pc)?,
        Op::ArrayStore(ArrayKind::Byte),
        Op::Push(1),
        Op::StoreInt(6),
        Op::Goto(ADVANCE),
        Op::ReturnVoid,
    ];
    use ValueType::{Int, Reference};
    Ok(method(
        owner,
        (READ_NAME, READ_DESCRIPTOR, 0x000a),
        8,
        4,
        vec![
            Reference(ClassId::InputStream),
            Reference(ClassId::ObjectArray),
            Int,
            Int,
        ],
        ReturnType::Void,
        &ops,
    ))
}

fn method(
    owner: ClassId,
    (name, descriptor, access_flags): (&[u8], &[u8], u16),
    max_locals: usize,
    max_stack: usize,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    ops: &[Op],
) -> MethodProgram {
    MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .iter()
            .copied()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner,
        access_flags,
        is_static: true,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}
