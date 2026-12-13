// SPDX-License-Identifier: GPL-3.0-only
//! Focused hot call/return dispatch and bytecode-verified leaf inlining used
//! by `hot_loop` to eliminate frame/monitor churn while preserving exact
//! step-for-step parity with `interpreter.rs`.

use std::sync::OnceLock;

use super::heap::ObjectHeap;
use super::hot_helpers::{self, HotMonitorContext};
use super::hot_ops::{self, HotMethod, LeafPattern, NO_INIT_CLASS};
use super::{
    decode_int_field, decode_ref_field, distinct_objects_mut, encode_int_field, encode_slot_value,
    monitors, runtime_value_assignable, uses_implicit_monitor, write_field_slot, CallKind,
    CallSiteIc, CallSiteProgram, ClassId, IntFrame, IntMachine, IntProgram, ObjectBody, ObjectId,
    SlotTag, Value, ValueType,
};

/// 2-slot register-held MRU cache for `ObjectId -> ObjectHeap` index lookups.
///
/// Valid across an entire `run_hot_burst` because hot ops never allocate or
/// compact `self.objects`.
#[derive(Clone, Copy)]
pub(super) struct ObjIdxCache {
    id0: u64,
    id1: u64,
    idx0: u32,
    idx1: u32,
}

impl ObjIdxCache {
    #[inline(always)]
    pub(super) const fn new() -> Self {
        Self {
            id0: 0,
            id1: 0,
            idx0: 0,
            idx1: 0,
        }
    }

    #[inline(always)]
    pub(super) fn lookup(&mut self, objects: &ObjectHeap, id: ObjectId) -> Option<usize> {
        let raw = id.0;
        if raw != 0 {
            if raw == self.id0 {
                return Some(self.idx0 as usize);
            }
            if raw == self.id1 {
                let idx = self.idx1;
                self.id1 = self.id0;
                self.idx1 = self.idx0;
                self.id0 = raw;
                self.idx0 = idx;
                return Some(idx as usize);
            }
        }
        self.lookup_miss(objects, id)
    }

    #[cold]
    #[inline(never)]
    fn lookup_miss(&mut self, objects: &ObjectHeap, id: ObjectId) -> Option<usize> {
        let idx = objects.index_of(id)?;
        if let Ok(idx32) = u32::try_from(idx) {
            self.id1 = self.id0;
            self.idx1 = self.idx0;
            self.id0 = id.0;
            self.idx0 = idx32;
        }
        Some(idx)
    }
}

#[inline(always)]
fn resolve_hot_call_target(
    program: &IntProgram,
    call_site_ic: &mut [CallSiteIc],
    site_id: usize,
    site: &CallSiteProgram,
    receiver_class: ClassId,
) -> Option<usize> {
    if site.kind == CallKind::Special {
        if receiver_class != site.owner
            && !program
                .class_environment
                .is_assignable(receiver_class, site.owner)
        {
            return None;
        }
        return site
            .monomorphic_target
            .or_else(|| site.target_for(receiver_class));
    }
    if let [(only_class, target)] = site.targets.as_slice() {
        return (*only_class == receiver_class).then_some(*target);
    }
    if let Some(target) = call_site_ic
        .get(site_id)
        .and_then(|ic| ic.lookup(receiver_class))
    {
        return Some(target);
    }
    let target = if let Some(target) = site.monomorphic_target {
        if receiver_class != site.owner
            && !program
                .class_environment
                .is_assignable(receiver_class, site.owner)
        {
            return None;
        }
        target
    } else {
        site.target_for(receiver_class)?
    };
    if let Some(ic) = call_site_ic.get_mut(site_id) {
        ic.update(receiver_class, target);
    }
    Some(target)
}

#[inline(always)]
fn leaf_monitor_ok(
    objects: &ObjectHeap,
    obj_idx: usize,
    monitor_ctx: Option<&HotMonitorContext<'_>>,
) -> bool {
    monitor_ctx.is_some_and(|ctx| hot_helpers::can_elide_leaf_monitor(objects, obj_idx, ctx))
}

