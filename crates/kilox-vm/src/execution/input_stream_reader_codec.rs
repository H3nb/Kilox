// SPDX-License-Identifier: GPL-3.0-only
//! Charset normalization and character-decoding bytecode builders for `InputStreamReader`.

use super::*;

pub(super) const ENC_ISO8859_1: i32 = 0;
pub(super) const ENC_UTF8: i32 = 1;
pub(super) const ENC_US_ASCII: i32 = 2;
pub(super) const ENC_UTF16BE: i32 = 3;
pub(super) const ENC_UTF16LE: i32 = 4;

pub(in crate::execution) fn encoding_code(units: &[u16]) -> i32 {
    if let Some(code) = legacy_charset::code(units) {
        return code;
    }
    let matches_ascii = |expected: &[u8]| {
        units.len() == expected.len()
            && units
                .iter()
                .zip(expected)
                .all(|(&u, &b)| u <= 0x7f && (u as u8).eq_ignore_ascii_case(&b))
    };
    if matches_ascii(b"ISO-8859-1")
        || matches_ascii(b"ISO8859-1")
        || matches_ascii(b"ISO8859_1")
        || matches_ascii(b"ISO_8859_1")
        || matches_ascii(b"8859_1")
        || matches_ascii(b"8859-1")
        || matches_ascii(b"LATIN1")
        || matches_ascii(b"ISO-LATIN-1")
        || matches_ascii(b"CP819")
        || matches_ascii(b"IBM819")
    {
        ENC_ISO8859_1
    } else if matches_ascii(b"UTF-8") || matches_ascii(b"UTF8") || matches_ascii(b"UTF_8") {
        ENC_UTF8
    } else if matches_ascii(b"US-ASCII")
        || matches_ascii(b"ASCII")
        || matches_ascii(b"ASCII7")
        || matches_ascii(b"ANSI_X3.4-1968")
        || matches_ascii(b"ISO646-US")
        || matches_ascii(b"CP367")
        || matches_ascii(b"IBM367")
    {
        ENC_US_ASCII
    } else if matches_ascii(b"UTF-16BE")
        || matches_ascii(b"UTF-16")
        || matches_ascii(b"UTF16")
        || matches_ascii(b"UTF_16")
        || matches_ascii(b"UNICODEBIGUNMARKED")
        || matches_ascii(b"ISO-10646-UCS-2")
        || matches_ascii(b"UCS-2")
    {
        ENC_UTF16BE
    } else if matches_ascii(b"UTF-16LE") || matches_ascii(b"UNICODELITTLEUNMARKED") {
        ENC_UTF16LE
    } else {
        -1
    }
}

pub(super) fn legacy_decoder(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    natives::inline_static_target(
        natives::NativeId::DecodeLegacyStep,
        b"kilox$decodeLegacy",
        b"(III)J",
        queue.environment,
        queue.methods,
        pc,
    )
}

pub(super) fn patch_zero_branch(ops: &mut [Op], at: usize, target: usize) {
    let Op::ZeroBranch(_, destination) = &mut ops[at] else {
        unreachable!("expected ZeroBranch instruction");
    };
    *destination = target;
}

pub(super) fn patch_compare_branch(ops: &mut [Op], at: usize, target: usize) {
    let Op::CompareBranch(_, destination) = &mut ops[at] else {
        unreachable!("expected CompareBranch instruction");
    };
    *destination = target;
}

pub(super) fn patch_null_branch(ops: &mut [Op], at: usize, target: usize) {
    let Op::NullBranch(_, destination) = &mut ops[at] else {
        unreachable!("expected NullBranch instruction");
    };
    *destination = target;
}

pub(super) fn patch_goto(ops: &mut [Op], at: usize, target: usize) {
    let Op::Goto(destination) = &mut ops[at] else {
        unreachable!("expected Goto instruction");
    };
    *destination = target;
}

