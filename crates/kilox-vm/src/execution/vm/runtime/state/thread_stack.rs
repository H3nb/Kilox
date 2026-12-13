// SPDX-License-Identifier: GPL-3.0-only
//! Unified Structure-of-Arrays (SoA) per-thread slot storage (`9 B/slot`).
//!
//! Stores both local variables and operand stacks for every frame of a guest
//! thread contiguously in parallel `vals: Vec<u64>` and `tags: Vec<u8>` buffers.
//! Wide values (`Long` and `Double`) occupy two consecutive slots (`head` +
//! `WideTail`) on both operand stacks and locals so method invocations overlap
//! caller arguments directly into callee locals with zero copying.

use super::super::*;
use super::object::{
    decode_double_field, decode_float_field, decode_int_field, decode_long_field,
    encode_double_field, encode_float_field, encode_int_field, encode_long_field,
};

/// Upper bound on slots in a single thread stack (`MAX_FRAMES * (MAX_TYPED_LOCALS + MAX_MIDLET_STACK)`).
pub const MAX_THREAD_STACK_SLOTS: usize = MAX_FRAMES * (MAX_TYPED_LOCALS + MAX_MIDLET_STACK);

/// Lossless 1-byte per-slot discriminant stored alongside `vals: Vec<u64>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SlotTag {
    Empty = 0,
    Int = 1,
    Long = 2,
    WideTail = 3,
    Float = 4,
    Double = 5,
    Null = 6,
    Object = 7,
    UninitializedObject = 8,
}

impl SlotTag {
    #[inline(always)]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Empty),
            1 => Some(Self::Int),
            2 => Some(Self::Long),
            3 => Some(Self::WideTail),
            4 => Some(Self::Float),
            5 => Some(Self::Double),
            6 => Some(Self::Null),
            7 => Some(Self::Object),
            8 => Some(Self::UninitializedObject),
            _ => None,
        }
    }

    #[inline(always)]
    pub const fn is_object_ref(raw: u8) -> bool {
        raw == Self::Object as u8 || raw == Self::UninitializedObject as u8
    }

    #[inline(always)]
    pub const fn is_wide_head(raw: u8) -> bool {
        raw == Self::Long as u8 || raw == Self::Double as u8
    }
}

/// Encodes a [`Value`] into `(raw_u64, SlotTag)` matching S6b field payloads.
#[inline(always)]
pub const fn encode_slot_value(value: Value) -> (u64, SlotTag) {
    match value {
        Value::Int(v) => (encode_int_field(v), SlotTag::Int),
        Value::Long(v) => (encode_long_field(v), SlotTag::Long),
        Value::Float(bits) => (encode_float_field(bits), SlotTag::Float),
        Value::Double(bits) => (encode_double_field(bits), SlotTag::Double),
        Value::Null => (0, SlotTag::Null),
        Value::Object(id) => (id.0, SlotTag::Object),
        Value::UninitializedObject(id) => (id.0, SlotTag::UninitializedObject),
    }
}

/// Decodes a single `(raw_u64, tag_u8)` pair into `Option<Value>` (`Empty` and
/// `WideTail` decode to `None`).
#[inline(always)]
pub const fn decode_slot_value(raw: u64, tag: u8) -> Option<Value> {
    match tag {
        1 => Some(Value::Int(decode_int_field(raw))),
        2 => Some(Value::Long(decode_long_field(raw))),
        4 => Some(Value::Float(decode_float_field(raw))),
        5 => Some(Value::Double(decode_double_field(raw))),
        6 => Some(Value::Null),
        7 => Some(Value::Object(ObjectId(raw))),
        8 => Some(Value::UninitializedObject(ObjectId(raw))),
        _ => None,
    }
}

/// Contiguous SoA stack storage owned by one guest thread (or active `IntMachine`).
#[derive(Debug, Clone, Default)]
pub struct ThreadStack {
    pub vals: Vec<u64>,
    pub tags: Vec<u8>,
}

impl ThreadStack {
    pub const fn new() -> Self {
        Self {
            vals: Vec::new(),
            tags: Vec::new(),
        }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.vals.len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.vals.is_empty()
    }

