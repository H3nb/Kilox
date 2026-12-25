// SPDX-License-Identifier: MPL-2.0
//! Fast static call/return helpers and bytecode-verified static leaf inlining
//! for `reg_loop`, preserving exact step-for-step parity with `interpreter.rs`.

use std::sync::OnceLock;

use super::hot_helpers::HotMonitorContext;
use super::reg_ir::{self, CompiledMethod, FastReturnKind, LeafPattern, NO_INIT_CLASS};
use super::{
    encode_int_field, encode_long_field, encode_slot_value, runtime_value_assignable, ClassId,
    ExecutionError, IntMachine, IntProgram, ObjectId, SlotTag, Value, ValueType,
};

/// Unboxed raw return payload carried across `FrameAction::Return*` so hot
/// returns write directly to the caller's SoA `ThreadStack` without a
/// `decode_slot_value -> Value -> encode_slot_value` round-trip.
#[derive(Clone, Copy)]
pub(super) struct HotReturnVal {
    pub raw: u64,
    pub tag: u8,
    pub wide: bool,
}

impl HotReturnVal {
    #[inline(always)]
    pub(super) const fn word(raw: u64, tag: u8) -> Self {
        Self {
            raw,
            tag,
            wide: false,
        }
    }

    #[inline(always)]
    pub(super) const fn wide(raw: u64, tag: u8) -> Self {
        Self {
            raw,
            tag,
            wide: true,
        }
    }
}

/// Frame transition requested when exiting `reg_loop`'s inner dispatch loop.
pub(super) enum FrameAction<'a> {
    Done,
    CallStatic(u32, u8, &'a CompiledMethod),
    CallVirtual {
        arg_slots: u8,
        has_ref_params: bool,
        target: u32,
        obj_idx: u32,
        receiver_id: ObjectId,
        compiled: &'a CompiledMethod,
    },
    Return(Option<HotReturnVal>, usize),
    ReturnSync(Option<HotReturnVal>, usize),
}

#[inline(always)]
pub(super) fn return_action<'a>(
    return_kind: FastReturnKind,
    has_monitor_ctx: bool,
    val: Option<HotReturnVal>,
    weight: usize,
) -> Option<FrameAction<'a>> {
    match return_kind {
        FastReturnKind::Plain => Some(FrameAction::Return(val, weight)),
        FastReturnKind::SyncInstance if has_monitor_ctx => {
            Some(FrameAction::ReturnSync(val, weight))
        }
        _ => None,
    }
}

/// Outcome of attempting to inline a static call directly inside `reg_loop`.
pub(super) enum StaticLeafOutcome<'a> {
    /// Call executed completely in-place; value is the exact guest step count.
    Inlined(usize),
    /// Resolved to a compiled static method that needs a frame push.
    PushFrame(&'a CompiledMethod),
    /// Cannot execute in the hot tier; bail directly to `interpreter.rs`.
    SlowFallback,
}

