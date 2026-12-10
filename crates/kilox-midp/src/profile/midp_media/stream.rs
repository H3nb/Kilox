// SPDX-License-Identifier: GPL-3.0-only
//! Bounded buffering for MMAPI InputStreams.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_host::audio::MAX_ENCODED_AUDIO_BYTES;

use super::{Call, INPUT};
use crate::profile::vm::{
    distinct_objects_mut, object_index, ArrayKind, BundleMethodQueue, ClassId, Comparison,
    ExecutionError, IntMachine, MidpCall, ObjectBody, Op, PrepareError, Value,
};
use kilox_vm::execution::cldc::byte_io;

const INITIAL_STREAM_BUFFER_BYTES: i32 = 4096;

pub(super) fn factory(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<Vec<Op>, PrepareError> {
    let bulk = byte_io::virtual_site(queue, INPUT, b"read", b"([BII)I", pc)?;
    let single = byte_io::virtual_site(queue, INPUT, b"read", b"()I", pc)?;
    let limit = MAX_ENCODED_AUDIO_BYTES as i32;
    const LOOP: usize = 8;
    const READ: usize = 18;
    const AT_LIMIT: usize = 37;
    const FINISH: usize = 40;
    Ok(vec![
        Op::LoadReference(0),
        Op::LoadReference(1),
        MidpCall::Media(Call::CheckStream).op(queue.environment, pc)?,
        Op::Push(INITIAL_STREAM_BUFFER_BYTES),
        Op::NewArray(ArrayKind::Byte),
        Op::StoreReference(2),
        Op::Push(0),
        Op::StoreInt(3),
        // Grow only after filling the current buffer. Keep the guest's
        // virtual InputStream.read overrides in the dispatch path.
        Op::LoadInt(3),
        Op::LoadReference(2),
        Op::ArrayLength,
        Op::CompareBranch(Comparison::NotEqual, READ),
        Op::LoadInt(3),
        Op::Push(limit),
        Op::CompareBranch(Comparison::Equal, AT_LIMIT),
        Op::LoadReference(2),
        MidpCall::Media(Call::GrowStreamBuffer).op(queue.environment, pc)?,
        Op::StoreReference(2),
        Op::LoadReference(0),
        Op::LoadReference(2),
        Op::LoadInt(3),
        Op::LoadReference(2),
        Op::ArrayLength,
        Op::LoadInt(3),
        Op::Subtract,
        Op::CallInstance(bulk),
        Op::StoreInt(4),
        Op::LoadInt(4),
        Op::Push(-1),
        Op::CompareBranch(Comparison::Equal, FINISH),
        Op::LoadInt(4),
        Op::LoadInt(3),
        Op::LoadReference(2),
        Op::ArrayLength,
        MidpCall::Media(Call::Accumulate).op(queue.environment, pc)?,
        Op::StoreInt(3),
        Op::Goto(LOOP),
        Op::LoadReference(0),
        Op::CallInstance(single),
        MidpCall::Media(Call::CheckEnd).op(queue.environment, pc)?,
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadReference(2),
        Op::LoadInt(3),
        MidpCall::Media(Call::CreateStream).op(queue.environment, pc)?,
        Op::ReturnReference,
    ])
}

pub(super) fn capacity_after_growth(previous: usize) -> usize {
    previous.saturating_mul(2).min(MAX_ENCODED_AUDIO_BYTES)
}

pub(crate) trait MediaStreamExt {
    fn grow_media_stream_buffer(&mut self, buffer: Value) -> Result<Value, ExecutionError>;
}

impl MediaStreamExt for IntMachine {
    fn grow_media_stream_buffer(&mut self, buffer: Value) -> Result<Value, ExecutionError> {
        let Value::Object(id) = buffer else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let source = object_index(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        let ObjectBody::ByteArray(bytes) = &self.objects[source].body else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let capacity = capacity_after_growth(bytes.len());
        let target = self.objects.len();
        let new_id = self.allocate_array(ClassId::ByteArray, capacity)?;
        let (source, target) = distinct_objects_mut(&mut self.objects, source, target);
        let (ObjectBody::ByteArray(source), ObjectBody::ByteArray(target)) =
            (&source.body, &mut target.body)
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        target[..source.len()].copy_from_slice(source);
        Ok(Value::Object(new_id))
    }
}