    #[inline(always)]
    pub fn slices_mut(&mut self) -> (&mut [u64], &mut [u8]) {
        (self.vals.as_mut_slice(), self.tags.as_mut_slice())
    }

    /// Ensures `vals.len() == tags.len() >= required` using checked `try_reserve`.
    #[inline(always)]
    pub fn ensure_len(&mut self, required: usize) -> Result<(), ExecutionError> {
        if self.vals.len() >= required && self.tags.len() >= required {
            return Ok(());
        }
        self.grow_to(required)
    }

    #[cold]
    #[inline(never)]
    fn grow_to(&mut self, required: usize) -> Result<(), ExecutionError> {
        if required > MAX_THREAD_STACK_SLOTS {
            return Err(ExecutionError::AllocationFailed);
        }
        let extra_vals = required.saturating_sub(self.vals.len());
        let extra_tags = required.saturating_sub(self.tags.len());
        self.vals
            .try_reserve(extra_vals)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.tags
            .try_reserve(extra_tags)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.vals.resize(required, 0);
        self.tags.resize(required, SlotTag::Empty as u8);
        Ok(())
    }

    /// Clears `[start .. end)` to `SlotTag::Empty`.
    #[inline]
    pub fn clear_range(&mut self, start: usize, end: usize) {
        if start < end {
            let end = end.min(self.tags.len());
            if start < end {
                self.tags[start..end].fill(SlotTag::Empty as u8);
            }
        }
    }

    /// Reads an arbitrary slot by absolute index (`Empty` and `WideTail` return `None`).
    #[inline(always)]
    pub fn read_slot(&self, abs_slot: usize) -> Option<Value> {
        let &tag = self.tags.get(abs_slot)?;
        let &raw = self.vals.get(abs_slot)?;
        decode_slot_value(raw, tag)
    }

    /// Writes a 1-slot or 2-slot value starting at `abs_slot` (without modifying `sp`).
    #[inline]
    pub fn write_slot(&mut self, abs_slot: usize, value: Value) -> Result<usize, ExecutionError> {
        let (raw, tag) = encode_slot_value(value);
        let width = 1 + usize::from(value.is_wide());
        let end = abs_slot
            .checked_add(width)
            .ok_or(ExecutionError::AllocationFailed)?;
        self.ensure_len(end)?;
        self.vals[abs_slot] = raw;
        self.tags[abs_slot] = tag as u8;
        if width == 2 {
            self.vals[abs_slot + 1] = 0;
            self.tags[abs_slot + 1] = SlotTag::WideTail as u8;
        }
        Ok(width)
    }

    /// Reads local variable `slot` of `frame` in `O(1)`.
    #[inline(always)]
    pub fn local(&self, frame: &IntFrame, slot: usize) -> Option<Value> {
        let abs = frame.base_slot.checked_add(slot)?;
        if abs >= frame.stack_base {
            return None;
        }
        self.read_slot(abs)
    }

    /// Stores `value` into local variable `slot` of `frame`, invalidating any
    /// overlapping category-2 local partner per JVMS §2.6.1.
    #[inline]
    pub fn store_local(
        &mut self,
        frame: &IntFrame,
        slot: usize,
        value: Value,
    ) -> Result<(), ExecutionError> {
        let width = 1 + usize::from(value.is_wide());
        let abs = frame
            .base_slot
            .checked_add(slot)
            .ok_or(ExecutionError::InternalInvariant("local slot overflow"))?;
        let end = abs
            .checked_add(width)
            .filter(|&end| end <= frame.stack_base && end <= self.vals.len())
            .ok_or(ExecutionError::InternalInvariant(
                "local slot out of bounds",
            ))?;
        invalidate_local_word(&mut self.tags, frame.base_slot, frame.stack_base, abs);
        if width == 2 {
            invalidate_local_word(&mut self.tags, frame.base_slot, frame.stack_base, abs + 1);
            let (raw, tag) = encode_slot_value(value);
            self.vals[abs] = raw;
            self.tags[abs] = tag as u8;
            self.vals[abs + 1] = 0;
            self.tags[abs + 1] = SlotTag::WideTail as u8;
        } else {
            let (raw, tag) = encode_slot_value(value);
            self.vals[abs] = raw;
            self.tags[abs] = tag as u8;
        }
        debug_assert_eq!(abs + width, end);
        Ok(())
    }

