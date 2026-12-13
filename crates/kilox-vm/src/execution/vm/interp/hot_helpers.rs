// SPDX-License-Identifier: GPL-3.0-only
//! Focused fast-path helpers used by `hot_loop` to keep the dispatch loop
//! compact while preserving exact parity with `interpreter.rs`.

use std::collections::VecDeque;

use super::heap::ObjectHeap;
use super::hot_calls::ObjIdxCache;
use super::{
    byte_input, byte_io, decode_int_field, distinct_objects_mut, is_array_class,
    store_runtime_local, CallKind, ClassEnvironment, ClassId, ExecutionError, FieldProgram,
    IntMachine, MethodProgram, MonitorRecord, ObjectBody, ObjectId, ObjectRecord, Value, ValueType,
};

#[inline(always)]
pub(super) fn store_word_fast(
    locals: &mut [Option<Value>],
    index: usize,
    value: Value,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    incomplete_clean: &mut bool,
) {
    let prev = locals[index];
    match prev {
        Some(Value::Int(_) | Value::Float(_) | Value::Null) => {
            locals[index] = Some(value);
        }
        _ => {
            if check_incomplete && prev.is_some_and(|v| is_incomplete(objects, v)) {
                *incomplete_clean = false;
            }
            store_runtime_local(locals, index, value, 1);
        }
    }
}

#[inline(always)]
pub(super) fn store_wide_fast(
    locals: &mut [Option<Value>],
    index: usize,
    value: Value,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    incomplete_clean: &mut bool,
) {
    if check_incomplete
        && (locals[index].is_some_and(|v| is_incomplete(objects, v))
            || locals[index + 1].is_some_and(|v| is_incomplete(objects, v)))
    {
        *incomplete_clean = false;
    }
    store_runtime_local(locals, index, value, 2);
}

// Let the interpreter report an invariant fault at the original instruction.
macro_rules! hot_operand {
    ($value:expr) => {
        match $value {
            Some(value) => value,
            None => break,
        }
    };
}

pub(super) use hot_operand;

impl IntMachine {
    #[inline]
    pub(super) fn finish_hot_return(
        &mut self,
        value: Option<Value>,
        caller_presized_sp: Option<&mut usize>,
    ) -> Result<(), ExecutionError> {
        let returning = self.frames.pop().ok_or(ExecutionError::InternalInvariant(
            "hot return has no active frame",
        ))?;
        self.finish_exited_frame_inner(returning, false);
        if let Some(value) = value {
            let caller = self
                .frames
                .last_mut()
                .ok_or(ExecutionError::InternalInvariant(
                    "hot return has no caller frame",
                ))?;
            if let Some(sp) = caller_presized_sp {
                caller.stack[*sp] = value;
                *sp += 1;
            } else {
                caller.stack.push(value);
            }
        }
        Ok(())
    }
}

/// Mutable scheduler monitor state threaded into `IntMachine::run_hot_burst`.
pub struct HotMonitorContext<'a> {
    pub(super) thread_id: u64,
    pub(super) monitors: &'a mut [Option<MonitorRecord>],
    pub(super) active_monitors: &'a mut Vec<usize>,
    /// True when any context is waiting in `SchedulerBlock::ObjectWaitReacquire`.
    /// Invariant across a hot burst because wait/notify always fall back.
    pub(super) has_wait_reacquire: bool,
    /// Host-driven virtual wall-clock milliseconds, invariant across a single burst.
    pub(super) current_time_millis: Option<i64>,
}

#[inline(always)]
pub(super) fn is_incomplete(objects: &[ObjectRecord], value: Value) -> bool {
    match value {
        Value::UninitializedObject(_) => true,
        Value::Object(id) => {
            super::heap_object(objects, id).is_some_and(|object| !object.construction_complete)
        }
        _ => false,
    }
}

#[inline(always)]
fn monitor_ready_fast(object: &ObjectRecord) -> bool {
    object.construction_complete || matches!(object.class, ClassId::User(_))
}