#[inline(always)]
fn receiver_matches_owner(program: &IntProgram, receiver_class: ClassId, owner_class: u16) -> bool {
    let owner = ClassId::User(owner_class);
    receiver_class == owner
        || program
            .class_environment
            .is_assignable(receiver_class, owner)
}

#[inline(always)]
fn exec_sync_ref_array_at(
    objects: &ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    obj_idx: usize,
    count_slot: u16,
    array_slot: u16,
    index: i32,
) -> Option<Value> {
    if index < 0 {
        return None;
    }
    let fields = objects[obj_idx].instance_fields()?;
    let count = decode_int_field(*fields.get(count_slot as usize)?);
    if index >= count {
        return None;
    }
    let arr_id = decode_ref_field(*fields.get(array_slot as usize)?)?;
    let arr_idx = obj_cache.lookup(objects, arr_id)?;
    let ObjectBody::ReferenceArray(elems) = &objects[arr_idx].body else {
        return None;
    };
    let &elem = elems.get(index as usize)?;
    Some(if elem.0 == 0 {
        Value::Null
    } else {
        Value::Object(elem)
    })
}

#[inline(always)]
fn exec_sync_byte_stream_read(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    obj_idx: usize,
    buf_slot: u16,
    pos_slot: u16,
    count_slot: u16,
) -> Option<Value> {
    let (buf_id, pos) = {
        let fields = objects[obj_idx].instance_fields()?;
        let pos = decode_int_field(*fields.get(pos_slot as usize)?);
        let count = decode_int_field(*fields.get(count_slot as usize)?);
        if pos < 0 || pos >= count {
            return None;
        }
        let buf_id = decode_ref_field(*fields.get(buf_slot as usize)?)?;
        (buf_id, pos)
    };
    let arr_idx = obj_cache.lookup(objects, buf_id)?;
    if arr_idx == obj_idx {
        return None;
    }
    let byte = {
        let ObjectBody::ByteArray(bytes) = &objects[arr_idx].body else {
            return None;
        };
        *bytes.get(pos as usize)?
    };
    let fields = objects[obj_idx].instance_fields_mut()?;
    fields[pos_slot as usize] = encode_int_field(pos + 1);
    Some(Value::Int(i32::from(byte as u8)))
}

#[inline(always)]
fn exec_sync_char_buf_append(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    obj_idx: usize,
    chars_slot: u16,
    len_slot: u16,
    ch: i32,
) -> bool {
    let (arr_id, len) = {
        let Some(fields) = objects[obj_idx].instance_fields() else {
            return false;
        };
        let Some(&raw_len) = fields.get(len_slot as usize) else {
            return false;
        };
        let len = decode_int_field(raw_len);
        if len < 0 {
            return false;
        }
        let Some(arr_id) = fields
            .get(chars_slot as usize)
            .copied()
            .and_then(decode_ref_field)
        else {
            return false;
        };
        (arr_id, len)
    };
    let Some(arr_idx) = obj_cache.lookup(objects, arr_id) else {
        return false;
    };
    if arr_idx == obj_idx {
        return false;
    }
    let (obj_rec, arr_rec) = distinct_objects_mut(objects, obj_idx, arr_idx);
    let (Some(fields), ObjectBody::CharArray(chars)) =
        (obj_rec.instance_fields_mut(), &mut arr_rec.body)
    else {
        return false;
    };
    let Some(slot) = chars.get_mut(len as usize) else {
        return false;
    };
    *slot = ch as u16;
    fields[len_slot as usize] = encode_int_field(len + 1);
    true
}