    /// Pushes `value` onto `frame`'s operand stack (`1` slot for narrow, `2`
    /// slots `[head, WideTail]` for `Long`/`Double`).
    #[inline]
    pub fn push_value(&mut self, frame: &mut IntFrame, value: Value) -> Result<(), ExecutionError> {
        let width = self.write_slot(frame.sp, value)?;
        frame.sp += width;
        Ok(())
    }

    /// Peeks the top logical value of `frame`'s operand stack in `O(1)`.
    #[inline]
    pub fn peek_top(&self, frame: &IntFrame) -> Option<Value> {
        if frame.sp <= frame.stack_base {
            return None;
        }
        let last = frame.sp - 1;
        let &tag = self.tags.get(last)?;
        if tag == SlotTag::WideTail as u8 {
            if frame.sp < frame.stack_base + 2 {
                return None;
            }
            let head = frame.sp - 2;
            let &head_tag = self.tags.get(head)?;
            if !SlotTag::is_wide_head(head_tag) {
                return None;
            }
            decode_slot_value(*self.vals.get(head)?, head_tag)
        } else if SlotTag::is_wide_head(tag) {
            None
        } else {
            decode_slot_value(*self.vals.get(last)?, tag)
        }
    }

    /// Pops the top logical value from `frame`'s operand stack (`1` or `2` slots).
    #[inline]
    pub fn pop_value(&self, frame: &mut IntFrame) -> Result<Value, ExecutionError> {
        if frame.sp <= frame.stack_base {
            return Err(ExecutionError::InternalInvariant("operand stack underflow"));
        }
        let last = frame.sp - 1;
        let tag = *self
            .tags
            .get(last)
            .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
        if tag == SlotTag::WideTail as u8 {
            if frame.sp < frame.stack_base + 2 {
                return Err(ExecutionError::InternalInvariant(
                    "truncated wide operand on stack",
                ));
            }
            let head = frame.sp - 2;
            let head_tag = self.tags[head];
            if !SlotTag::is_wide_head(head_tag) {
                return Err(ExecutionError::InternalInvariant(
                    "wide tail without wide head",
                ));
            }
            let value = decode_slot_value(self.vals[head], head_tag)
                .ok_or(ExecutionError::InternalInvariant("invalid wide operand"))?;
            frame.sp = head;
            Ok(value)
        } else if SlotTag::is_wide_head(tag) {
            Err(ExecutionError::InternalInvariant(
                "wide operand missing wide tail",
            ))
        } else {
            let value = decode_slot_value(self.vals[last], tag)
                .ok_or(ExecutionError::InternalInvariant("invalid narrow operand"))?;
            frame.sp = last;
            Ok(value)
        }
    }

    /// Decodes the top `count` logical operand values of `frame` into
    /// `out[..count]` in bottom-to-top call order and returns the physical
    /// `start` slot index (where `frame.sp` should be rewound to consume them).
    pub fn peek_logical_args(
        &self,
        frame: &IntFrame,
        count: usize,
        out: &mut [Value],
    ) -> Result<usize, ExecutionError> {
        if out.len() < count {
            return Err(ExecutionError::InternalInvariant(
                "argument buffer too small",
            ));
        }
        let mut cursor = frame.sp;
        for slot in (0..count).rev() {
            if cursor <= frame.stack_base {
                return Err(ExecutionError::InternalInvariant("operand stack underflow"));
            }
            let last = cursor - 1;
            let tag = *self
                .tags
                .get(last)
                .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
            if tag == SlotTag::WideTail as u8 {
                if cursor < frame.stack_base + 2 {
                    return Err(ExecutionError::InternalInvariant(
                        "truncated wide operand on stack",
                    ));
                }
                let head = cursor - 2;
                let head_tag = self.tags[head];
                if !SlotTag::is_wide_head(head_tag) {
                    return Err(ExecutionError::InternalInvariant(
                        "wide tail without wide head",
                    ));
                }
                out[slot] = decode_slot_value(self.vals[head], head_tag)
                    .ok_or(ExecutionError::InternalInvariant("invalid wide operand"))?;
                cursor = head;
            } else if SlotTag::is_wide_head(tag) {
                return Err(ExecutionError::InternalInvariant(
                    "wide operand missing wide tail",
                ));
            } else {
                out[slot] = decode_slot_value(self.vals[last], tag)
                    .ok_or(ExecutionError::InternalInvariant("invalid narrow operand"))?;
                cursor = last;
            }
        }
        Ok(cursor)
    }