#[inline(always)]
pub(super) fn read_byte_array_elem(
    objects: &ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    array_val: Value,
    index: i32,
    unsigned: bool,
) -> Option<i32> {
    let Value::Object(id) = array_val else {
        return None;
    };
    let obj_idx = obj_cache.lookup(objects, id)?;
    match &objects[obj_idx].body {
        ObjectBody::ByteArray(a) => a.get(index as usize).map(|&b| {
            if unsigned {
                i32::from(b as u8)
            } else {
                i32::from(b)
            }
        }),
        ObjectBody::BooleanArray(a) => a.get(index as usize).map(|&b| i32::from(b)),
        _ => None,
    }
}

#[inline(always)]
pub(super) fn read_int_array_elem(
    objects: &ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    array_val: Value,
    index: i32,
) -> Option<i32> {
    let Value::Object(id) = array_val else {
        return None;
    };
    let obj_idx = obj_cache.lookup(objects, id)?;
    let ObjectBody::IntArray(a) = &objects[obj_idx].body else {
        return None;
    };
    a.get(index as usize).copied()
}

#[inline(always)]
pub(super) fn can_elide_leaf_monitor(
    objects: &ObjectHeap,
    obj_idx: usize,
    ctx: &HotMonitorContext<'_>,
) -> bool {
    let Some(object) = objects.get(obj_idx) else {
        return false;
    };
    if !object.construction_complete {
        return false;
    }
    match ctx.monitors.get(obj_idx) {
        Some(None) => !ctx.has_wait_reacquire,
        Some(Some(monitor)) => {
            monitor.owner_thread == Some(ctx.thread_id)
                && monitor.reentry_count > 0
                && monitor.reentry_count < u32::MAX
        }
        None => false,
    }
}

/// Acquires an uncontended monitor in-place. Returns `false` without mutating
/// any state if the monitor is contended, not ready, or requires slow-path
/// error handling.
#[inline]
pub(super) fn try_acquire_uncontended(
    objects: &ObjectHeap,
    obj_idx: usize,
    ctx: &mut HotMonitorContext<'_>,
) -> bool {
    let Some(object) = objects.get(obj_idx) else {
        return false;
    };
    if !monitor_ready_fast(object) {
        return false;
    }
    let Some(slot) = ctx.monitors.get_mut(obj_idx) else {
        return false;
    };
    match slot {
        None => {
            if ctx.active_monitors.len() == ctx.active_monitors.capacity()
                && ctx.active_monitors.try_reserve(1).is_err()
            {
                return false;
            }
            *slot = Some(MonitorRecord {
                owner_thread: Some(ctx.thread_id),
                reentry_count: 1,
                entry_queue: VecDeque::new(),
            });
            if ctx
                .active_monitors
                .last()
                .is_none_or(|&last| last < obj_idx)
            {
                ctx.active_monitors.push(obj_idx);
            } else if let Err(pos) = ctx.active_monitors.binary_search(&obj_idx) {
                ctx.active_monitors.insert(pos, obj_idx);
            }
            true
        }
        Some(monitor) if monitor.owner_thread == Some(ctx.thread_id) => {
            let Some(next) = monitor.reentry_count.checked_add(1) else {
                return false;
            };
            monitor.reentry_count = next;
            true
        }
        Some(monitor) if monitor.owner_thread.is_none() && monitor.entry_queue.is_empty() => {
            monitor.owner_thread = Some(ctx.thread_id);
            monitor.reentry_count = 1;
            true
        }
        Some(_) => false,
    }
}

