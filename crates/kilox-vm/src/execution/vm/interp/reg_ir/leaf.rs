// SPDX-License-Identifier: MPL-2.0
//! Bytecode-verified leaf method recognizers for in-loop virtual call execution.
//!
//! Each matched pattern records exact field slots and has an exact, verified
//! guest instruction count so inline execution preserves 100% bit-for-bit parity
//! with the canonical single-step interpreter.

use super::{
    byte_io, class_init, protected_field_receiver, uses_implicit_monitor, ArrayKind, ClassId,
    Comparison, FastReturnKind, FieldStorageKind, IntProgram, MethodProgram, Op, ReturnType,
    ValueType, NO_INIT_CLASS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafPattern {
    None,
    PackageInput,
    /// `[LoadReference(0), GetField(slot), Return{Int|Long|Float|Double|Reference}]` (4 steps).
    GetField {
        slot: u16,
        owner_class: u16,
        kind: FieldStorageKind,
        sync: bool,
    },
    /// Synchronized bounds-checked reference array load (`Vector.elementAt(I)`, 12 steps).
    SyncRefArrayAt {
        count_slot: u16,
        array_slot: u16,
        owner_class: u16,
    },
    /// Synchronized single-byte buffer stream read (`ByteArrayInputStream.read()`, 20 steps).
    SyncByteStreamRead {
        buf_slot: u16,
        pos_slot: u16,
        count_slot: u16,
        owner_class: u16,
    },
    /// Synchronized non-growing char-buffer append (`StringBuffer.append(C)`, 21 steps).
    SyncCharBufAppend {
        chars_slot: u16,
        len_slot: u16,
        owner_class: u16,
    },
    /// Synchronized non-growing byte-buffer write (`ByteArrayOutputStream.write(I)`, 23 steps).
    SyncByteBufWrite {
        buf_slot: u16,
        count_slot: u16,
        closed_slot: u16,
        owner_class: u16,
    },
    /// Static 0-arg `[CurrentTimeMillis, ReturnLong]` wrapper (3 steps).
    StaticCurrentTimeMillis,
    /// Static 0-arg `[GetStatic(slot), Return*]` getter (3 steps).
    StaticGetField {
        slot: u16,
        owner_class: u16,
    },
    /// Static 0-arg `[Push(val), ReturnInt]` constant getter (3 steps).
    StaticConstInt(i32),
}

fn detect_static_leaf_pattern(program: &IntProgram, method: &MethodProgram) -> LeafPattern {
    let ops = &method.instructions;
    if !method.parameters.is_empty() || ops.len() != 2 {
        return LeafPattern::None;
    }
    match (ops[0].op, ops[1].op) {
        (Op::CurrentTimeMillis, Op::ReturnLong) if method.return_type == ReturnType::Long => {
            LeafPattern::StaticCurrentTimeMillis
        }
        (Op::Push(val), Op::ReturnInt) if method.return_type == ReturnType::Int => {
            LeafPattern::StaticConstInt(val)
        }
        (
            Op::GetStatic(fid),
            ret @ (Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference),
        ) => {
            let Some(field) = program.fields.get(fid) else {
                return LeafPattern::None;
            };
            let ret_matches = matches!(
                (ret, field.value_type),
                (Op::ReturnInt, ValueType::Int)
                    | (Op::ReturnLong, ValueType::Long)
                    | (Op::ReturnFloat, ValueType::Float)
                    | (Op::ReturnDouble, ValueType::Double)
                    | (Op::ReturnReference, ValueType::Reference(_))
            );
            if !field.is_static || !ret_matches || program.profile_static_text(field).is_some() {
                return LeafPattern::None;
            }
            if let (ReturnType::Reference(expected), ValueType::Reference(actual)) =
                (method.return_type, field.value_type)
            {
                if program
                    .class_environment
                    .class(expected)
                    .is_some_and(|c| c.is_interface)
                    && !program.class_environment.is_assignable(actual, expected)
                {
                    return LeafPattern::None;
                }
            }
            let Ok(slot) = u16::try_from(field.slot) else {
                return LeafPattern::None;
            };
            let owner_class = if program
                .class_environment
                .initializers
                .contains_key(&field.owner)
            {
                match field.owner {
                    ClassId::User(idx) if idx != NO_INIT_CLASS => idx,
                    _ => return LeafPattern::None,
                }
            } else {
                NO_INIT_CLASS
            };
            LeafPattern::StaticGetField { slot, owner_class }
        }
        _ => LeafPattern::None,
    }
}

fn fast_user_field_slot(
    program: &IntProgram,
    caller_owner: ClassId,
    field_id: usize,
    symbolic_owner: ClassId,
    expected_desc: Option<&[u8]>,
) -> Option<(u16, u16)> {
    let field = program.fields.get(field_id)?;
    if field.is_static {
        return None;
    }
    if let Some(desc) = expected_desc {
        if field.descriptor.as_slice() != desc {
            return None;
        }
    }
    if !protected_field_receiver(
        &program.class_environment,
        field,
        caller_owner,
        symbolic_owner,
    ) {
        return None;
    }
    if !program.class_environment.is_bundle_class(symbolic_owner)
        || program
            .class_environment
            .class(symbolic_owner)
            .is_some_and(|c| c.profile_backed_fields)
    {
        return None;
    }
    let (Ok(slot), ClassId::User(owner_class)) = (u16::try_from(field.slot), symbolic_owner) else {
        return None;
    };
    Some((slot, owner_class))
}

pub(super) fn detect_leaf_pattern(
    program: &IntProgram,
    method: &MethodProgram,
    return_kind: FastReturnKind,
) -> LeafPattern {
    if matches!(
        byte_io::native_call(method),
        Some(byte_io::IoCall::PackageInput(
            crate::execution::cldc::byte_input::Call::Read
                | crate::execution::cldc::byte_input::Call::ReadRange
                | crate::execution::cldc::byte_input::Call::Available
                | crate::execution::cldc::byte_input::Call::Skip
        ))
    ) {
        return LeafPattern::PackageInput;
    }
    if method.constructor
        || method.native_hook.is_some()
        || !method.exception_handlers.is_empty()
        || class_init::driver(method)
        || program.direct_profile_call(method).is_some()
        || byte_io::native_call(method).is_some()
    {
        return LeafPattern::None;
    }
    if method.is_static {
        if uses_implicit_monitor(method) || return_kind != FastReturnKind::Plain {
            return LeafPattern::None;
        }
        return detect_static_leaf_pattern(program, method);
    }
    let sync = uses_implicit_monitor(method);
    if sync && return_kind != FastReturnKind::SyncInstance {
        return LeafPattern::None;
    }
    if !sync && return_kind != FastReturnKind::Plain {
        return LeafPattern::None;
    }
    let ops = &method.instructions;

    // 1. Trivial 3-op field getter: `return this.field;` (4 steps including CallVirtual).
    if method.parameters.is_empty() && ops.len() == 3 {
        if let (
            Op::LoadReference(0),
            Op::GetField(fid, sym_owner),
            Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference,
        ) = (ops[0].op, ops[1].op, ops[2].op)
        {
            if let Some((slot, owner_class)) =
                fast_user_field_slot(program, method.owner, fid, sym_owner, None)
            {
                let field_type = program.fields[fid].value_type;
                if let (ReturnType::Reference(expected), ValueType::Reference(actual)) =
                    (method.return_type, field_type)
                {
                    if program
                        .class_environment
                        .class(expected)
                        .is_some_and(|c| c.is_interface)
                        && !program.class_environment.is_assignable(actual, expected)
                    {
                        return LeafPattern::None;
                    }
                }
                let kind = FieldStorageKind::from_value_type(field_type);
                return LeafPattern::GetField {
                    slot,
                    owner_class,
                    kind,
                    sync,
                };
            }
        }
    }

    if !sync {
        return LeafPattern::None;
    }

    // 2. Synchronized bounds-checked reference array element getter (`Vector.elementAt(I)`, 12 steps).
    if method.parameters.as_slice() == [ValueType::Int]
        && matches!(method.return_type, ReturnType::Reference(_))
        && ops.len() == 15
    {
        if let (
            Op::LoadInt(1),
            Op::ZeroBranch(Comparison::Less, throw_pc),
            Op::LoadInt(1),
            Op::LoadReference(0),
            Op::GetField(count_fid, count_owner),
            Op::CompareBranch(Comparison::Less, load_pc),
            Op::LoadReference(0),
            Op::GetField(arr_fid, arr_owner),
            Op::LoadInt(1),
            Op::ArrayLoad(ArrayKind::Reference),
            Op::ReturnReference,
        ) = (
            ops[0].op, ops[1].op, ops[2].op, ops[3].op, ops[4].op, ops[5].op, ops[10].op,
            ops[11].op, ops[12].op, ops[13].op, ops[14].op,
        ) {
            if throw_pc == 6 && load_pc == 10 && count_owner == arr_owner {
                if let (Some((count_slot, owner_class)), Some((array_slot, _))) = (
                    fast_user_field_slot(program, method.owner, count_fid, count_owner, Some(b"I")),
                    fast_user_field_slot(
                        program,
                        method.owner,
                        arr_fid,
                        arr_owner,
                        Some(b"[Ljava/lang/Object;"),
                    ),
                ) {
                    return LeafPattern::SyncRefArrayAt {
                        count_slot,
                        array_slot,
                        owner_class,
                    };
                }
            }
        }
    }

    // 3. Synchronized ByteArrayInputStream.read() (20 steps on non-EOF).
    if method.parameters.is_empty() && method.return_type == ReturnType::Int && ops.len() == 20 {
        if let (
            Op::LoadReference(0),
            Op::GetField(pos_fid1, pos_owner1),
            Op::LoadReference(0),
            Op::GetField(count_fid, count_owner),
            Op::CompareBranch(Comparison::GreaterOrEqual, 18),
            Op::LoadReference(0),
            Op::GetField(buf_fid, buf_owner),
            Op::LoadReference(0),
            Op::Duplicate,
            Op::GetField(pos_fid2, pos_owner2),
            Op::DuplicateUnder {
                words: 1,
                beneath: 1,
            },
            Op::Push(1),
            Op::Add,
            Op::PutField(pos_fid3, pos_owner3),
            Op::ArrayLoad(ArrayKind::Byte),
            Op::Push(255),
            Op::And,
            Op::Goto(19),
            Op::Push(-1),
            Op::ReturnInt,
        ) = (
            ops[0].op, ops[1].op, ops[2].op, ops[3].op, ops[4].op, ops[5].op, ops[6].op, ops[7].op,
            ops[8].op, ops[9].op, ops[10].op, ops[11].op, ops[12].op, ops[13].op, ops[14].op,
            ops[15].op, ops[16].op, ops[17].op, ops[18].op, ops[19].op,
        ) {
            if pos_fid1 == pos_fid2
                && pos_fid2 == pos_fid3
                && pos_owner1 == pos_owner2
                && pos_owner2 == pos_owner3
                && pos_owner1 == count_owner
                && pos_owner1 == buf_owner
            {
                if let (Some((pos_slot, owner_class)), Some((count_slot, _)), Some((buf_slot, _))) = (
                    fast_user_field_slot(program, method.owner, pos_fid1, pos_owner1, Some(b"I")),
                    fast_user_field_slot(program, method.owner, count_fid, count_owner, Some(b"I")),
                    fast_user_field_slot(program, method.owner, buf_fid, buf_owner, Some(b"[B")),
                ) {
                    return LeafPattern::SyncByteStreamRead {
                        buf_slot,
                        pos_slot,
                        count_slot,
                        owner_class,
                    };
                }
            }
        }
    }

    // 4. Synchronized StringBuffer.append(char) non-growing path (21 steps).
    if method.parameters.as_slice() == [ValueType::Int]
        && matches!(method.return_type, ReturnType::Reference(_))
        && ops.len() == 25
    {
        if let (
            Op::LoadReference(0),
            Op::GetField(len_fid1, len_owner1),
            Op::StoreInt(2),
            Op::LoadInt(2),
            Op::LoadReference(0),
            Op::GetField(chars_fid1, chars_owner1),
            Op::ArrayLength,
            Op::CompareBranch(Comparison::Less, 13),
            Op::LoadReference(0),
            Op::GetField(chars_fid2, chars_owner2),
            Op::LoadInt(2),
            Op::LoadInt(1),
            Op::ArrayStore(ArrayKind::Char),
            Op::LoadReference(0),
            Op::LoadInt(2),
            Op::Push(1),
            Op::Add,
            Op::PutField(len_fid2, len_owner2),
            Op::LoadReference(0),
            Op::ReturnReference,
        ) = (
            ops[0].op, ops[1].op, ops[2].op, ops[3].op, ops[4].op, ops[5].op, ops[6].op, ops[7].op,
            ops[13].op, ops[14].op, ops[15].op, ops[16].op, ops[17].op, ops[18].op, ops[19].op,
            ops[20].op, ops[21].op, ops[22].op, ops[23].op, ops[24].op,
        ) {
            if len_fid1 == len_fid2
                && chars_fid1 == chars_fid2
                && len_owner1 == len_owner2
                && len_owner1 == chars_owner1
                && chars_owner1 == chars_owner2
            {
                if let (Some((len_slot, owner_class)), Some((chars_slot, _))) = (
                    fast_user_field_slot(program, method.owner, len_fid1, len_owner1, Some(b"I")),
                    fast_user_field_slot(
                        program,
                        method.owner,
                        chars_fid1,
                        chars_owner1,
                        Some(b"[C"),
                    ),
                ) {
                    return LeafPattern::SyncCharBufAppend {
                        chars_slot,
                        len_slot,
                        owner_class,
                    };
                }
            }
        }
    }

    // 5. Synchronized ByteArrayOutputStream.write(int) non-growing path (23 steps).
    if method.parameters.as_slice() == [ValueType::Int]
        && method.return_type == ReturnType::Void
        && ops.len() >= 22
    {
        if let (
            Op::LoadReference(0),
            Op::GetField(closed_fid, closed_owner),
            Op::ZeroBranch(Comparison::NotEqual, slow_pc1),
            Op::LoadReference(0),
            Op::GetField(count_fid1, count_owner1),
            Op::LoadReference(0),
            Op::GetField(buf_fid1, buf_owner1),
            Op::ArrayLength,
            Op::CompareBranch(Comparison::GreaterOrEqual, slow_pc2),
            Op::LoadReference(0),
            Op::GetField(buf_fid2, buf_owner2),
            Op::LoadReference(0),
            Op::Duplicate,
            Op::GetField(count_fid2, count_owner2),
            Op::DuplicateUnder {
                words: 1,
                beneath: 1,
            },
            Op::Push(1),
            Op::Add,
            Op::PutField(count_fid3, count_owner3),
            Op::LoadInt(1),
            Op::IntToByte,
            Op::ArrayStore(ArrayKind::Byte),
            Op::ReturnVoid,
        ) = (
            ops[0].op, ops[1].op, ops[2].op, ops[3].op, ops[4].op, ops[5].op, ops[6].op, ops[7].op,
            ops[8].op, ops[9].op, ops[10].op, ops[11].op, ops[12].op, ops[13].op, ops[14].op,
            ops[15].op, ops[16].op, ops[17].op, ops[18].op, ops[19].op, ops[20].op, ops[21].op,
        ) {
            if slow_pc1 == 22
                && slow_pc2 == 22
                && count_fid1 == count_fid2
                && count_fid2 == count_fid3
                && buf_fid1 == buf_fid2
                && closed_owner == count_owner1
                && count_owner1 == count_owner2
                && count_owner2 == count_owner3
                && count_owner1 == buf_owner1
                && buf_owner1 == buf_owner2
            {
                if let (
                    Some((closed_slot, owner_class)),
                    Some((count_slot, _)),
                    Some((buf_slot, _)),
                ) = (
                    fast_user_field_slot(
                        program,
                        method.owner,
                        closed_fid,
                        closed_owner,
                        Some(b"Z"),
                    ),
                    fast_user_field_slot(
                        program,
                        method.owner,
                        count_fid1,
                        count_owner1,
                        Some(b"I"),
                    ),
                    fast_user_field_slot(program, method.owner, buf_fid1, buf_owner1, Some(b"[B")),
                ) {
                    return LeafPattern::SyncByteBufWrite {
                        buf_slot,
                        count_slot,
                        closed_slot,
                        owner_class,
                    };
                }
            }
        }
    }

    LeafPattern::None
}