    /// Convenience `Option` wrapper around [`Self::peek_logical_args`].
    #[inline]
    pub fn peek_logical_args_opt(
        &self,
        frame: &IntFrame,
        count: usize,
        out: &mut [Value],
    ) -> Option<usize> {
        self.peek_logical_args(frame, count, out).ok()
    }

    /// Executes JVMS category-1/2 stack manipulation instructions (`Pop`, `Pop2`,
    /// `Duplicate`, `Duplicate2`, `DuplicateUnder`, `Swap`) in place on `ThreadStack`.
    pub fn apply_stack_op(
        &mut self,
        frame: &mut IntFrame,
        op: Op,
        max_stack: usize,
    ) -> Result<(), ExecutionError> {
        let (words, beneath): (usize, usize) = match op {
            Op::Pop | Op::Duplicate => (1, 0),
            Op::Pop2 | Op::Duplicate2 => (2, 0),
            Op::DuplicateUnder { words, beneath } => (usize::from(words), usize::from(beneath)),
            Op::Swap => (1, 1),
            _ => return Err(ExecutionError::InternalInvariant("typed stack operation")),
        };
        let sp = frame.sp;
        let top = sp
            .checked_sub(words)
            .filter(|&t| t >= frame.stack_base)
            .ok_or(ExecutionError::InternalInvariant(
                "verified stack operand layout",
            ))?;
        let top_tag = *self
            .tags
            .get(top)
            .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
        if top_tag == SlotTag::WideTail as u8 {
            return Err(ExecutionError::InternalInvariant(
                "verified stack operand layout",
            ));
        }
        if words == 1 && SlotTag::is_wide_head(top_tag) {
            return Err(ExecutionError::InternalInvariant(
                "verified stack operand layout",
            ));
        }
        let base = top
            .checked_sub(beneath)
            .filter(|&b| b >= frame.stack_base)
            .ok_or(ExecutionError::InternalInvariant(
                "verified stack operand layout",
            ))?;
        if beneath != 0 {
            let base_tag = *self
                .tags
                .get(base)
                .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
            if base_tag == SlotTag::WideTail as u8
                || (beneath == 1 && SlotTag::is_wide_head(base_tag))
            {
                return Err(ExecutionError::InternalInvariant(
                    "verified stack operand layout",
                ));
            }
        }
        match op {
            Op::Pop | Op::Pop2 => {
                frame.sp = top;
            }
            Op::Swap => {
                self.vals.swap(base, top);
                self.tags.swap(base, top);
            }
            Op::Duplicate | Op::Duplicate2 | Op::DuplicateUnder { .. } => {
                let new_sp = sp
                    .checked_add(words)
                    .filter(|&end| end <= frame.stack_base.saturating_add(max_stack))
                    .ok_or(ExecutionError::InternalInvariant(
                        "verified stack operand layout",
                    ))?;
                self.ensure_len(new_sp)?;
                self.vals.copy_within(top..sp, sp);
                self.tags.copy_within(top..sp, sp);
                if base != top {
                    self.vals[base..new_sp].rotate_right(words);
                    self.tags[base..new_sp].rotate_right(words);
                }
                frame.sp = new_sp;
            }
            _ => return Err(ExecutionError::InternalInvariant("typed stack operation")),
        }
        Ok(())
    }