/// Releases one claim on an uncontended monitor held by `ctx.thread_id`,
/// verifying `reentry_count >= min_reentry` (structured locking parity).
/// Returns `false` without mutating any state if waiters must be woken or if
/// the slow path must report `IllegalMonitorStateException`/`InvalidMonitorState`.
#[inline]
pub(super) fn try_release_uncontended(
    objects: &ObjectHeap,
    obj_idx: usize,
    min_reentry: usize,
    ctx: &mut HotMonitorContext<'_>,
) -> bool {
    let Some(object) = objects.get(obj_idx) else {
        return false;
    };
    if !monitor_ready_fast(object) {
        return false;
    }
    let Some(slot) = ctx.monitors.get_mut(obj_idx) else {
        return false;
    };
    let Some(monitor) = slot.as_mut() else {
        return false;
    };
    if monitor.owner_thread != Some(ctx.thread_id) || (monitor.reentry_count as usize) < min_reentry
    {
        return false;
    }
    if monitor.reentry_count > 1 {
        monitor.reentry_count -= 1;
        return true;
    }
    if !monitor.entry_queue.is_empty() || ctx.has_wait_reacquire {
        return false;
    }
    *slot = None;
    if ctx.active_monitors.last() == Some(&obj_idx) {
        ctx.active_monitors.pop();
    } else if let Ok(pos) = ctx.active_monitors.binary_search(&obj_idx) {
        ctx.active_monitors.remove(pos);
    }
    true
}

/// Fast-path `AASTORE` for reference arrays. Returns `false` without mutating
/// any state on null array, out-of-bounds, or `ArrayStoreException`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn try_astore_ref_fast(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    class_env: &ClassEnvironment,
    array_val: Value,
    index: i32,
    reference: Value,
    check_incomplete: bool,
    incomplete_clean: &mut bool,
) -> bool {
    let Value::Object(arr_id) = array_val else {
        return false;
    };
    let Some(arr_idx) = obj_cache.lookup(objects, arr_id) else {
        return false;
    };
    let arr_class = objects[arr_idx].class;
    let Some(arr_len) = objects[arr_idx].array_len() else {
        return false;
    };
    let idx = index as usize;
    if idx >= arr_len {
        return false;
    }
    let store_id = match reference {
        Value::Null => ObjectId(0),
        Value::Object(val_id) => {
            let Some(val_idx) = obj_cache.lookup(objects, val_id) else {
                return false;
            };
            if arr_class != ClassId::ObjectArray {
                let Some(component) = class_env.reference_component(arr_class) else {
                    return false;
                };
                let val_class = objects[val_idx].class;
                if val_class != component && !class_env.is_assignable(val_class, component) {
                    return false;
                }
            }
            val_id
        }
        _ => return false,
    };
    let ObjectBody::ReferenceArray(values) = &mut objects[arr_idx].body else {
        return false;
    };
    let previous = values[idx];
    values[idx] = store_id;
    if check_incomplete
        && previous.0 != 0
        && objects
            .index_of(previous)
            .is_some_and(|idx| !objects[idx].construction_complete)
    {
        *incomplete_clean = false;
    }
    true
}

/// Fast-path `PutField` for reference fields on an exact `field.owner` instance.
/// Returns `false` without mutating any state on null, subclass, or type mismatch.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn try_put_field_ref_fast(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    class_env: &ClassEnvironment,
    field: &FieldProgram,
    receiver: Value,
    value: Value,
    check_incomplete: bool,
    incomplete_clean: &mut bool,
) -> bool {
    let Value::Object(recv_id) = receiver else {
        return false;
    };
    let Some(obj_idx) = obj_cache.lookup(objects, recv_id) else {
        return false;
    };
    let obj_class = objects[obj_idx].class;
    if obj_class != field.owner && !class_env.is_assignable(obj_class, field.owner) {
        return false;
    }
    let ValueType::Reference(expected) = field.value_type else {
        return false;
    };
    let encoded = match value {
        Value::Null => 0u64,
        Value::Object(val_id) => {
            let Some(val_idx) = obj_cache.lookup(objects, val_id) else {
                return false;
            };
            let val_class = objects[val_idx].class;
            if val_class != expected
                && expected != ClassId::Object
                && !class_env.is_assignable(val_class, expected)
            {
                return false;
            }
            val_id.0
        }
        _ => return false,
    };
    let Some(fields) = objects[obj_idx].instance_fields_mut() else {
        return false;
    };
    let cell = &mut fields[field.slot];
    let previous = *cell;
    *cell = encoded;
    if check_incomplete
        && previous != 0
        && is_incomplete(objects, Value::Object(ObjectId(previous)))
    {
        *incomplete_clean = false;
    }
    true
}

