// SPDX-License-Identifier: MPL-2.0
//! Array, field, and call lowering helpers for `Lowerer`.

use super::super::{parameter_local_slots, FieldProgram};
use super::lower::{Lowerer, SlotKind, UnfusedEntryStub};
use super::{
    hot_helpers, protected_field_receiver, uses_implicit_monitor, ALoadKind, AStoreKind, ArrayKind,
    CallKind, ClassId, FieldStorageKind, IntProgram, Op, RegOp, StoreNarrow, ValueType,
    NO_INIT_CLASS,
};

impl<'a> Lowerer<'a> {
    pub(super) fn lower_array_load(&mut self, pc: usize, kind: ArrayKind) -> usize {
        let len = self.method.instructions.len();
        if matches!(kind, ArrayKind::Byte | ArrayKind::Boolean)
            && pc + 2 < len
            && !self.is_boundary[pc + 1]
            && !self.is_boundary[pc + 2]
            && self.method.instructions[pc + 1].op == Op::Push(0xff)
            && self.method.instructions[pc + 2].op == Op::And
        {
            let (arr, idx, absorbed, entry_pc, entry_depth) =
                self.take_reg2(SlotKind::Ref, SlotKind::Int, pc);
            let (dst, extra) = self.alloc_dst(pc + 3, SlotKind::Int, true);
            self.emit(
                RegOp::ALoadUByte { dst, arr, idx },
                3 + absorbed + extra as u8,
                entry_pc,
                entry_depth,
            );
            return 3 + extra;
        }
        let out_kind = SlotKind::from_value_type(kind.stack_type());
        let (arr, idx, absorbed, entry_pc, entry_depth) =
            self.take_reg2(SlotKind::Ref, SlotKind::Int, pc);
        let (dst, extra) = self.alloc_dst(pc + 1, out_kind, true);
        let op = match kind {
            ArrayKind::Int => RegOp::ALoadInt { dst, arr, idx },
            ArrayKind::Byte | ArrayKind::Boolean => RegOp::ALoadByte { dst, arr, idx },
            ArrayKind::Short => RegOp::ALoadOther {
                kind: ALoadKind::Short,
                dst,
                arr,
                idx,
            },
            ArrayKind::Char => RegOp::ALoadOther {
                kind: ALoadKind::Char,
                dst,
                arr,
                idx,
            },
            ArrayKind::Long => RegOp::ALoadOther {
                kind: ALoadKind::Long,
                dst,
                arr,
                idx,
            },
            ArrayKind::Float => RegOp::ALoadOther {
                kind: ALoadKind::Float,
                dst,
                arr,
                idx,
            },
            ArrayKind::Double => RegOp::ALoadOther {
                kind: ALoadKind::Double,
                dst,
                arr,
                idx,
            },
            ArrayKind::Reference => RegOp::ALoadRef { dst, arr, idx },
        };
        let fused_reg_pc = self.emit(op, 1 + absorbed + extra as u8, entry_pc, entry_depth);
        if absorbed > 0 && extra == 0 {
            if let (Some(Some(aload_depth)), Some(Some(next_depth))) =
                (self.depths.get(pc), self.depths.get(pc + 1))
            {
                let base_slot = self.max_locals + aload_depth - 2;
                let unfused_op = match kind {
                    ArrayKind::Int => RegOp::ALoadInt {
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Byte | ArrayKind::Boolean => RegOp::ALoadByte {
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Short => RegOp::ALoadOther {
                        kind: ALoadKind::Short,
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Char => RegOp::ALoadOther {
                        kind: ALoadKind::Char,
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Long => RegOp::ALoadOther {
                        kind: ALoadKind::Long,
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Float => RegOp::ALoadOther {
                        kind: ALoadKind::Float,
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Double => RegOp::ALoadOther {
                        kind: ALoadKind::Double,
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                    ArrayKind::Reference => RegOp::ALoadRef {
                        dst: base_slot,
                        arr: base_slot,
                        idx: base_slot + 1,
                    },
                };
                self.unfused_stubs.push(UnfusedEntryStub {
                    op: unfused_op,
                    pc: pc as u32,
                    entry_depth: *aload_depth,
                    next_pc: (pc + 1) as u32,
                    next_depth: *next_depth,
                    next_reg_pc: (fused_reg_pc + 1) as u16,
                });
            }
        }
        1 + extra
    }

    pub(super) fn lower_array_store(&mut self, pc: usize, kind: ArrayKind) {
        let val_kind = SlotKind::from_value_type(kind.stack_type());
        let (arr, idx, val, absorbed, entry_pc, entry_depth) =
            self.take_reg3(SlotKind::Ref, SlotKind::Int, val_kind, pc);
        let op = match kind {
            ArrayKind::Int => RegOp::AStoreInt { arr, idx, val },
            ArrayKind::Byte | ArrayKind::Boolean => RegOp::AStoreByte { arr, idx, val },
            ArrayKind::Short => RegOp::AStoreOther {
                kind: AStoreKind::Short,
                arr,
                idx,
                val,
            },
            ArrayKind::Char => RegOp::AStoreOther {
                kind: AStoreKind::Char,
                arr,
                idx,
                val,
            },
            ArrayKind::Long => RegOp::AStoreOther {
                kind: AStoreKind::Long,
                arr,
                idx,
                val,
            },
            ArrayKind::Float => RegOp::AStoreOther {
                kind: AStoreKind::Float,
                arr,
                idx,
                val,
            },
            ArrayKind::Double => RegOp::AStoreOther {
                kind: AStoreKind::Double,
                arr,
                idx,
                val,
            },
            ArrayKind::Reference => RegOp::AStoreRef { arr, idx, val },
        };
        self.emit(op, 1 + absorbed, entry_pc, entry_depth);
    }

    pub(super) fn lower_field_op(&mut self, pc: usize, op: Op) -> usize {
        match op {
            Op::GetStatic(field_id) => {
                let field = &self.program.fields[field_id];
                let Some((slot, owner_class)) = static_field_meta(self.program, field, true) else {
                    self.emit_fallback(pc);
                    return 1;
                };
                self.flush_all();
                let entry_depth = self.mat_depth;
                let kind = SlotKind::from_value_type(field.value_type);
                let (dst, extra) = self.alloc_dst(pc + 1, kind, true);
                self.emit(
                    RegOp::GetStatic {
                        dst,
                        slot,
                        owner_class,
                    },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::PutStatic(field_id) => {
                let field = &self.program.fields[field_id];
                let needs_interface_check = matches!(
                    field.value_type,
                    ValueType::Reference(expected)
                        if self
                            .program
                            .class_environment
                            .class(expected)
                            .is_some_and(|c| c.is_interface)
                );
                let Some((slot, owner_class)) = (!needs_interface_check)
                    .then(|| static_field_meta(self.program, field, false))
                    .flatten()
                else {
                    self.emit_fallback(pc);
                    return 1;
                };
                let narrow = StoreNarrow::from_descriptor(&field.descriptor);
                let kind = SlotKind::from_value_type(field.value_type);
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(kind, pc);
                self.emit(
                    RegOp::PutStatic {
                        src,
                        narrow,
                        slot,
                        owner_class,
                    },
                    1 + absorbed,
                    entry_pc,
                    entry_depth,
                );
                1
            }
            Op::GetField(field_id, symbolic_owner) => {
                let Some((slot, owner_class, kind)) =
                    instance_get_meta(self.program, self.method.owner, field_id, symbolic_owner)
                else {
                    self.emit_fallback(pc);
                    return 1;
                };
                let (obj, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                let slot_kind = SlotKind::from_value_type(self.program.fields[field_id].value_type);
                let (dst, extra) = self.alloc_dst(pc + 1, slot_kind, true);
                self.emit(
                    RegOp::GetField {
                        dst,
                        obj,
                        slot,
                        owner_class,
                        kind,
                    },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::PutField(field_id, symbolic_owner) => {
                self.lower_put_field(pc, field_id, symbolic_owner);
                1
            }
            _ => {
                self.emit_fallback(pc);
                1
            }
        }
    }

    fn lower_put_field(&mut self, pc: usize, field_id: usize, symbolic_owner: ClassId) {
        let field = &self.program.fields[field_id];
        if !instance_field_eligible(self.program, self.method.owner, field, symbolic_owner) {
            self.emit_fallback(pc);
            return;
        }
        if matches!(
            field.value_type,
            ValueType::Int | ValueType::Long | ValueType::Float | ValueType::Double
        ) {
            let narrow = StoreNarrow::from_descriptor(&field.descriptor);
            let (Ok(slot), ClassId::User(owner_class)) =
                (u16::try_from(field.slot), symbolic_owner)
            else {
                self.emit_fallback(pc);
                return;
            };
            let val_kind = SlotKind::from_value_type(field.value_type);
            let (obj, val, absorbed, entry_pc, entry_depth) =
                self.take_reg2(SlotKind::Ref, val_kind, pc);
            self.emit(
                RegOp::PutFieldPrim {
                    obj,
                    val,
                    slot,
                    owner_class,
                    narrow,
                },
                1 + absorbed,
                entry_pc,
                entry_depth,
            );
            return;
        }
        if matches!(field.value_type, ValueType::Reference(_)) && symbolic_owner == field.owner {
            if let Ok(fid) = u32::try_from(field_id) {
                let (obj, val, absorbed, entry_pc, entry_depth) =
                    self.take_reg2(SlotKind::Ref, SlotKind::Ref, pc);
                self.emit(
                    RegOp::PutFieldRef {
                        obj,
                        val,
                        field_id: fid,
                    },
                    1 + absorbed,
                    entry_pc,
                    entry_depth,
                );
                return;
            }
        }
        self.emit_fallback(pc);
    }

    pub(super) fn lower_call_static(&mut self, pc: usize, target: usize) {
        self.flush_all();
        let callee = &self.program.methods[target];
        if callee.is_static
            && callee.native_hook.is_none()
            && !uses_implicit_monitor(callee)
            && self.program.direct_profile_call(callee).is_none()
        {
            let arg_slots = parameter_local_slots(&callee.parameters, false);
            let entry_depth = self.mat_depth;
            let arg_end = self.max_locals + entry_depth;
            if let (Ok(id), Ok(slots)) = (u32::try_from(target), u8::try_from(arg_slots)) {
                self.emit(
                    RegOp::CallStatic {
                        target: id,
                        arg_end,
                        arg_slots: slots,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                if let Some(Some(next_d)) = self.depths.get(pc + 1) {
                    self.mat_depth = *next_d;
                }
                return;
            }
        }
        self.emit_fallback(pc);
    }

    pub(super) fn lower_call_virtual(&mut self, pc: usize, site_id: usize) {
        self.flush_all();
        let Some(site) = self.program.call_sites.get(site_id) else {
            self.emit_fallback(pc);
            return;
        };
        let kind_ok = match site.kind {
            CallKind::Virtual | CallKind::Interface => !site.targets.is_empty(),
            CallKind::Special => site.targets.len() == 1,
        };
        if !kind_ok {
            self.emit_fallback(pc);
            return;
        }
        let signatures_ok = site.targets.iter().all(|&(cls, target)| {
            hot_helpers::call_virtual_target_signature_ok(self.program, site, cls, target)
        });
        let any_fast = site.targets.iter().any(|&(_, target)| {
            self.program
                .methods
                .get(target)
                .is_some_and(|callee| hot_helpers::method_is_fast_virtual(self.program, callee))
        });
        if signatures_ok && any_fast {
            let arg_slots = parameter_local_slots(&site.parameters, true);
            let entry_depth = self.mat_depth;
            let arg_end = self.max_locals + entry_depth;
            if let (Ok(id), Ok(slots)) = (u32::try_from(site_id), u8::try_from(arg_slots)) {
                self.emit(
                    RegOp::CallVirtual {
                        site_id: id,
                        arg_end,
                        arg_slots: slots,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                if let Some(Some(next_d)) = self.depths.get(pc + 1) {
                    self.mat_depth = *next_d;
                }
                return;
            }
        }
        self.emit_fallback(pc);
    }
}

fn static_field_meta(
    program: &IntProgram,
    field: &FieldProgram,
    check_text: bool,
) -> Option<(u16, u16)> {
    if check_text && program.profile_static_text(field).is_some() {
        return None;
    }
    let slot = u16::try_from(field.slot).ok()?;
    let owner_class = if program
        .class_environment
        .initializers
        .contains_key(&field.owner)
    {
        match field.owner {
            ClassId::User(idx) if idx != NO_INIT_CLASS => idx,
            _ => return None,
        }
    } else {
        NO_INIT_CLASS
    };
    Some((slot, owner_class))
}

fn instance_field_eligible(
    program: &IntProgram,
    caller_owner: ClassId,
    field: &FieldProgram,
    symbolic_owner: ClassId,
) -> bool {
    protected_field_receiver(
        &program.class_environment,
        field,
        caller_owner,
        symbolic_owner,
    ) && !program
        .class_environment
        .class(symbolic_owner)
        .is_some_and(|c| c.profile_backed_fields)
        && program.class_environment.is_bundle_class(symbolic_owner)
}

fn instance_get_meta(
    program: &IntProgram,
    caller_owner: ClassId,
    field_id: usize,
    symbolic_owner: ClassId,
) -> Option<(u16, u16, FieldStorageKind)> {
    let field = &program.fields[field_id];
    if !instance_field_eligible(program, caller_owner, field, symbolic_owner) {
        return None;
    }
    let (Ok(slot), ClassId::User(owner_class)) = (u16::try_from(field.slot), symbolic_owner) else {
        return None;
    };
    Some((
        slot,
        owner_class,
        FieldStorageKind::from_value_type(field.value_type),
    ))
}