    /// Promotes all `UninitializedObject(id)` slots in `[start .. end)` to `Object(id)`.
    #[inline]
    pub fn promote_reference_range(&mut self, start: usize, end: usize, id: ObjectId) {
        let end = end.min(self.tags.len()).min(self.vals.len());
        let raw_id = id.0;
        let uninit = SlotTag::UninitializedObject as u8;
        let init = SlotTag::Object as u8;
        for i in start..end {
            if self.tags[i] == uninit && self.vals[i] == raw_id {
                self.tags[i] = init;
            }
        }
    }

    /// Compares only the active prefix `0 .. live_len`, ignoring dead tail slots,
    /// slack capacity, and unused payload bits in `Empty`/`WideTail`/`Null` slots.
    pub fn active_eq(&self, other: &Self, live_len: usize) -> bool {
        if self.tags.len() < live_len
            || other.tags.len() < live_len
            || self.vals.len() < live_len
            || other.vals.len() < live_len
        {
            return false;
        }
        let left_tags = &self.tags[..live_len];
        let right_tags = &other.tags[..live_len];
        if left_tags != right_tags {
            return false;
        }
        for (i, &tag) in left_tags.iter().enumerate() {
            if tag != SlotTag::Empty as u8
                && tag != SlotTag::WideTail as u8
                && tag != SlotTag::Null as u8
                && self.vals[i] != other.vals[i]
            {
                return false;
            }
        }
        true
    }

    /// Decodes a frame's active operand stack into canonical logical `Value`s
    /// (1 entry per `Long`/`Double`).
    pub fn decode_frame_stack(&self, frame: &IntFrame) -> Result<Vec<Value>, ExecutionError> {
        let mut out = Vec::new();
        let mut i = frame.stack_base;
        while i < frame.sp {
            let tag = *self
                .tags
                .get(i)
                .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
            let raw = *self
                .vals
                .get(i)
                .ok_or(ExecutionError::InternalInvariant("operand stack bounds"))?;
            if SlotTag::is_wide_head(tag) {
                if i + 1 >= frame.sp
                    || self.tags.get(i + 1).copied() != Some(SlotTag::WideTail as u8)
                {
                    return Err(ExecutionError::InternalInvariant(
                        "wide operand missing wide tail",
                    ));
                }
                let value = decode_slot_value(raw, tag)
                    .ok_or(ExecutionError::InternalInvariant("invalid wide operand"))?;
                out.push(value);
                i += 2;
            } else if tag == SlotTag::Empty as u8 || tag == SlotTag::WideTail as u8 {
                return Err(ExecutionError::InternalInvariant(
                    "invalid operand stack slot tag",
                ));
            } else {
                let value = decode_slot_value(raw, tag).ok_or(
                    ExecutionError::InternalInvariant("invalid operand slot tag"),
                )?;
                out.push(value);
                i += 1;
            }
        }
        Ok(out)
    }

