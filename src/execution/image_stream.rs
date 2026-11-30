// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Image.createImage(InputStream) as resumable guest reads and bounded decoding.

use super::*;
use crate::graphics::image::{PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES};
use lcdui::LcduiFault;
use std::io::{self, Read};

const NAME: &[u8] = b"createImage";
const DESCRIPTOR: &[u8] = b"(Ljava/io/InputStream;)Ljavax/microedition/lcdui/Image;";
const READ_NAME: &[u8] = b"readImageBytes";
const READ_DESCRIPTOR: &[u8] = b"(Ljava/io/InputStream;[Ljava/lang/Object;II)V";
const JPEG_NAME: &[u8] = b"readJpeg";
const JPEG_DESCRIPTOR: &[u8] =
    b"(Ljava/io/InputStream;[Ljava/lang/Object;I)Ljavax/microedition/lcdui/Image;";
const SEGMENT_BYTES: usize = 16 * 1024;
const SEGMENT_COUNT: usize = MAX_ENCODED_PNG_BYTES.div_ceil(SEGMENT_BYTES);
const PNG_HEADER_BYTES: usize = 33; // Signature and complete IHDR.
const CHUNK_HEADER_BYTES: usize = 8;
const CHUNK_CRC_BYTES: usize = 4;
const IO: LcduiFault = LcduiFault::Guest(ClassId::IoException);
const STORE_SEGMENTS_PC: usize = 6;
const CHECK_CURSOR_PC: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Segment,
    ReadSize,
    Advance,
    CheckByte,
    CheckHeader,
    IsJpeg,
    ByteAt,
    JpegHasLength,
    JpegSegmentEnd,
    ChunkEnd,
    IsEndChunk,
    Decode,
}

impl Call {
    fn op(self) -> Op {
        Op::Lcdui(LcduiCall::StreamImage(self))
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::Segment
            | Self::ByteAt
            | Self::JpegSegmentEnd
            | Self::ChunkEnd
            | Self::IsEndChunk
            | Self::Decode => &[Reference(ClassId::ObjectArray), Int],
            Self::CheckHeader | Self::IsJpeg => &[Reference(ClassId::ObjectArray)],
            Self::ReadSize => &[Int, Int],
            Self::Advance => &[Int, Int, Int],
            Self::CheckByte | Self::JpegHasLength => &[Int],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Segment => Some(ValueType::Reference(ClassId::ByteArray)),
            Self::Decode => Some(ValueType::Reference(ClassId::Image)),
            Self::CheckHeader => None,
            _ => Some(ValueType::Int),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::IoException && self != Self::Segment
    }
}

pub(super) fn resolves(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    (owner, name, descriptor) == (b"javax/microedition/lcdui/Image", NAME, DESCRIPTOR)
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method.owner == ClassId::Image
        && method.is_static
        && matches!(
            (method.name.as_slice(), method.descriptor.as_slice()),
            (NAME, DESCRIPTOR) | (READ_NAME, READ_DESCRIPTOR) | (JPEG_NAME, JPEG_DESCRIPTOR)
        )
}

pub(super) fn enqueue(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue.methods.iter().position(|method| {
        method
            .as_ref()
            .is_some_and(|m| generated(m) && m.name == NAME)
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
    queue.methods.push(Some(read_until(bulk, single)));
    let factory = queue.methods.len();
    let jpeg = factory + 1;
    queue.methods.push(Some(factory_method(read, jpeg)));
    queue.methods.push(Some(read_jpeg(read)));
    Ok(factory)
}

fn factory_method(read: usize, jpeg: usize) -> MethodProgram {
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
        Call::IsJpeg.op(),
        Op::ZeroBranch(Comparison::NotEqual, JPEG),
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::Push(PNG_HEADER_BYTES as i32),
        Op::Call(read),
        Op::LoadReference(1),
        Call::CheckHeader.op(),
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
        Call::ChunkEnd.op(),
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
        Call::IsEndChunk.op(),
        Op::ZeroBranch(Comparison::NotEqual, DECODE),
        Op::LoadInt(3),
        Op::StoreInt(2),
        Op::Goto(NEXT_CHUNK_PC),
        Op::LoadReference(1),
        Op::LoadInt(3),
        Call::Decode.op(),
        Op::ReturnReference,
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::Call(jpeg),
        Op::ReturnReference,
    ];
    method(
        (NAME, DESCRIPTOR, 0x0009),
        4,
        5,
        vec![ValueType::Reference(ClassId::InputStream)],
        ReturnType::Reference(ClassId::Image),
        &ops,
    )
}

fn read_jpeg(read: usize) -> MethodProgram {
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
        Call::ByteAt.op(),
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
            Call::JpegHasLength.op(),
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
            Call::JpegSegmentEnd.op(),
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
            Call::Decode.op(),
            Op::ReturnReference,
        ],
    ]
    .concat();
    use ValueType::{Int, Reference};
    method(
        (JPEG_NAME, JPEG_DESCRIPTOR, 0x000a),
        4,
        5,
        vec![
            Reference(ClassId::InputStream),
            Reference(ClassId::ObjectArray),
            Int,
        ],
        ReturnType::Reference(ClassId::Image),
        &ops,
    )
}