#[inline(always)]
fn exec_sync_byte_buf_write(
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    obj_idx: usize,
    buf_slot: u16,
    count_slot: u16,
    closed_slot: u16,
    value: i32,
) -> bool {
    let (arr_id, count) = {
        let Some(fields) = objects[obj_idx].instance_fields() else {
            return false;
        };
        let Some(&raw_closed) = fields.get(closed_slot as usize) else {
            return false;
        };
        if decode_int_field(raw_closed) != 0 {
            return false;
        }
        let Some(&raw_count) = fields.get(count_slot as usize) else {
            return false;
        };
        let count = decode_int_field(raw_count);
        if count < 0 {
            return false;
        }
        let Some(arr_id) = fields
            .get(buf_slot as usize)
            .copied()
            .and_then(decode_ref_field)
        else {
            return false;
        };
        (arr_id, count)
    };
    let Some(arr_idx) = obj_cache.lookup(objects, arr_id) else {
        return false;
    };
    if arr_idx == obj_idx {
        return false;
    }
    let (obj_rec, arr_rec) = distinct_objects_mut(objects, obj_idx, arr_idx);
    let (Some(fields), ObjectBody::ByteArray(bytes)) =
        (obj_rec.instance_fields_mut(), &mut arr_rec.body)
    else {
        return false;
    };
    let Some(slot) = bytes.get_mut(count as usize) else {
        return false;
    };
    *slot = value as i8;
    fields[count_slot as usize] = encode_int_field(count + 1);
    true
}

/// Attempts to execute a `HotOp::CallVirtualFast` target directly in-place inside
/// the inner dispatch loop without pushing/popping a frame. Returns `Some(steps)`
/// on success, or `None` without mutating any state so the caller falls through to
/// normal frame dispatch or slow fallback.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn try_inline_leaf_call(
    program: &IntProgram,
    hot_methods: &[OnceLock<HotMethod>],
    call_site_ic: &mut [CallSiteIc],
    user_class_initialized: &[bool],
    objects: &mut ObjectHeap,
    obj_cache: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    sp: &mut usize,
    site_id: usize,
    arg_slots: usize,
    remaining: usize,
    monitor_ctx: Option<&HotMonitorContext<'_>>,
) -> Option<usize> {
    let site = program.call_sites.get(site_id)?;
    let start = (*sp).checked_sub(arg_slots).filter(|&s| s >= local_end)?;
    if tags[start] != SlotTag::Object as u8 {
        return None;
    }
    let receiver_id = ObjectId(vals[start]);
    let obj_idx = obj_cache.lookup(objects, receiver_id)?;
    if !objects[obj_idx].construction_complete {
        return None;
    }
    let receiver_class = objects[obj_idx].class;
    let target = resolve_hot_call_target(program, call_site_ic, site_id, site, receiver_class)?;
    let callee_hot = hot_ops::get_or_compile(hot_methods, program, target);
    if !callee_hot.fast_virtual_callable {
        return None;
    }
    if callee_hot.owner_class != NO_INIT_CLASS
        && !user_class_initialized[callee_hot.owner_class as usize]
    {
        return None;
    }
    match callee_hot.leaf {
        LeafPattern::None => None,
        LeafPattern::PackageInput => {
            let callee = &program.methods[target];
            let val = hot_helpers::try_package_input_call(
                objects,
                obj_cache,
                obj_idx,
                callee,
                vals,
                tags,
                start + 1,
                *sp,
            )?;
            let (raw, tag) = encode_slot_value(val);
            if val.is_wide() {
                if start + 1 >= vals.len() {
                    return None;
                }
                vals[start] = raw;
                tags[start] = tag as u8;
                vals[start + 1] = 0;
                tags[start + 1] = SlotTag::WideTail as u8;
                *sp = start + 2;
            } else {
                vals[start] = raw;
                tags[start] = tag as u8;
                *sp = start + 1;
            }
            Some(1)
        }
        LeafPattern::GetField {
            slot,
            owner_class,
            kind,
            sync,
        } => {
            if remaining < 4 || !receiver_matches_owner(program, receiver_class, owner_class) {
                return None;
            }
            if sync && !leaf_monitor_ok(objects, obj_idx, monitor_ctx) {
                return None;
            }
            let is_wide = matches!(
                kind,
                super::FieldStorageKind::Long | super::FieldStorageKind::Double
            );
            if is_wide && start + 1 >= vals.len() {
                return None;
            }
            let raw = *objects[obj_idx].instance_fields()?.get(slot as usize)?;
            let width = write_field_slot(vals, tags, start, kind, raw);
            *sp = start + width;
            Some(4)
        }
        LeafPattern::SyncRefArrayAt {
            count_slot,
            array_slot,
            owner_class,
        } => {
            if remaining < 12
                || !receiver_matches_owner(program, receiver_class, owner_class)
                || !leaf_monitor_ok(objects, obj_idx, monitor_ctx)
                || tags[start + 1] != SlotTag::Int as u8
            {
                return None;
            }
            let index = decode_int_field(vals[start + 1]);
            let elem =
                exec_sync_ref_array_at(objects, obj_cache, obj_idx, count_slot, array_slot, index)?;
            let (raw, tag) = encode_slot_value(elem);
            vals[start] = raw;
            tags[start] = tag as u8;
            *sp = start + 1;
            Some(12)
        }
        LeafPattern::SyncByteStreamRead {
            buf_slot,
            pos_slot,
            count_slot,
            owner_class,
        } => {
            if remaining < 20
                || !receiver_matches_owner(program, receiver_class, owner_class)
                || !leaf_monitor_ok(objects, obj_idx, monitor_ctx)
            {
                return None;
            }
            let val = exec_sync_byte_stream_read(
                objects, obj_cache, obj_idx, buf_slot, pos_slot, count_slot,
            )?;
            let (raw, tag) = encode_slot_value(val);
            vals[start] = raw;
            tags[start] = tag as u8;
            *sp = start + 1;
            Some(20)
        }
        LeafPattern::SyncCharBufAppend {
            chars_slot,
            len_slot,
            owner_class,
        } => {
            if remaining < 21
                || !receiver_matches_owner(program, receiver_class, owner_class)
                || !leaf_monitor_ok(objects, obj_idx, monitor_ctx)
                || tags[start + 1] != SlotTag::Int as u8
            {
                return None;
            }
            let ch = decode_int_field(vals[start + 1]);
            if !exec_sync_char_buf_append(objects, obj_cache, obj_idx, chars_slot, len_slot, ch) {
                return None;
            }
            // Receiver `this` is already at `(vals[start], tags[start])`.
            *sp = start + 1;
            Some(21)
        }
        LeafPattern::SyncByteBufWrite {
            buf_slot,
            count_slot,
            closed_slot,
            owner_class,
        } => {
            if remaining < 23
                || !receiver_matches_owner(program, receiver_class, owner_class)
                || !leaf_monitor_ok(objects, obj_idx, monitor_ctx)
                || tags[start + 1] != SlotTag::Int as u8
            {
                return None;
            }
            let val = decode_int_field(vals[start + 1]);
            if !exec_sync_byte_buf_write(
                objects,
                obj_cache,
                obj_idx,
                buf_slot,
                count_slot,
                closed_slot,
                val,
            ) {
                return None;
            }
            *sp = start;
            Some(23)
        }
    }
}