/// Attempts to execute a `RegOp::CallStatic` target directly in-place inside
/// the inner dispatch loop without pushing/popping a frame.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn try_inline_static_leaf<'a>(
    program: &IntProgram,
    hot_methods: &'a [OnceLock<CompiledMethod>],
    user_class_initialized: &[bool],
    static_fields: &[Value],
    vals: &mut [u64],
    tags: &mut [u8],
    arg_end: usize,
    target: usize,
    remaining: usize,
    frame_limit_reached: bool,
    monitor_ctx: Option<&mut HotMonitorContext<'_>>,
) -> StaticLeafOutcome<'a> {
    use StaticLeafOutcome::{Inlined, PushFrame, SlowFallback};

    let callee = reg_ir::get_or_compile(hot_methods, program, target);
    if (callee.owner_class != NO_INIT_CLASS && !user_class_initialized[callee.owner_class as usize])
        || frame_limit_reached
    {
        return SlowFallback;
    }

    match callee.leaf {
        LeafPattern::StaticCurrentTimeMillis => {
            if remaining < 3 || arg_end + 1 >= vals.len() {
                return PushFrame(callee);
            }
            let Some(ctx) = monitor_ctx else {
                return PushFrame(callee);
            };
            let Some(millis) = ctx.current_time_millis else {
                return PushFrame(callee);
            };
            ctx.saw_clock_read = true;
            vals[arg_end] = encode_long_field(millis);
            tags[arg_end] = SlotTag::Long as u8;
            vals[arg_end + 1] = 0;
            tags[arg_end + 1] = SlotTag::WideTail as u8;
            Inlined(3)
        }
        LeafPattern::StaticGetField { slot, owner_class } => {
            if remaining < 3
                || (owner_class != NO_INIT_CLASS && !user_class_initialized[owner_class as usize])
            {
                return PushFrame(callee);
            }
            let val = static_fields[slot as usize];
            let (raw, tag) = encode_slot_value(val);
            if val.is_wide() {
                if arg_end + 1 >= vals.len() {
                    return PushFrame(callee);
                }
                vals[arg_end] = raw;
                tags[arg_end] = tag as u8;
                vals[arg_end + 1] = 0;
                tags[arg_end + 1] = SlotTag::WideTail as u8;
            } else {
                if arg_end >= vals.len() {
                    return PushFrame(callee);
                }
                vals[arg_end] = raw;
                tags[arg_end] = tag as u8;
            }
            Inlined(3)
        }
        LeafPattern::StaticConstInt(val) => {
            if remaining < 3 || arg_end >= vals.len() {
                return PushFrame(callee);
            }
            vals[arg_end] = encode_int_field(val);
            tags[arg_end] = SlotTag::Int as u8;
            Inlined(3)
        }
        _ => PushFrame(callee),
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
        let callee = &self.program.methods[target];
        if callee
            .parameters
            .iter()
            .any(|p| matches!(p, ValueType::Reference(_)))
        {
            let caller = self.frames[current];
            let Some(mut cursor) = caller
                .sp
                .checked_sub(arg_slots)
                .filter(|&s| s >= caller.stack_base)
            else {
                return false;
            };
            for &expected in &callee.parameters {
                let width = expected.local_slots();
                if let ValueType::Reference(expected_class) = expected {
                    let tag = self.thread_stack.tags[cursor];
                    if expected_class == ClassId::Object {
                        if tag != SlotTag::Null as u8
                            && (tag != SlotTag::Object as u8
                                || self
                                    .objects
                                    .index_of(ObjectId(self.thread_stack.vals[cursor]))
                                    .is_none())
                        {
                            return false;
                        }
                    } else {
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
                }
                cursor += width;
            }
        }
        let call_pc = self.program.methods[method_id].instructions[pos].pc;
        self.push_zero_copy_frame(current, target, arg_slots, None, Some(call_pc))
            .is_ok()
    }

    #[inline(always)]
    pub(super) fn finish_hot_return(
        &mut self,
        value: Option<HotReturnVal>,
    ) -> Result<(), ExecutionError> {
        let returning = self.frames.pop().ok_or(ExecutionError::InternalInvariant(
            "hot return has no active frame",
        ))?;
        self.finish_exited_frame_inner(returning, false);
        if let Some(val) = value {
            let caller = self
                .frames
                .last_mut()
                .ok_or(ExecutionError::InternalInvariant(
                    "hot return has no caller frame",
                ))?;
            let width = 1 + usize::from(val.wide);
            let sp = caller.sp;
            let end = sp
                .checked_add(width)
                .ok_or(ExecutionError::AllocationFailed)?;
            if end > self.thread_stack.vals.len() {
                self.thread_stack.ensure_len(end)?;
            }
            self.thread_stack.vals[sp] = val.raw;
            self.thread_stack.tags[sp] = val.tag;
            if val.wide {
                self.thread_stack.vals[sp + 1] = 0;
                self.thread_stack.tags[sp + 1] = SlotTag::WideTail as u8;
            }
            caller.sp = end;
        }
        Ok(())
    }
}