fn read_until(bulk: usize, single: usize) -> MethodProgram {
    const ADVANCE: usize = 24;
    const SINGLE: usize = 30;
    const DONE: usize = 39;
    let ops = [
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::CompareBranch(Comparison::Equal, DONE),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Call::ReadSize.op(),
        Op::StoreInt(7),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Call::Segment.op(),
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
        Call::Advance.op(),
        Op::StoreInt(2),
        Op::Goto(0),
        // A zero bulk result must not spin forever.
        Op::LoadReference(4),
        Op::LoadInt(5),
        Op::LoadReference(0),
        Op::CallInstance(single),
        Call::CheckByte.op(),
        Op::ArrayStore(ArrayKind::Byte),
        Op::Push(1),
        Op::StoreInt(6),
        Op::Goto(ADVANCE),
        Op::ReturnVoid,
    ];
    use ValueType::{Int, Reference};
    method(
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
    )
}

fn method(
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
        owner: ClassId::Image,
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

fn segments(objects: &[ObjectRecord], value: Value) -> Result<&[ObjectId], ExecutionError> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState);
    };
    match heap_object(objects, id) {
        Some(ObjectRecord {
            class: ClassId::ObjectArray,
            body: ObjectBody::ReferenceArray(array),
            ..
        }) if array.len() == SEGMENT_COUNT => Ok(array),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub(super) fn validate_frame(
    frame: &IntFrame,
    method: &MethodProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    if !generated(method) {
        return Ok(());
    }
    let buffer = if method.name == NAME && frame.position <= STORE_SEGMENTS_PC {
        if frame.position < STORE_SEGMENTS_PC {
            return Ok(());
        }
        frame.stack.last().copied()
    } else {
        frame.locals.get(1).copied().flatten()
    }
    .ok_or(CheckpointError::InvalidFrame)?;
    if !matches!(frame.locals.first(), Some(Some(Value::Object(_)))) {
        return Err(CheckpointError::InvalidFrame);
    }
    let slots = segments(objects, buffer).map_err(|_| CheckpointError::InvalidFrame)?;
    if method.name != NAME || frame.position >= CHECK_CURSOR_PC {
        let cursor = frame
            .locals
            .get(2)
            .copied()
            .flatten()
            .ok_or(CheckpointError::InvalidFrame)?;
        let received = offset(cursor).map_err(|_| CheckpointError::InvalidFrame)?;
        if received > 0 && slots[(received - 1) / SEGMENT_BYTES].0 == 0 {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }
    // Read buffers occupy a prefix and own distinct, increasing heap identities.
    let mut previous = 0;
    let mut gap = false;
    for &id in slots {
        if id.0 == 0 {
            gap = true;
        } else if gap || id.0 <= previous || segment_bytes(objects, id).is_err() {
            return Err(CheckpointError::InvalidObjectGraph);
        } else {
            previous = id.0;
        }
    }
    Ok(())
}

fn segment_bytes(objects: &[ObjectRecord], id: ObjectId) -> Result<&[i8], ExecutionError> {
    match heap_object(objects, id).map(|object| &object.body) {
        Some(ObjectBody::ByteArray(array)) if array.len() == SEGMENT_BYTES => Ok(array),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn read_range<const N: usize>(
    objects: &[ObjectRecord],
    segments: &[ObjectId],
    start: usize,
) -> Result<[u8; N], LcduiFault> {
    if start > MAX_ENCODED_PNG_BYTES - N {
        return Err(IO);
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let offset = start + index;
        let segment = segment_bytes(objects, segments[offset / SEGMENT_BYTES])?;
        *byte = segment[offset % SEGMENT_BYTES] as u8;
    }
    Ok(bytes)
}

fn png_dimensions(
    objects: &[ObjectRecord],
    segments: &[ObjectId],
) -> Result<(u32, u32), LcduiFault> {
    let header = read_range::<PNG_HEADER_BYTES>(objects, segments, 0)?;
    RasterImage::png_dimensions(&header).map_err(stream_error)
}

fn is_jpeg(objects: &[ObjectRecord], segments: &[ObjectId]) -> Result<bool, LcduiFault> {
    Ok(read_range::<2>(objects, segments, 0)? == [0xff, 0xd8])
}

struct SegmentReader<'a> {
    objects: &'a [ObjectRecord],
    slots: &'a [ObjectId],
    position: usize,
    length: usize,
}

impl<'a> SegmentReader<'a> {
    fn new(objects: &'a [ObjectRecord], slots: &'a [ObjectId], length: usize) -> Self {
        Self {
            objects,
            slots,
            length,
            position: 0,
        }
    }
}

impl Read for SegmentReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if self.position == self.length || output.is_empty() {
            return Ok(0);
        }
        let start = self.position % SEGMENT_BYTES;
        let id = self.slots[self.position / SEGMENT_BYTES];
        let segment = segment_bytes(self.objects, id).map_err(|_| io::ErrorKind::InvalidData)?;
        let count = output
            .len()
            .min(segment.len() - start)
            .min(self.length - self.position);
        for (out, &byte) in output[..count]
            .iter_mut()
            .zip(&segment[start..start + count])
        {
            *out = byte as u8;
        }
        self.position += count;
        Ok(count)
    }
}

fn image_dimensions(
    objects: &[ObjectRecord],
    slots: &[ObjectId],
    length: usize,
) -> Result<(u32, u32), LcduiFault> {
    if length >= 2 && is_jpeg(objects, slots)? {
        RasterImage::jpeg_dimensions_from_reader(SegmentReader::new(objects, slots, length))
            .map_err(stream_error)
    } else if length >= PNG_HEADER_BYTES {
        png_dimensions(objects, slots)
    } else {
        Err(IO)
    }
}

fn stream_error(error: PngDecodeError) -> LcduiFault {
    match error {
        PngDecodeError::InvalidData => IO,
        other => lcdui::png_error(other),
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified integer operand")
    };
    value
}

fn offset(value: Value) -> Result<usize, LcduiFault> {
    usize::try_from(int(value))
        .ok()
        .filter(|&n| n <= MAX_ENCODED_PNG_BYTES)
        .ok_or(IO)
}

fn read_size(position: usize, end: usize) -> Result<usize, LcduiFault> {
    let remaining = end
        .checked_sub(position)
        .filter(|&size| size > 0)
        .ok_or(IO)?;
    Ok(remaining.min(SEGMENT_BYTES - position % SEGMENT_BYTES))
}

fn segment_index(value: Value) -> Result<usize, ExecutionError> {
    usize::try_from(int(value))
        .ok()
        .map(|pos| pos / SEGMENT_BYTES)
        .filter(|&index| index < SEGMENT_COUNT)
        .ok_or(ExecutionError::InvalidHeapState)
}

pub(super) fn allocation_need(
    call: Call,
    args: &[Value],
    objects: &[ObjectRecord],
) -> Option<gc::AllocationNeed> {
    match call {
        Call::Segment => {
            let index = segment_index(args[1]).ok()?;
            let segments = segments(objects, args[0]).ok()?;
            (segments[index].0 == 0).then_some(gc::AllocationNeed::Array(SEGMENT_BYTES))
        }
        Call::Decode => {
            let dimensions = offset(args[1]).ok().and_then(|length| {
                image_dimensions(objects, segments(objects, args[0]).ok()?, length).ok()
            });
            Some(match dimensions {
                Some((w, h)) => gc::AllocationNeed::Image(w as usize * h as usize * 4),
                None => gc::AllocationNeed::Object,
            })
        }
        _ => Some(gc::AllocationNeed::Object),
    }
}

impl IntMachine {
    pub(super) fn call_image_stream(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        let result = match call {
            Call::Segment => {
                let segment = segment_index(args[1])?;
                let mut id = segments(&self.objects, args[0])?[segment];
                if id.0 == 0 {
                    id = self.allocate_array(ClassId::ByteArray, SEGMENT_BYTES)?;
                    let array = self.lcdui_index(args[0], ClassId::ObjectArray)?;
                    let ObjectBody::ReferenceArray(slots) = &mut self.objects[array].body else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    slots[segment] = id;
                } else {
                    segment_bytes(&self.objects, id)?;
                }
                Value::Object(id)
            }
            Call::ReadSize => Value::Int(read_size(offset(args[0])?, offset(args[1])?)? as i32),
            Call::Advance => {
                let position = offset(args[0])?;
                let wanted = read_size(position, offset(args[1])?)?;
                let count = offset(args[2])?;
                if count == 0 || count > wanted {
                    return Err(IO);
                }
                Value::Int((position + count) as i32)
            }
            Call::CheckByte => {
                if !(0..=255).contains(&int(args[0])) {
                    return Err(IO);
                }
                args[0]
            }
            Call::CheckHeader => {
                png_dimensions(&self.objects, segments(&self.objects, args[0])?)?;
                return Ok(None);
            }
            Call::IsJpeg => {
                let slots = segments(&self.objects, args[0])?;
                Value::Int(i32::from(is_jpeg(&self.objects, slots)?))
            }
            Call::ByteAt => {
                let slots = segments(&self.objects, args[0])?;
                let [byte] = read_range::<1>(&self.objects, slots, offset(args[1])?)?;
                Value::Int(i32::from(byte))
            }
            Call::JpegHasLength => match int(args[0]) {
                // Byte stuffing, TEM, and restart markers have no length field.
                0x00 | 0x01 | 0xd0..=0xd7 => Value::Int(0),
                0xd8 => return Err(IO),
                _ => Value::Int(1),
            },
            Call::JpegSegmentEnd => {
                let slots = segments(&self.objects, args[0])?;
                let start = offset(args[1])?;
                let length =
                    u16::from_be_bytes(read_range::<2>(&self.objects, slots, start)?) as usize;
                let end = start + length;
                if length < 2 || end > MAX_ENCODED_PNG_BYTES {
                    return Err(IO);
                }
                Value::Int(end as i32)
            }
            Call::ChunkEnd | Call::IsEndChunk => {
                let segments = segments(&self.objects, args[0])?;
                let start = offset(args[1])?;
                let header = read_range::<CHUNK_HEADER_BYTES>(&self.objects, segments, start)?;
                let is_end = &header[4..] == b"IEND";
                if call == Call::IsEndChunk {
                    Value::Int(i32::from(is_end))
                } else {
                    let len = u32::from_be_bytes(header[..4].try_into().expect("chunk length"));
                    let end = start
                        .checked_add(CHUNK_HEADER_BYTES + CHUNK_CRC_BYTES)
                        .and_then(|offset| offset.checked_add(len as usize))
                        .filter(|&end| end <= MAX_ENCODED_PNG_BYTES)
                        .ok_or(IO)?;
                    if is_end && len != 0 {
                        return Err(IO);
                    }
                    Value::Int(end as i32)
                }
            }
            Call::Decode => self.decode_stream_image(args[0], offset(args[1])?)?,
        };
        Ok(Some(result))
    }

    fn decode_stream_image(&mut self, array: Value, length: usize) -> Result<Value, LcduiFault> {
        let slots = segments(&self.objects, array)?;
        let (width, height) = image_dimensions(&self.objects, slots, length)?;
        self.check_image_budget(width as i32, height as i32)?;
        self.reserve_lcdui_object()?;
        let slots = segments(&self.objects, array)?;
        if is_jpeg(&self.objects, slots)? {
            let image =
                RasterImage::from_jpeg_reader(SegmentReader::new(&self.objects, slots, length))
                    .map_err(stream_error)?;
            return Ok(self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)));
        }
        let mut encoded = Vec::new();
        encoded
            .try_reserve_exact(length)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for &id in &slots[..length.div_ceil(SEGMENT_BYTES)] {
            let bytes = segment_bytes(&self.objects, id)?;
            let count = (length - encoded.len()).min(SEGMENT_BYTES);
            encoded.extend(bytes[..count].iter().map(|&byte| byte as u8));
        }
        let image = RasterImage::from_png(&encoded).map_err(stream_error)?;
        Ok(self.commit_lcdui_object(ClassId::Image, ObjectBody::Image(image)))
    }
}