/// Fast-path `System.arraycopy` for same-class arrays (all primitive arrays and
/// exact-type reference arrays). Returns `false` without mutating any state on
/// any exception condition or cross-type reference array copy.
#[inline]
pub(super) fn try_array_copy_fast(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    source: Value,
    source_offset: i32,
    destination: Value,
    destination_offset: i32,
    length: i32,
) -> bool {
    if source_offset < 0 || destination_offset < 0 || length < 0 {
        return false;
    }
    let (Value::Object(src_id), Value::Object(dst_id)) = (source, destination) else {
        return false;
    };
    let Some(src_idx) = obj_cache.lookup(objects, src_id) else {
        return false;
    };
    let Some(dst_idx) = obj_cache.lookup(objects, dst_id) else {
        return false;
    };
    let src_class = objects[src_idx].class;
    if src_class != objects[dst_idx].class || !is_array_class(src_class) {
        return false;
    }
    let Some(src_len) = objects[src_idx].array_len() else {
        return false;
    };
    let Some(dst_len) = objects[dst_idx].array_len() else {
        return false;
    };
    let src_off = source_offset as usize;
    let dst_off = destination_offset as usize;
    let len = length as usize;
    let Some(src_end) = src_off.checked_add(len).filter(|&end| end <= src_len) else {
        return false;
    };
    let Some(dst_end) = dst_off.checked_add(len).filter(|&end| end <= dst_len) else {
        return false;
    };
    if src_idx == dst_idx {
        match &mut objects[src_idx].body {
            ObjectBody::ByteArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::CharArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::IntArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::ShortArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::BooleanArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::LongArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::FloatArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::DoubleArray(v) => v.copy_within(src_off..src_end, dst_off),
            ObjectBody::ReferenceArray(v) => v.copy_within(src_off..src_end, dst_off),
            _ => return false,
        }
    } else {
        let (src_obj, dst_obj) = distinct_objects_mut(objects, src_idx, dst_idx);
        match (&src_obj.body, &mut dst_obj.body) {
            (ObjectBody::ByteArray(from), ObjectBody::ByteArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::CharArray(from), ObjectBody::CharArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::IntArray(from), ObjectBody::IntArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::ShortArray(from), ObjectBody::ShortArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::BooleanArray(from), ObjectBody::BooleanArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::LongArray(from), ObjectBody::LongArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::FloatArray(from), ObjectBody::FloatArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::DoubleArray(from), ObjectBody::DoubleArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            (ObjectBody::ReferenceArray(from), ObjectBody::ReferenceArray(to)) => {
                to[dst_off..dst_end].copy_from_slice(&from[src_off..src_end]);
            }
            _ => return false,
        }
    }
    true
}

/// Fast-path `String.getChars(int, int, char[], int)`. Returns `false` without
/// mutating any state on null, invalid range, or out-of-bounds.
#[inline]
pub(super) fn try_string_get_chars_fast(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    args: &[Value],
) -> bool {
    let [Value::Object(src_id), Value::Int(src_begin), Value::Int(src_end), Value::Object(dst_id), Value::Int(dst_begin)] =
        *args
    else {
        return false;
    };
    let Some(src_idx) = obj_cache.lookup(objects, src_id) else {
        return false;
    };
    let Some(dst_idx) = obj_cache.lookup(objects, dst_id) else {
        return false;
    };
    if src_idx == dst_idx {
        return false;
    }
    if objects[src_idx].class != ClassId::String || !objects[src_idx].construction_complete {
        return false;
    }
    let (source, destination) = distinct_objects_mut(objects, src_idx, dst_idx);
    let (ObjectBody::String { value, .. }, ObjectBody::CharArray(units)) =
        (&source.body, &mut destination.body)
    else {
        return false;
    };
    value
        .get_chars(src_begin, src_end, units, dst_begin)
        .is_ok()
}

#[inline(always)]
pub(super) fn try_cached_string_literal(
    objects: &ObjectHeap,
    literal_string_ids: &[Option<ObjectId>],
    idx: u32,
) -> Option<ObjectId> {
    let id = *literal_string_ids.get(idx as usize)?.as_ref()?;
    let obj = objects.get(objects.index_of(id)?)?;
    matches!(obj.body, ObjectBody::String { interned: true, .. }).then_some(id)
}

#[inline(always)]
pub(super) fn try_boxed_int_value(
    objects: &ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    value: Value,
) -> Option<i32> {
    let Value::Object(id) = value else {
        return None;
    };
    let obj = objects.get(obj_cache.lookup(objects, id)?)?;
    if obj.class != ClassId::BoxedInteger || !obj.construction_complete {
        return None;
    }
    let [raw] = obj.instance_fields()? else {
        return None;
    };
    Some(decode_int_field(*raw))
}

/// Returns whether `callee` itself is eligible for hot virtual/special dispatch
/// (pure bytecode or zero-alloc `PackageInputStream` read/skip/available fast path).
pub(super) fn method_is_fast_virtual(program: &super::IntProgram, callee: &MethodProgram) -> bool {
    let io_ok = match byte_io::native_call(callee) {
        None => true,
        Some(byte_io::IoCall::PackageInput(
            byte_input::Call::Read
            | byte_input::Call::ReadRange
            | byte_input::Call::Available
            | byte_input::Call::Skip,
        )) => true,
        Some(_) => false,
    };
    !callee.is_static
        && !callee.constructor
        && callee.native_hook.is_none()
        && program.direct_profile_call(callee).is_none()
        && io_ok
}

/// Verifies call-site signature and receiver assignability for a resolved target.
pub(super) fn call_virtual_target_signature_ok(
    program: &super::IntProgram,
    site: &super::CallSiteProgram,
    cls: ClassId,
    target: usize,
) -> bool {
    let Some(callee) = program.methods.get(target) else {
        return false;
    };
    let class_ok =
        site.kind == CallKind::Special || program.class_environment.is_assignable(cls, site.owner);
    class_ok
        && !callee.is_static
        && !callee.constructor
        && callee.name == site.name
        && callee.descriptor == site.descriptor
        && callee.parameters.len() == site.parameters.len()
}

/// Executes `PackageInputStream.{read()I, read([BII)I, available()I, skip(J)J}`
/// in-place without leaving `run_hot_burst`. Returns `None` without mutating any
/// state on error/closed stream/out-of-bounds so the slow interpreter throws exact
/// guest exceptions.
#[inline]
pub(super) fn try_package_input_call(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    obj_idx: usize,
    callee: &MethodProgram,
    args: &[Value],
) -> Option<Value> {
    let call = match (callee.name.as_slice(), callee.descriptor.as_slice()) {
        (b"read", b"()I") => byte_input::Call::Read,
        (b"read", b"([BII)I") => byte_input::Call::ReadRange,
        (b"available", b"()I") => byte_input::Call::Available,
        (b"skip", b"(J)J") => byte_input::Call::Skip,
        _ => return None,
    };
    match call {
        byte_input::Call::Read => {
            let ObjectBody::PackageInput(state) = &mut objects[obj_idx].body else {
                return None;
            };
            state.read_byte_fast().map(Value::Int)
        }
        byte_input::Call::Available => {
            let ObjectBody::PackageInput(state) = &objects[obj_idx].body else {
                return None;
            };
            state.available_fast().map(Value::Int)
        }
        byte_input::Call::Skip => {
            let [Value::Long(requested)] = *args else {
                return None;
            };
            let ObjectBody::PackageInput(state) = &mut objects[obj_idx].body else {
                return None;
            };
            state.skip_fast(requested).map(Value::Long)
        }
        byte_input::Call::ReadRange => {
            let [Value::Object(dst_id), Value::Int(off), Value::Int(len)] = *args else {
                return None;
            };
            let dst_idx = obj_cache.lookup(objects, dst_id)?;
            if dst_idx == obj_idx {
                return None;
            }
            let (src_rec, dst_rec) = distinct_objects_mut(objects, obj_idx, dst_idx);
            let (ObjectBody::PackageInput(state), ObjectBody::ByteArray(dst)) =
                (&mut src_rec.body, &mut dst_rec.body)
            else {
                return None;
            };
            state.read_range_fast(dst, off, len).map(Value::Int)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_heap(count: usize) -> ObjectHeap {
        let mut heap = ObjectHeap::new();
        for i in 1..=count {
            heap.push(ObjectRecord {
                id: ObjectId(i as u64),
                class: ClassId::Object,
                body: ObjectBody::Instance(Box::default()),
                construction_complete: true,
                throwable_trace: None,
            });
        }
        heap
    }

    #[test]
    fn uncontended_monitor_helpers_preserve_state_on_contention_waiters_and_overflow() {
        let heap = ready_heap(2);
        let mut monitors = vec![None; 2];
        let mut active = Vec::new();

        // Acquire fresh monitor and re-enter once.
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(try_acquire_uncontended(&heap, 0, &mut ctx));
            assert!(try_acquire_uncontended(&heap, 0, &mut ctx));
        }
        assert_eq!(active, vec![0]);
        assert_eq!(monitors[0].as_ref().unwrap().reentry_count, 2);

        // Contention by another thread must fall back without mutating monitor state.
        {
            let mut ctx = HotMonitorContext {
                thread_id: 2,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(!try_acquire_uncontended(&heap, 0, &mut ctx));
            assert!(!try_release_uncontended(&heap, 0, 1, &mut ctx));
        }
        assert_eq!(monitors[0].as_ref().unwrap().owner_thread, Some(1));
        assert_eq!(monitors[0].as_ref().unwrap().reentry_count, 2);

        // Reentry > 1 can decrement even if has_wait_reacquire is true (ownership stays held).
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: true,
                current_time_millis: None,
            };
            assert!(try_release_uncontended(&heap, 0, 1, &mut ctx));
            // Final release with has_wait_reacquire must fall back to wake waiter.
            assert!(!try_release_uncontended(&heap, 0, 1, &mut ctx));
        }
        assert_eq!(monitors[0].as_ref().unwrap().reentry_count, 1);

        // Structured-lock min_reentry violation must fall back without mutating.
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(!try_release_uncontended(&heap, 0, 2, &mut ctx));
        }
        assert_eq!(monitors[0].as_ref().unwrap().reentry_count, 1);

        // Final release with non-empty entry_queue must fall back to wake contenders.
        monitors[0].as_mut().unwrap().entry_queue.push_back(2);
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(!try_release_uncontended(&heap, 0, 1, &mut ctx));
        }
        monitors[0].as_mut().unwrap().entry_queue.clear();

        // Final uncontended release clears slot and removes from active_monitors.
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(try_release_uncontended(&heap, 0, 1, &mut ctx));
        }
        assert!(monitors[0].is_none());
        assert!(active.is_empty());

        // Reentry overflow must fall back without wrapping.
        monitors[1] = Some(MonitorRecord {
            owner_thread: Some(1),
            reentry_count: u32::MAX,
            entry_queue: VecDeque::new(),
        });
        active.push(1);
        {
            let mut ctx = HotMonitorContext {
                thread_id: 1,
                monitors: &mut monitors,
                active_monitors: &mut active,
                has_wait_reacquire: false,
                current_time_millis: None,
            };
            assert!(!try_acquire_uncontended(&heap, 1, &mut ctx));
        }
        assert_eq!(monitors[1].as_ref().unwrap().reentry_count, u32::MAX);
    }
}