fn emit_read_cont(
    ops: &mut Vec<Op>,
    class: ClassId,
    input_field: usize,
    read_site: usize,
    dest: usize,
    bad_cmp_jumps: &mut Vec<usize>,
) {
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(input_field, class),
        Op::CallInstance(read_site),
        Op::StoreInt(dest),
        Op::LoadInt(dest),
        Op::Push(0xC0),
        Op::And,
        Op::Push(0x80),
    ]);
    bad_cmp_jumps.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::NotEqual, 0));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_single_read(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
    class: ClassId,
    input_class: ClassId,
    reader_class: ClassId,
    input_field: usize,
    closed_field: usize,
    encoding_field: usize,
    pending_field: usize,
    lock_field: usize,
) -> Result<(Vec<Op>, Vec<ExceptionHandlerProgram>, usize, usize), PrepareError> {
    let read = byte_io::virtual_site(queue, input_class, b"read", b"()I", pc)?;
    let decode = legacy_decoder(queue, pc)?;
    let io_exception = checked_exception::enqueue(ClassId::IoException, 0, queue, pc)?;
    let mut finish_zero = Vec::new();
    let mut finish_cmp = Vec::new();
    let mut finish_goto = Vec::new();
    let mut bad_zero = Vec::new();
    let mut bad_cmp = Vec::new();

    let mut ops = vec![
        Op::LoadReference(0),
        Op::GetField(lock_field, reader_class),
        Op::StoreReference(1),
        Op::LoadReference(1),
        Op::MonitorEnter,
        Op::LoadReference(0),
        Op::GetField(closed_field, class),
    ];
    let closed_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::NotEqual, 0));
    let try_start = ops.len();
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(encoding_field, class),
        Op::StoreInt(4),
        Op::LoadInt(4),
        Op::Push(legacy_charset::FIRST),
    ]);
    let legacy_branch = ops.len();
    ops.push(Op::CompareBranch(Comparison::GreaterOrEqual, 0));

    // Pending low surrogate from a previously decoded 4-byte UTF-8 scalar.
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(pending_field, class),
        Op::StoreInt(2),
        Op::LoadInt(2),
    ]);
    let no_pending = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Less, 0));
    ops.extend([
        Op::LoadReference(0),
        Op::Push(-1),
        Op::PutField(pending_field, class),
    ]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));

    let read_standard = ops.len();
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(input_field, class),
        Op::CallInstance(read),
        Op::StoreInt(2),
        Op::LoadInt(2),
    ]);
    finish_zero.push(ops.len());
    ops.push(Op::ZeroBranch(Comparison::Less, 0));

    ops.push(Op::LoadInt(4));
    finish_zero.push(ops.len());
    ops.push(Op::ZeroBranch(Comparison::Equal, 0));

    // US-ASCII
    ops.extend([Op::LoadInt(4), Op::Push(ENC_US_ASCII)]);
    let not_ascii_enc = ops.len();
    ops.push(Op::CompareBranch(Comparison::NotEqual, 0));
    ops.extend([Op::LoadInt(2), Op::Push(128)]);
    finish_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    let ascii_bad = ops.len();
    ops.push(Op::Goto(0));

    // UTF-8
    let check_utf8 = ops.len();
    ops.extend([Op::LoadInt(4), Op::Push(ENC_UTF8)]);
    let not_utf8_enc = ops.len();
    ops.push(Op::CompareBranch(Comparison::NotEqual, 0));
    ops.extend([Op::LoadInt(2), Op::Push(128)]);
    finish_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(2), Op::Push(0xC2)]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(2), Op::Push(0xDF)]);
    let utf8_gt2 = ops.len();
    ops.push(Op::CompareBranch(Comparison::Greater, 0));

    // 2-byte UTF-8
    emit_read_cont(&mut ops, class, input_field, read, 5, &mut bad_cmp);
    ops.extend([
        Op::LoadInt(2),
        Op::Push(0x1F),
        Op::And,
        Op::Push(6),
        Op::ShiftLeft,
        Op::LoadInt(5),
        Op::Push(0x3F),
        Op::And,
        Op::Or,
        Op::StoreInt(2),
    ]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));

    // 3-byte UTF-8
    let utf8_3 = ops.len();
    ops.extend([Op::LoadInt(2), Op::Push(0xEF)]);
    let utf8_gt3 = ops.len();
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    emit_read_cont(&mut ops, class, input_field, read, 5, &mut bad_cmp);
    emit_read_cont(&mut ops, class, input_field, read, 6, &mut bad_cmp);
    ops.extend([
        Op::LoadInt(2),
        Op::Push(0x0F),
        Op::And,
        Op::Push(12),
        Op::ShiftLeft,
        Op::LoadInt(5),
        Op::Push(0x3F),
        Op::And,
        Op::Push(6),
        Op::ShiftLeft,
        Op::Or,
        Op::LoadInt(6),
        Op::Push(0x3F),
        Op::And,
        Op::Or,
        Op::StoreInt(5),
        Op::LoadInt(5),
        Op::Push(0x0800),
    ]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(5), Op::Push(0xD800)]);
    let utf8_3_ok = ops.len();
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(5), Op::Push(0xDFFF)]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::LessOrEqual, 0));
    let utf8_3_store = ops.len();
    ops.extend([Op::LoadInt(5), Op::StoreInt(2)]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));

    // 4-byte UTF-8 (emits surrogate pair via pendingChar field)
    let utf8_4 = ops.len();
    ops.extend([Op::LoadInt(2), Op::Push(0xF4)]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    emit_read_cont(&mut ops, class, input_field, read, 5, &mut bad_cmp);
    emit_read_cont(&mut ops, class, input_field, read, 6, &mut bad_cmp);
    emit_read_cont(&mut ops, class, input_field, read, 7, &mut bad_cmp);
    ops.extend([
        Op::LoadInt(2),
        Op::Push(0x07),
        Op::And,
        Op::Push(18),
        Op::ShiftLeft,
        Op::LoadInt(5),
        Op::Push(0x3F),
        Op::And,
        Op::Push(12),
        Op::ShiftLeft,
        Op::Or,
        Op::LoadInt(6),
        Op::Push(0x3F),
        Op::And,
        Op::Push(6),
        Op::ShiftLeft,
        Op::Or,
        Op::LoadInt(7),
        Op::Push(0x3F),
        Op::And,
        Op::Or,
        Op::StoreInt(5),
        Op::LoadInt(5),
        Op::Push(0x1_0000),
    ]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(5), Op::Push(0x10_FFFF)]);
    bad_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([
        Op::LoadInt(5),
        Op::Push(0x1_0000),
        Op::Subtract,
        Op::StoreInt(5),
        Op::LoadReference(0),
        Op::LoadInt(5),
        Op::Push(0x3FF),
        Op::And,
        Op::Push(0xDC00),
        Op::Or,
        Op::PutField(pending_field, class),
        Op::LoadInt(5),
        Op::Push(10),
        Op::UnsignedShiftRight,
        Op::Push(0xD800),
        Op::Or,
        Op::StoreInt(2),
    ]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));

    // UTF-16BE / UTF-16LE
    let utf16 = ops.len();
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(input_field, class),
        Op::CallInstance(read),
        Op::StoreInt(5),
        Op::LoadInt(5),
    ]);
    bad_zero.push(ops.len());
    ops.push(Op::ZeroBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(4), Op::Push(ENC_UTF16LE)]);
    let utf16_le_branch = ops.len();
    ops.push(Op::CompareBranch(Comparison::Equal, 0));
    ops.extend([
        Op::LoadInt(2),
        Op::Push(8),
        Op::ShiftLeft,
        Op::LoadInt(5),
        Op::Or,
        Op::StoreInt(2),
    ]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));
    let utf16_le = ops.len();
    ops.extend([
        Op::LoadInt(5),
        Op::Push(8),
        Op::ShiftLeft,
        Op::LoadInt(2),
        Op::Or,
        Op::StoreInt(2),
    ]);
    finish_goto.push(ops.len());
    ops.push(Op::Goto(0));

    let legacy = ops.len();
    ops.extend([Op::Push(legacy_charset::NEED_BYTE), Op::StoreInt(5)]);
    let next_unit = ops.len();
    ops.extend([
        Op::LoadInt(4),
        Op::LoadReference(0),
        Op::GetField(pending_field, class),
        Op::LoadInt(5),
        Op::Call(decode),
        Op::StoreLong(8),
        Op::LoadReference(0),
        Op::LoadLong(8),
        Op::Push(32),
        Op::ShiftRightLong,
        Op::LongToInt,
        Op::PutField(pending_field, class),
        Op::LoadLong(8),
        Op::LongToInt,
        Op::StoreInt(2),
        Op::LoadInt(2),
        Op::Push(legacy_charset::NEED_BYTE),
    ]);
    finish_cmp.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::NotEqual, 0));
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(input_field, class),
        Op::CallInstance(read),
        Op::StoreInt(5),
        Op::Goto(next_unit),
    ]);

    let bad = ops.len();
    ops.extend([Op::Push(0xFFFD), Op::StoreInt(2)]);

    let finish = ops.len();
    ops.extend([
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::LoadInt(2),
        Op::ReturnInt,
    ]);
    let closed = ops.len();
    ops.extend([
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::AllocateObject(ClassId::IoException),
        Op::Duplicate,
        Op::Call(io_exception),
        Op::Throw,
    ]);
    let handler = ops.len();
    ops.extend([
        Op::StoreReference(3),
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::LoadReference(3),
        Op::Throw,
    ]);

    patch_zero_branch(&mut ops, closed_branch, closed);
    patch_zero_branch(&mut ops, no_pending, read_standard);
    patch_compare_branch(&mut ops, legacy_branch, legacy);
    patch_compare_branch(&mut ops, not_ascii_enc, check_utf8);
    patch_goto(&mut ops, ascii_bad, bad);
    patch_compare_branch(&mut ops, not_utf8_enc, utf16);
    patch_compare_branch(&mut ops, utf8_gt2, utf8_3);
    patch_compare_branch(&mut ops, utf8_gt3, utf8_4);
    patch_compare_branch(&mut ops, utf8_3_ok, utf8_3_store);
    patch_compare_branch(&mut ops, utf16_le_branch, utf16_le);
    for at in bad_zero {
        patch_zero_branch(&mut ops, at, bad);
    }
    for at in bad_cmp {
        patch_compare_branch(&mut ops, at, bad);
    }
    for at in finish_zero {
        patch_zero_branch(&mut ops, at, finish);
    }
    for at in finish_cmp {
        patch_compare_branch(&mut ops, at, finish);
    }
    for at in finish_goto {
        patch_goto(&mut ops, at, finish);
    }

    Ok((
        ops,
        vec![ExceptionHandlerProgram {
            start_pc: try_start,
            end_pc: finish,
            handler_index: handler,
            catch_class: None,
        }],
        4,
        10,
    ))
}
