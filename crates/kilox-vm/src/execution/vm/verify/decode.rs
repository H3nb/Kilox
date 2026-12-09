// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl MethodProgram {
    pub(in crate::execution) fn decode_typed_with_admission(
        code: &Code<'_>,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
        owner: ClassId,
        constructor: bool,
        admission: OpcodeAdmission,
        is_static: bool,
    ) -> Result<Self, PrepareError> {
        let OpcodeAdmission {
            calls: allow_calls,
            references: allow_reference_ops,
            monitors: allow_monitor_ops,
            large_methods,
        } = admission;
        let bytes = code.instructions;
        let max_stack = code.max_stack as usize;
        let max_locals = code.max_locals as usize;
        let local_limit = if allow_reference_ops {
            MAX_TYPED_LOCALS
        } else {
            MAX_LEGACY_LOCALS
        };
        let stack_limit = if large_methods {
            MAX_MIDLET_STACK
        } else {
            MAX_STACK
        };
        let code_limit = if large_methods {
            MAX_MIDLET_CODE
        } else {
            MAX_CODE
        };
        if bytes.len() > code_limit || max_stack > stack_limit || max_locals > local_limit {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("resource budget exceeded"),
            ));
        }
        check_exception_table_budget(code, large_methods)?;
        // Exception dispatch enters a handler with the thrown reference on its stack.
        if max_stack == 0 && !code.exceptions.is_empty() {
            return Err(error(0, PrepareErrorKind::StackOverflow));
        }
        let local_arguments = parameter_local_slots(&parameters, !is_static);
        if local_arguments > MAX_PARAMETER_SLOTS {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("descriptor exceeds JVM parameter slots"),
            ));
        }
        if max_locals < local_arguments {
            return Err(error(0, PrepareErrorKind::InvalidLocal));
        }

        // Decode every byte, including unreachable regions, and record only
        // opcode boundaries. Branch operands are PC-relative to their opcodes.
        let mut instructions = Vec::new();
        let mut switches = Vec::new();
        let mut pc_to_index = vec![None; bytes.len()];
        let mut pc = 0;
        while pc < bytes.len() {
            let at = pc;
            pc_to_index[at] = Some(instructions.len());
            let opcode = bytes[pc];
            pc += 1;
            let op = match opcode {
                0x00 => Op::Nop,
                0x02..=0x08 => Op::Push(opcode as i32 - 3),
                0x09..=0x0a if allow_reference_ops => Op::PushLong(i64::from(opcode - 0x09)),
                0x0b..=0x0d if allow_reference_ops => {
                    Op::PushFloat(f32::from(opcode - 0x0b).to_bits())
                }
                0x0e..=0x0f if allow_reference_ops => {
                    Op::PushDouble(f64::from(opcode - 0x0e).to_bits())
                }
                0x12 if allow_reference_ops => {
                    let index = operand(bytes, at, pc)?;
                    pc += 1;
                    Op::LoadConstant(u16::from(index))
                }
                0x13 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::LoadConstant(u16::from_be_bytes([hi, lo]))
                }
                0x14 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::WideConstant(u16::from_be_bytes([hi, lo]))
                }
                0x10 => {
                    let value = operand(bytes, at, pc)? as i8 as i32;
                    pc += 1;
                    Op::Push(value)
                }
                0x11 => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::Push(i16::from_be_bytes([hi, lo]) as i32)
                }
                0x15..=0x19 | 0x36..=0x3a | 0x84 | 0xc4
                    if allow_reference_ops || matches!(opcode, 0x15 | 0x36 | 0x84) =>
                {
                    let wide = opcode == 0xc4;
                    let local_opcode = if wide {
                        let modified = operand(bytes, at, pc)?;
                        pc += 1;
                        // JVMS Second Edition, wide. CLDC subroutines require
                        // inlining, so the ret form remains outside admission.
                        if !matches!(modified, 0x15..=0x19 | 0x36..=0x3a | 0x84) {
                            return Err(error(at, PrepareErrorKind::UnsupportedOpcode(opcode)));
                        }
                        modified
                    } else {
                        opcode
                    };
                    let first = operand(bytes, at, pc)?;
                    pc += 1;
                    let index = if wide {
                        let second = operand(bytes, at, pc)?;
                        pc += 1;
                        usize::from(u16::from_be_bytes([first, second]))
                    } else {
                        usize::from(first)
                    };
                    match local_opcode {
                        0x15 => Op::LoadInt(index),
                        0x16 => Op::LoadLong(index),
                        0x17 => Op::LoadFloat(index),
                        0x18 => Op::LoadDouble(index),
                        0x19 => Op::LoadReference(index),
                        0x36 => Op::StoreInt(index),
                        0x37 => Op::StoreLong(index),
                        0x38 => Op::StoreFloat(index),
                        0x39 => Op::StoreDouble(index),
                        0x3a => Op::StoreReference(index),
                        0x84 => {
                            let first = operand(bytes, at, pc)?;
                            pc += 1;
                            let change = if wide {
                                let second = operand(bytes, at, pc)?;
                                pc += 1;
                                i32::from(i16::from_be_bytes([first, second]))
                            } else {
                                i32::from(first as i8)
                            };
                            Op::Increment(index, change)
                        }
                        _ => unreachable!("admitted local opcode"),
                    }
                }
                0x1a..=0x1d => Op::LoadInt((opcode - 0x1a) as usize),
                0x1e..=0x21 if allow_reference_ops => Op::LoadLong((opcode - 0x1e) as usize),
                0x22..=0x25 if allow_reference_ops => Op::LoadFloat((opcode - 0x22) as usize),
                0x26..=0x29 if allow_reference_ops => Op::LoadDouble((opcode - 0x26) as usize),
                0x2a..=0x2d if allow_reference_ops => Op::LoadReference((opcode - 0x2a) as usize),
                0x3b..=0x3e => Op::StoreInt((opcode - 0x3b) as usize),
                0x3f..=0x42 if allow_reference_ops => Op::StoreLong((opcode - 0x3f) as usize),
                0x43..=0x46 if allow_reference_ops => Op::StoreFloat((opcode - 0x43) as usize),
                0x47..=0x4a if allow_reference_ops => Op::StoreDouble((opcode - 0x47) as usize),
                0x4b..=0x4e if allow_reference_ops => Op::StoreReference((opcode - 0x4b) as usize),
                0x2e if allow_reference_ops => Op::ArrayLoad(ArrayKind::Int),
                0x2f if allow_reference_ops => Op::ArrayLoad(ArrayKind::Long),
                0x30 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Float),
                0x31 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Double),
                0x32 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Reference),
                0x33 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Byte),
                0x34 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Char),
                0x35 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Short),
                0x4f if allow_reference_ops => Op::ArrayStore(ArrayKind::Int),
                0x50 if allow_reference_ops => Op::ArrayStore(ArrayKind::Long),
                0x51 if allow_reference_ops => Op::ArrayStore(ArrayKind::Float),
                0x52 if allow_reference_ops => Op::ArrayStore(ArrayKind::Double),
                0x53 if allow_reference_ops => Op::ArrayStore(ArrayKind::Reference),
                0x54 if allow_reference_ops => Op::ArrayStore(ArrayKind::Byte),
                0x55 if allow_reference_ops => Op::ArrayStore(ArrayKind::Char),
                0x56 if allow_reference_ops => Op::ArrayStore(ArrayKind::Short),
                0x91 if allow_reference_ops => Op::IntToByte,
                0x92 if allow_reference_ops => Op::IntToChar,
                0x93 if allow_reference_ops => Op::IntToShort,
                0xbc if allow_reference_ops => {
                    let atype = operand(bytes, at, pc)?;
                    pc += 1;
                    Op::NewArray(match atype {
                        4 => ArrayKind::Boolean,
                        5 => ArrayKind::Char,
                        8 => ArrayKind::Byte,
                        9 => ArrayKind::Short,
                        10 => ArrayKind::Int,
                        11 => ArrayKind::Long,
                        6 => ArrayKind::Float,
                        7 => ArrayKind::Double,
                        _ => {
                            return Err(error(
                                at,
                                PrepareErrorKind::UnsupportedMethod(
                                    "unsupported newarray element type",
                                ),
                            ))
                        }
                    })
                }
                0xbe if allow_reference_ops => Op::ArrayLength,
                0x60 => Op::Add,
                0x64 => Op::Subtract,
                0x68 => Op::Multiply,
                0x6c if allow_reference_ops => Op::Divide,
                0x70 if allow_reference_ops => Op::Remainder,
                0x74 if allow_reference_ops => Op::Negate,
                0x61 if allow_reference_ops => Op::AddLong,
                0x65 if allow_reference_ops => Op::SubtractLong,
                0x69 if allow_reference_ops => Op::MultiplyLong,
                0x6d if allow_reference_ops => Op::DivideLong,
                0x71 if allow_reference_ops => Op::RemainderLong,
                0x75 if allow_reference_ops => Op::NegateLong,
                0x62 if allow_reference_ops => Op::AddFloat,
                0x66 if allow_reference_ops => Op::SubtractFloat,
                0x6a if allow_reference_ops => Op::MultiplyFloat,
                0x6e if allow_reference_ops => Op::DivideFloat,
                0x72 if allow_reference_ops => Op::RemainderFloat,
                0x76 if allow_reference_ops => Op::NegateFloat,
                0x63 if allow_reference_ops => Op::AddDouble,
                0x67 if allow_reference_ops => Op::SubtractDouble,
                0x6b if allow_reference_ops => Op::MultiplyDouble,
                0x6f if allow_reference_ops => Op::DivideDouble,
                0x73 if allow_reference_ops => Op::RemainderDouble,
                0x77 if allow_reference_ops => Op::NegateDouble,
                0x78 if allow_reference_ops => Op::ShiftLeft,
                0x79 if allow_reference_ops => Op::ShiftLeftLong,
                0x7a if allow_reference_ops => Op::ShiftRight,
                0x7b if allow_reference_ops => Op::ShiftRightLong,
                0x7c if allow_reference_ops => Op::UnsignedShiftRight,
                0x7d if allow_reference_ops => Op::UnsignedShiftRightLong,
                0x7e if allow_reference_ops => Op::And,
                0x7f if allow_reference_ops => Op::AndLong,
                0x80 if allow_reference_ops => Op::Or,
                0x81 if allow_reference_ops => Op::OrLong,
                0x82 if allow_reference_ops => Op::Xor,
                0x83 if allow_reference_ops => Op::XorLong,
                0x85 if allow_reference_ops => Op::IntToLong,
                0x86 if allow_reference_ops => Op::IntToFloat,
                0x88 if allow_reference_ops => Op::LongToInt,
                0x89 if allow_reference_ops => Op::LongToFloat,
                0x8b if allow_reference_ops => Op::FloatToInt,
                0x8c if allow_reference_ops => Op::FloatToLong,
                0x87 if allow_reference_ops => Op::IntToDouble,
                0x8a if allow_reference_ops => Op::LongToDouble,
                0x8d if allow_reference_ops => Op::FloatToDouble,
                0x8e if allow_reference_ops => Op::DoubleToInt,
                0x8f if allow_reference_ops => Op::DoubleToLong,
                0x90 if allow_reference_ops => Op::DoubleToFloat,
                0x94 if allow_reference_ops => Op::CompareLong,
                0x95 if allow_reference_ops => Op::CompareFloat { nan_result: -1 },
                0x96 if allow_reference_ops => Op::CompareFloat { nan_result: 1 },
                0x97 if allow_reference_ops => Op::CompareDouble { nan_result: -1 },
                0x98 if allow_reference_ops => Op::CompareDouble { nan_result: 1 },
                0x99..=0xa4 if opcode >= 0x9f || allow_reference_ops => {
                    let cmp = match (opcode - 0x99) % 6 {
                        0 => Comparison::Equal,
                        1 => Comparison::NotEqual,
                        2 => Comparison::Less,
                        3 => Comparison::GreaterOrEqual,
                        4 => Comparison::Greater,
                        _ => Comparison::LessOrEqual,
                    };
                    pc += 2;
                    if opcode <= 0x9e {
                        Op::ZeroBranch(cmp, branch_target(bytes, at)?)
                    } else {
                        Op::CompareBranch(cmp, branch_target(bytes, at)?)
                    }
                }
                0xa5..=0xa6 if allow_reference_ops => {
                    let condition = if opcode == 0xa5 {
                        Comparison::Equal
                    } else {
                        Comparison::NotEqual
                    };
                    pc += 2;
                    Op::ReferenceCompareBranch(condition, branch_target(bytes, at)?)
                }
                0xa7 => {
                    pc += 2;
                    Op::Goto(branch_target(bytes, at)?)
                }
                0xc8 if allow_reference_ops => {
                    pc += 4;
                    Op::Goto(lazy_link::wide_branch_target(bytes, at)?)
                }
                0xaa | 0xab if allow_reference_ops => {
                    let (table, end) = SwitchProgram::decode(bytes, at, opcode)?;
                    pc = end;
                    let id = switches.len();
                    switches.push(table);
                    Op::Switch(id)
                }
                0xac => Op::ReturnInt,
                0xae if allow_reference_ops => Op::ReturnFloat,
                0xaf if allow_reference_ops => Op::ReturnDouble,
                0xad if allow_reference_ops => Op::ReturnLong,
                0xb0 if allow_reference_ops => Op::ReturnReference,
                0xb1 if allow_reference_ops => Op::ReturnVoid,
                0xb2..=0xb5 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    let index = u16::from_be_bytes([hi, lo]);
                    match opcode {
                        0xb2 => Op::GetStatic(index as usize),
                        0xb3 => Op::PutStatic(index as usize),
                        0xb4 => Op::GetField(index as usize, owner),
                        _ => Op::PutField(index as usize, owner),
                    }
                }
                0xb8 if allow_calls => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::Invoke(u16::from_be_bytes([hi, lo]))
                }
                0xb7 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::InvokeSpecial(u16::from_be_bytes([hi, lo]))
                }
                0xb6 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::InvokeVirtual(u16::from_be_bytes([hi, lo]))
                }
                0xb9 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    let count = operand(bytes, at, pc + 2)?;
                    let reserved = operand(bytes, at, pc + 3)?;
                    pc += 4;
                    Op::InvokeInterface {
                        index: u16::from_be_bytes([hi, lo]),
                        count,
                        reserved,
                    }
                }
                0xbd if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::NewReferenceArrayConstant(u16::from_be_bytes([hi, lo]))
                }
                0xc5 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    let dimensions = operand(bytes, at, pc + 2)?;
                    pc += 3;
                    Op::NewMultiArrayConstant {
                        index: u16::from_be_bytes([hi, lo]),
                        dimensions,
                    }
                }
                0xbb if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::New(u16::from_be_bytes([hi, lo]))
                }
                0xc0..=0xc1 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    let index = u16::from_be_bytes([hi, lo]);
                    if opcode == 0xc0 {
                        Op::CheckCastConstant(index)
                    } else {
                        Op::InstanceOfConstant(index)
                    }
                }
                0xc2 if allow_monitor_ops => Op::MonitorEnter,
                0xc3 if allow_monitor_ops => Op::MonitorExit,
                0xbf if allow_reference_ops => Op::Throw,
                0x57 if allow_reference_ops => Op::Pop,
                0x58 if allow_reference_ops => Op::Pop2,
                0x59 if allow_reference_ops => Op::Duplicate,
                0x5a if allow_reference_ops => Op::DuplicateUnder {
                    words: 1,
                    beneath: 1,
                },
                0x5b if allow_reference_ops => Op::DuplicateUnder {
                    words: 1,
                    beneath: 2,
                },
                0x5c if allow_reference_ops => Op::Duplicate2,
                0x5d if allow_reference_ops => Op::DuplicateUnder {
                    words: 2,
                    beneath: 1,
                },
                0x5e if allow_reference_ops => Op::DuplicateUnder {
                    words: 2,
                    beneath: 2,
                },
                0x5f if allow_reference_ops => Op::Swap,
                0x01 if allow_reference_ops => Op::PushNull,
                0xc6..=0xc7 if allow_reference_ops => {
                    pc += 2;
                    Op::NullBranch(opcode == 0xc6, branch_target(bytes, at)?)
                }
                _ => return Err(error(at, PrepareErrorKind::UnsupportedOpcode(opcode))),
            };
            if matches!(
                op,
                Op::LoadInt(i)
                    | Op::StoreInt(i)
                    | Op::LoadFloat(i)
                    | Op::StoreFloat(i)
                    | Op::LoadReference(i)
                    | Op::StoreReference(i)
                    | Op::Increment(i, _)
                    if i >= max_locals
            ) {
                return Err(error(at, PrepareErrorKind::InvalidLocal));
            }
            if matches!(op, Op::LoadLong(i) | Op::StoreLong(i) | Op::LoadDouble(i) | Op::StoreDouble(i)
                if i.checked_add(1).is_none_or(|tail| tail >= max_locals))
            {
                return Err(error(at, PrepareErrorKind::InvalidLocal));
            }
            instructions.push(Instruction { pc: at, op });
        }

        // Replace bytecode targets with indices only after all boundaries are known.
        for instruction in &mut instructions {
            if let Op::Switch(id) = instruction.op {
                switches[id].resolve_targets(&pc_to_index, instruction.pc)?;
                continue;
            }
            let target = match &mut instruction.op {
                Op::CompareBranch(_, target)
                | Op::ZeroBranch(_, target)
                | Op::ReferenceCompareBranch(_, target)
                | Op::NullBranch(_, target)
                | Op::Goto(target) => target,
                _ => continue,
            };
            *target = pc_to_index[*target]
                .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidBranchTarget))?;
        }

        let mut exception_handlers = Vec::with_capacity(code.exceptions.len());
        for handler in &code.exceptions {
            let start_pc = handler.start_pc as usize;
            let end_pc = handler.end_pc as usize;
            let handler_pc = handler.handler_pc as usize;
            if start_pc >= end_pc || end_pc > bytes.len() {
                return Err(error(start_pc, PrepareErrorKind::InvalidExceptionHandler));
            }
            pc_to_index
                .get(start_pc)
                .copied()
                .flatten()
                .ok_or_else(|| error(start_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            if end_pc != bytes.len() {
                pc_to_index
                    .get(end_pc)
                    .copied()
                    .flatten()
                    .ok_or_else(|| error(end_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            }
            let handler_index = pc_to_index
                .get(handler_pc)
                .copied()
                .flatten()
                .ok_or_else(|| error(handler_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            if max_stack == 0 {
                return Err(error(handler_pc, PrepareErrorKind::StackOverflow));
            }
            exception_handlers.push(ExceptionHandlerProgram {
                start_pc,
                end_pc,
                handler_index,
                catch_class: (handler.catch_type != 0).then_some(ClassId::Throwable),
            });
        }

        if instructions.is_empty() {
            return Err(error(0, PrepareErrorKind::MissingReturn));
        }

        Ok(Self {
            instructions,
            code_len: bytes.len(),
            max_stack,
            max_locals,
            parameters,
            return_type,
            owner,
            access_flags: if is_static { 0x0009 } else { 0x0001 },
            is_static,
            constructor,
            name: Vec::new(),
            descriptor: Vec::new(),
            exception_handlers,
            native_hook: None,
            switches,
        })
    }
}