impl IntMachine {
    #[inline(always)]
    pub(super) fn execute_hot_call_static(
        &mut self,
        current: usize,
        method_id: usize,
        pos: usize,
        target: usize,
        arg_slots: usize,
    ) -> bool {
        let call_pc = self.program.methods[method_id].instructions[pos].pc;
        self.push_zero_copy_frame(current, target, arg_slots, None, Some(call_pc))
            .is_ok()
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(super) fn execute_hot_call_virtual(
        &mut self,
        current: usize,
        method_id: usize,
        pos: usize,
        site_id: usize,
        arg_slots: usize,
        obj_cache: &mut ObjIdxCache,
        monitor_ctx: Option<&mut HotMonitorContext<'_>>,
        sync_frame_count: &mut usize,
    ) -> bool {
        let site = &self.program.call_sites[site_id];
        let caller = self.frames[current];
        let Some(start) = caller
            .sp
            .checked_sub(arg_slots)
            .filter(|&s| s >= caller.stack_base)
        else {
            return false;
        };
        if self.thread_stack.tags[start] != SlotTag::Object as u8 {
            return false;
        }
        let receiver_id = ObjectId(self.thread_stack.vals[start]);
        let Some(obj_idx) = obj_cache.lookup(&self.objects, receiver_id) else {
            return false;
        };
        let receiver_class = self.objects[obj_idx].class;
        let Some(target) = resolve_hot_call_target(
            &self.program,
            &mut self.call_site_ic,
            site_id,
            site,
            receiver_class,
        ) else {
            return false;
        };
        let callee_hot = hot_ops::get_or_compile(&self.hot_methods, &self.program, target);
        if !callee_hot.fast_virtual_callable {
            return false;
        }
        let callee = &self.program.methods[target];
        if callee_hot.has_ref_params {
            let mut cursor = start + 1;
            for &expected in &callee.parameters {
                let width = expected.local_slots();
                if matches!(expected, ValueType::Reference(_)) {
                    let Some(v) = self.thread_stack.read_slot(cursor) else {
                        return false;
                    };
                    if !runtime_value_assignable(
                        v,
                        expected,
                        &self.program.class_environment,
                        &self.objects,
                    ) {
                        return false;
                    }
                }
                cursor += width;
            }
        }
        if callee.owner == ClassId::PackageInputStream {
            let Some(val) = hot_helpers::try_package_input_call(
                &mut self.objects,
                obj_cache,
                obj_idx,
                callee,
                &self.thread_stack.vals,
                &self.thread_stack.tags,
                start + 1,
                caller.sp,
            ) else {
                return false;
            };
            return self.finish_stack_call(current, start, Some(val)).is_ok();
        }
        let Some(stack_base) = start
            .checked_add(callee.max_locals)
            .filter(|_| callee.max_locals >= arg_slots)
        else {
            return false;
        };
        let Some(required_len) = stack_base.checked_add(callee.max_stack) else {
            return false;
        };
        if self.frames.try_reserve(1).is_err()
            || self.thread_stack.ensure_len(required_len).is_err()
        {
            return false;
        }
        let is_sync = uses_implicit_monitor(callee);
        if is_sync {
            let Some(ctx) = monitor_ctx else {
                return false;
            };
            if !hot_helpers::try_acquire_uncontended(&self.objects, obj_idx, ctx) {
                return false;
            }
        }
        let call_pc = self.program.methods[method_id].instructions[pos].pc;
        self.thread_stack.clear_range(start + arg_slots, stack_base);
        self.frames[current].sp = start;
        self.frames[current].position = pos + 1;
        self.frames.push(IntFrame {
            method: target,
            position: 0,
            call_site_pc: Some(call_pc),
            invocation_receiver: Some(receiver_id),
            constructor_super_initialized: false,
            base_slot: start,
            stack_base,
            sp: stack_base,
        });
        if is_sync {
            *sync_frame_count += 1;
        }
        true
    }

    #[inline(always)]
    pub(super) fn execute_hot_return_sync(
        &mut self,
        current: usize,
        has_value: bool,
        obj_cache: &mut ObjIdxCache,
        monitor_ctx: Option<&mut HotMonitorContext<'_>>,
        sync_frame_count: &mut usize,
    ) -> bool {
        let Some(ctx) = monitor_ctx else {
            return false;
        };
        let Some(receiver_id) = self.frames[current].invocation_receiver else {
            return false;
        };
        let Some(obj_idx) = obj_cache.lookup(&self.objects, receiver_id) else {
            return false;
        };
        let remaining_claims = if *sync_frame_count <= 1 {
            0
        } else {
            monitors::claim_count(
                &self.program,
                &self.frames[..current],
                &self.objects[obj_idx],
            )
        };
        if !hot_helpers::try_release_uncontended(&self.objects, obj_idx, remaining_claims + 1, ctx)
        {
            return false;
        }
        let ret_val = if has_value {
            match self.thread_stack.pop_value(&mut self.frames[current]) {
                Ok(v) => Some(v),
                Err(reason) => {
                    self.fail_step(reason);
                    return false;
                }
            }
        } else {
            None
        };
        if let Err(reason) = self.finish_hot_return(ret_val) {
            self.fail_step(reason);
            return false;
        }
        *sync_frame_count = sync_frame_count.saturating_sub(1);
        true
    }
}