    /// Decodes a frame's local slots into canonical `Vec<Option<Value>>`
    /// (`Empty` and `WideTail` decode to `None`).
    pub fn decode_frame_locals(
        &self,
        frame: &IntFrame,
    ) -> Result<Vec<Option<Value>>, ExecutionError> {
        let count = frame.stack_base.saturating_sub(frame.base_slot);
        let mut out = Vec::new();
        out.try_reserve_exact(count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for i in frame.base_slot..frame.stack_base {
            let tag = *self
                .tags
                .get(i)
                .ok_or(ExecutionError::InternalInvariant("local slot bounds"))?;
            let raw = *self
                .vals
                .get(i)
                .ok_or(ExecutionError::InternalInvariant("local slot bounds"))?;
            if SlotTag::from_u8(tag).is_none() {
                return Err(ExecutionError::InternalInvariant("unknown local slot tag"));
            }
            out.push(decode_slot_value(raw, tag));
        }
        Ok(out)
    }
}

/// Invalidates any wide local partner overlapping `abs_slot` within
/// `[base_slot .. stack_base)`.
#[inline(always)]
pub fn invalidate_local_word(
    tags: &mut [u8],
    base_slot: usize,
    stack_base: usize,
    abs_slot: usize,
) {
    if abs_slot > base_slot && tags[abs_slot] == SlotTag::WideTail as u8 {
        tags[abs_slot - 1] = SlotTag::Empty as u8;
    }
    let tag = tags[abs_slot];
    if SlotTag::is_wide_head(tag) && abs_slot + 1 < stack_base {
        tags[abs_slot + 1] = SlotTag::Empty as u8;
    }
    tags[abs_slot] = SlotTag::Empty as u8;
}

/// Writes a decoded S6b raw field word directly into SoA `(vals, tags)` slices
/// at `dst`, returning the slot width (`1` or `2`).
#[inline(always)]
pub fn write_field_slot(
    vals: &mut [u64],
    tags: &mut [u8],
    dst: usize,
    kind: FieldStorageKind,
    raw: u64,
) -> usize {
    vals[dst] = raw;
    match kind {
        FieldStorageKind::Int => {
            tags[dst] = SlotTag::Int as u8;
            1
        }
        FieldStorageKind::Float => {
            tags[dst] = SlotTag::Float as u8;
            1
        }
        FieldStorageKind::Reference => {
            tags[dst] = if raw == 0 {
                SlotTag::Null
            } else {
                SlotTag::Object
            } as u8;
            1
        }
        FieldStorageKind::Long | FieldStorageKind::Double => {
            tags[dst] = if matches!(kind, FieldStorageKind::Long) {
                SlotTag::Long as u8
            } else {
                SlotTag::Double as u8
            };
            vals[dst + 1] = 0;
            tags[dst + 1] = SlotTag::WideTail as u8;
            2
        }
    }
}

/// Returns the live prefix length of a thread's `ThreadStack` (`0` when no
/// frames are active).
#[inline(always)]
pub fn live_stack_len(frames: &[IntFrame]) -> usize {
    frames.last().map_or(0, |frame| frame.sp)
}

/// Pushes a new frame on top of `(frames, thread_stack)` initialized from
/// explicit `receiver` and `arguments` (used for root frames, `<clinit>`,
/// callbacks, and synthetic dispatches).
pub fn push_explicit_frame_into(
    frames: &mut Vec<IntFrame>,
    thread_stack: &mut ThreadStack,
    method: usize,
    program: &MethodProgram,
    receiver: Option<Value>,
    arguments: &[Value],
    call_site_pc: Option<usize>,
) -> Result<(), ExecutionError> {
    let invocation_receiver = match receiver {
        None => None,
        Some(Value::Object(id) | Value::UninitializedObject(id)) => Some(id),
        Some(_) => {
            return Err(ExecutionError::InternalInvariant(
                "validated instance receiver",
            ))
        }
    };
    let arg_slots = parameter_local_slots(&program.parameters, receiver.is_some());
    if program.max_locals < arg_slots {
        return Err(ExecutionError::InternalInvariant(
            "callee max_locals smaller than argument slots",
        ));
    }
    let base_slot = live_stack_len(frames);
    let stack_base = base_slot
        .checked_add(program.max_locals)
        .ok_or(ExecutionError::AllocationFailed)?;
    let required_len = stack_base
        .checked_add(program.max_stack)
        .ok_or(ExecutionError::AllocationFailed)?;
    frames
        .try_reserve(1)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    thread_stack.ensure_len(required_len)?;
    thread_stack.clear_range(base_slot, stack_base);
    let mut cursor = base_slot;
    if let Some(receiver) = receiver {
        thread_stack.write_slot(cursor, receiver)?;
        cursor += 1;
    }
    for (parameter, &value) in program.parameters.iter().zip(arguments.iter()) {
        let written = thread_stack.write_slot(cursor, value)?;
        if written != parameter.local_slots() {
            return Err(ExecutionError::InternalInvariant(
                "argument width matches parameter slots",
            ));
        }
        cursor += written;
    }
    let constructor_super_initialized = program.constructor && program.owner == ClassId::Object;
    frames.push(IntFrame {
        method,
        position: 0,
        call_site_pc,
        invocation_receiver,
        constructor_super_initialized,
        base_slot,
        stack_base,
        sp: stack_base,
    });
    Ok(())
}
