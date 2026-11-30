// SPDX-License-Identifier: GPL-3.0-only

use super::*;

impl MethodProgram {
    pub(super) fn decode(
        code: &Code<'_>,
        arguments: usize,
        allow_calls: bool,
    ) -> Result<Self, PrepareError> {
        Self::decode_typed(
            code,
            vec![ValueType::Int; arguments],
            ReturnType::Int,
            ClassId::User(0),
            false,
            allow_calls,
            false,
        )
    }

    pub(super) fn decode_typed(
        code: &Code<'_>,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
        owner: ClassId,
        constructor: bool,
        allow_calls: bool,
        allow_reference_ops: bool,
    ) -> Result<Self, PrepareError> {
        Self::decode_typed_with_admission(
            code,
            parameters,
            return_type,
            owner,
            constructor,
            OpcodeAdmission {
                calls: allow_calls,
                references: allow_reference_ops,
                monitors: false,
                large_methods: false,
            },
            !constructor,
        )
    }

    pub(super) fn decode_typed_with_admission(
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
        let handler_limit = if large_methods {
            MAX_MIDLET_EXCEPTION_HANDLERS
        } else {
            MAX_EXCEPTION_HANDLERS
        };
        if code.exceptions.len() > handler_limit {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
            ));
        }
        let local_arguments = parameter_local_slots(&parameters, !is_static);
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
                0x99..=0x9e if allow_reference_ops => {
                    let condition = match opcode {
                        0x99 => Comparison::Equal,
                        0x9a => Comparison::NotEqual,
                        0x9b => Comparison::Less,
                        0x9c => Comparison::GreaterOrEqual,
                        0x9d => Comparison::Greater,
                        _ => Comparison::LessOrEqual,
                    };
                    pc += 2;
                    Op::ZeroBranch(condition, branch_target(bytes, at)?)
                }
                0x9f..=0xa4 => {
                    let condition = match opcode {
                        0x9f => Comparison::Equal,
                        0xa0 => Comparison::NotEqual,
                        0xa1 => Comparison::Less,
                        0xa2 => Comparison::GreaterOrEqual,
                        0xa3 => Comparison::Greater,
                        _ => Comparison::LessOrEqual,
                    };
                    pc += 2;
                    Op::CompareBranch(condition, branch_target(bytes, at)?)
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

    #[cfg(test)]
    pub(super) fn validate(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
    ) -> Result<(), PrepareError> {
        self.validate_with_environment(
            methods,
            fields,
            &ClassEnvironment::test_environment(),
            &[],
            &[],
        )
    }

    pub(super) fn validate_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
        stack_map: &[stack_map::Frame],
    ) -> Result<(), PrepareError> {
        let positions: Vec<_> = stack_map.iter().map(|frame| frame.position).collect();
        let inferred = self.validate_at_positions_with_environment(
            methods,
            fields,
            &positions,
            environment,
            call_sites,
        )?;
        stack_map::check(self, stack_map, &inferred, environment)
    }

    /// Validate the method with the same data-flow analysis used at prepare
    /// time, returning only requested instruction-entry facts. Checkpoint
    /// validation uses this to avoid retaining dense verifier state per method.
    #[cfg(test)]
    pub(super) fn validate_at_positions(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        self.validate_at_positions_with_environment(
            methods,
            fields,
            requested_positions,
            &ClassEnvironment::test_environment(),
            &[],
        )
    }

    pub(super) fn validate_at_positions_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        let instructions = &self.instructions;
        let mut entry = FrameShape {
            stack: Vec::new(),
            locals: vec![None; self.max_locals],
            constructor_super_initialized: self.constructor
                && environment
                    .class(self.owner)
                    .is_some_and(|class| class.superclass.is_none()),
        };
        let mut first_parameter = 0;
        if !self.is_static {
            entry.locals[0] = Some(if self.constructor {
                VerificationValue::UninitializedThis(self.owner)
            } else {
                VerificationValue::Reference(self.owner)
            });
            first_parameter = 1;
        }
        for parameter in &self.parameters {
            entry.locals[first_parameter] = Some(verification_value_type(*parameter));
            if parameter.local_slots() == 2 {
                entry.locals[first_parameter + 1] = Some(VerificationValue::WideTail);
            }
            first_parameter += parameter.local_slots();
        }

        let mut states = vec![None::<FrameShape>; instructions.len()];
        states[0] = Some(entry);
        let mut pending = VecDeque::from([0]);
        while let Some(index) = pending.pop_front() {
            let instruction = &instructions[index];
            let mut out = states[index].as_ref().expect("queued state").clone();
            let successors = match instruction.op {
                Op::Nop => vec![index + 1],
                Op::Push(_) => {
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::PushLong(_) => {
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::PushFloat(_) => {
                    out.stack.push(VerificationValue::Float);
                    vec![index + 1]
                }
                Op::PushDouble(_) => {
                    out.stack.push(VerificationValue::Double);
                    vec![index + 1]
                }
                Op::PushNull => {
                    out.stack.push(VerificationValue::Null);
                    vec![index + 1]
                }
                Op::LoadInt(local) | Op::LoadFloat(local) => {
                    let value = out.locals[local].ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::UninitializedLocal)
                    })?;
                    let expected = match instruction.op {
                        Op::LoadFloat(_) => VerificationValue::Float,
                        _ => VerificationValue::Int,
                    };
                    if value != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(value);
                    vec![index + 1]
                }
                Op::LoadLong(local) | Op::LoadDouble(local) => {
                    let expected = if matches!(instruction.op, Op::LoadLong(_)) {
                        VerificationValue::Long
                    } else {
                        VerificationValue::Double
                    };
                    if out.locals[local] != Some(expected)
                        || out.locals[local + 1] != Some(VerificationValue::WideTail)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                    }
                    out.stack.push(expected);
                    vec![index + 1]
                }
                Op::LoadReference(local) => {
                    let value = out.locals[local].ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::UninitializedLocal)
                    })?;
                    if !is_reference_value(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(value);
                    vec![index + 1]
                }
                Op::StoreInt(local) | Op::StoreFloat(local) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    let expected = match instruction.op {
                        Op::StoreFloat(_) => VerificationValue::Float,
                        _ => VerificationValue::Int,
                    };
                    if value != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, value, 1);
                    vec![index + 1]
                }
                Op::StoreLong(local) | Op::StoreDouble(local) => {
                    let expected = if matches!(instruction.op, Op::StoreLong(_)) {
                        VerificationValue::Long
                    } else {
                        VerificationValue::Double
                    };
                    if pop_type(&mut out.stack, instruction.pc)? != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, expected, 2);
                    vec![index + 1]
                }
                Op::StoreReference(local) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_reference_value(value) && !is_uninitialized(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, value, 1);
                    vec![index + 1]
                }
                Op::Increment(local, _) => {
                    if out.locals[local] != Some(VerificationValue::Int) {
                        return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                    }
                    vec![index + 1]
                }
                Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CheckCast(target) | Op::InstanceOf(target) => {
                    if environment.class(target).is_none()
                        || !is_initialized_reference(pop_type(&mut out.stack, instruction.pc)?)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack
                        .push(if matches!(instruction.op, Op::CheckCast(_)) {
                            VerificationValue::Reference(target)
                        } else {
                            VerificationValue::Int
                        });
                    vec![index + 1]
                }
                Op::NewArray(_) | Op::NewTypedArray(_) => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let array = match instruction.op {
                        Op::NewArray(kind) => kind.class(),
                        Op::NewTypedArray(array) => array,
                        _ => unreachable!(),
                    };
                    out.stack.push(VerificationValue::Reference(array));
                    vec![index + 1]
                }
                Op::NewMultiArray { class, dimensions } => {
                    for _ in 0..dimensions {
                        if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(VerificationValue::Reference(class));
                    vec![index + 1]
                }
                Op::InitializeClass(_) | Op::InitializeConstants(_) => vec![index + 1],
                Op::VectorInit => vec![index + 1],
                Op::Vector(call) => {
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Hashtable(action) => {
                    if let Some(result) = action.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::StringLiteral(_) => {
                    out.stack
                        .push(VerificationValue::Reference(ClassId::String));
                    vec![index + 1]
                }
                Op::StringInit(_) => {
                    if !self.constructor
                        || self.owner != ClassId::String
                        || !out.constructor_super_initialized
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::StringBufferInit(constructor) => {
                    if !self.constructor
                        || self.owner != ClassId::StringBuffer
                        || self.name != b"<init>"
                        || self.descriptor != constructor.descriptor()
                        || !out.constructor_super_initialized
                        || !out.stack.is_empty()
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ByteIoInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::ByteArrayOutputStream
                        || !out.constructor_super_initialized
                        || !matches!(kind, IoMethod::Constructor | IoMethod::SizedConstructor)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ByteInputInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::ByteArrayInputStream
                        || !out.constructor_super_initialized
                        || self.parameters != kind.parameters()
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ThreadInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::Thread
                        || !out.constructor_super_initialized
                        || java_thread::ThreadConstructor::resolve(&self.name, &self.descriptor)
                            != Some(kind)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::CommandInit(_) => {
                    if !self.constructor
                        || self.owner != ClassId::Command
                        || !out.constructor_super_initialized
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::GameCanvasInit => {
                    if !self.constructor
                        || self.owner != ClassId::GameCanvas
                        || self.name != b"<init>"
                        || self.descriptor != b"(Z)V"
                        || !out.constructor_super_initialized
                        || !out.stack.is_empty()
                        || out.locals.get(1).copied().flatten() != Some(VerificationValue::Int)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::GameCanvas(call) => {
                    let (name, descriptor) = call.signature();
                    let result = call.result();
                    if self.owner != ClassId::GameCanvas
                        || self.constructor
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.parameters.as_slice() != call.parameters()
                        || self.return_type
                            != match result {
                                None => ReturnType::Void,
                                Some(ValueType::Int) => ReturnType::Int,
                                Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                                Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                                    unreachable!("GameCanvas result")
                                }
                            }
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::GameCanvas),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = result {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::LayerSprite(call) => {
                    layer_sprite::verify_op(call, self, &mut out, instruction.pc, environment)?;
                    vec![index + 1]
                }
                Op::LayerSpriteInit(init) => {
                    layer_sprite::verify_init(init, self, &mut out, instruction.pc, environment)?;
                    vec![index + 1]
                }
                Op::Form(call) => {
                    let (name, descriptor) = call.signature();
                    let parameters = call.parameters(environment).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                    })?;
                    let result = call.result();
                    let return_type = match result {
                        None => ReturnType::Void,
                        Some(ValueType::Int) => ReturnType::Int,
                        Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                        _ => unreachable!("Form result"),
                    };
                    if !call.belongs_to(self.owner)
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.parameters != parameters
                        || self.return_type != return_type
                        || self.constructor != call.is_constructor()
                        || self.constructor && !out.constructor_super_initialized
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in parameters.iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(self.owner),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = result {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::ByteIo(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(call.owner()),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::HttpCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(receiver_class) = call.receiver_class() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(receiver_class),
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::DataInputDecode(kind) => {
                    let (input, output) = kind.types();
                    if self.owner != ClassId::DataInputStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            input,
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(output));
                    vec![index + 1]
                }
                Op::DataOutputEncode(kind) => {
                    let (input, output) = kind.types();
                    if self.owner != ClassId::DataOutputStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            input,
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(output));
                    vec![index + 1]
                }
                Op::PrintEncode(kind) => {
                    if self.owner != ClassId::PrintStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            kind.input(),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack
                        .push(VerificationValue::Reference(ClassId::ByteArray));
                    vec![index + 1]
                }
                Op::ThrowableTraceLength => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Throwable),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::ThrowableTraceFrame => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::Throwable),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack
                        .push(VerificationValue::Reference(ClassId::String));
                    vec![index + 1]
                }
                Op::JavaThread(call) => {
                    let (name, descriptor) = call.signature();
                    if self.owner != ClassId::Thread
                        || self.constructor
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.is_static != call.is_static()
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::Thread),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::StringCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::String),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::StringBuffer(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(call.owner()),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Random(primitive) => {
                    let argument = match primitive {
                        random::Primitive::Next => ValueType::Int,
                        random::Primitive::SetSeed => ValueType::Long,
                    };
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        argument,
                        environment,
                    ) || !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Random),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if primitive == random::Primitive::Next {
                        out.stack.push(VerificationValue::Int);
                    }
                    vec![index + 1]
                }
                Op::RandomBoundCheck => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::DoubleText(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::FloatText(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::ScalarBits(call) => {
                    if pop_type(&mut out.stack, instruction.pc)?
                        != verification_value_type(call.parameter())
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::BoxedIntegral(call) => {
                    for argument in call.arguments().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *argument,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::Math(call) => {
                    let kind = verification_value_type(call.value_type());
                    for _ in 0..call.arity() {
                        if pop_type(&mut out.stack, instruction.pc)? != kind {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(kind);
                    vec![index + 1]
                }
                Op::CommandCall(call) => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Command),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::Media(call) => {
                    if !media::generated(self) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in call.operands_in(environment).into_iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(result) = call.result(environment) {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::TimerCall(call) => {
                    for parameter in call
                        .parameters_in(environment)
                        .into_iter()
                        .rev()
                        .chain([ValueType::Reference(call.owner())])
                    {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    match call.result() {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Void => {}
                        _ => unreachable!("timer result type"),
                    }
                    vec![index + 1]
                }
                Op::TimerPoll => {
                    out.stack
                        .push(VerificationValue::Reference(ClassId::TimerTask));
                    vec![index + 1]
                }
                Op::TimerFinish => vec![index + 1],
                Op::ClassCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        let parameter = match call {
                            ClassCall::GetClass(symbolic_owner) => {
                                ValueType::Reference(symbolic_owner)
                            }
                            _ => *parameter,
                        };
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::RmsCall(call) => {
                    for parameter in call.parameters_in(environment).into_iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::RecordStore),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result(environment) {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::RmsEnumeration(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            call.receiver(),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Lcdui(call) => {
                    for parameter in call.parameters_in(environment).iter().rev() {
                        let value = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static() {
                        let receiver = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(receiver, ValueType::Reference(call.owner()), environment)
                        {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(result) = call.result_in(environment) {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::ArrayCopy => {
                    for expected in [
                        ValueType::Int,
                        ValueType::Int,
                        ValueType::Reference(ClassId::Object),
                        ValueType::Int,
                        ValueType::Reference(ClassId::Object),
                    ] {
                        let actual = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(actual, expected, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    vec![index + 1]
                }
                Op::ArrayLength => {
                    let reference = pop_type(&mut out.stack, instruction.pc)?;
                    if reference != VerificationValue::Null
                        && !matches!(reference, VerificationValue::Reference(class) if is_array_class(class))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::ArrayLoad(kind) | Op::ArrayStore(kind) => {
                    if matches!(instruction.op, Op::ArrayStore(_)) {
                        let value = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(value, kind.stack_type(), environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let reference = pop_type(&mut out.stack, instruction.pc)?;
                    let loaded = match reference {
                        VerificationValue::Null if kind == ArrayKind::Reference => {
                            VerificationValue::Null
                        }
                        VerificationValue::Null => verification_value_type(kind.stack_type()),
                        VerificationValue::Reference(array) if kind == ArrayKind::Reference => {
                            environment
                                .reference_component(array)
                                .map(VerificationValue::Reference)
                                .ok_or_else(|| {
                                    error(instruction.pc, PrepareErrorKind::TypeMismatch)
                                })?
                        }
                        VerificationValue::Reference(array)
                            if array == kind.class()
                                || (kind == ArrayKind::Byte && array == ClassId::BooleanArray) =>
                        {
                            verification_value_type(kind.stack_type())
                        }
                        _ => return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch)),
                    };
                    if matches!(instruction.op, Op::ArrayLoad(_)) {
                        out.stack.push(loaded);
                    }
                    vec![index + 1]
                }
                Op::Add
                | Op::Subtract
                | Op::Multiply
                | Op::Divide
                | Op::Remainder
                | Op::And
                | Op::Or
                | Op::Xor
                | Op::ShiftLeft
                | Op::ShiftRight
                | Op::UnsignedShiftRight => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::AddLong
                | Op::SubtractLong
                | Op::MultiplyLong
                | Op::DivideLong
                | Op::RemainderLong
                | Op::AndLong
                | Op::OrLong
                | Op::XorLong => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                    let distance = pop_type(&mut out.stack, instruction.pc)?;
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if value != VerificationValue::Long || distance != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::NegateLong => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::IntToLong => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::LongToInt => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CompareLong => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CompareBranch(_, target) => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(
                        &out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                    vec![target, index + 1]
                }
                Op::ZeroBranch(_, target) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if value != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(
                        &out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                    vec![target, index + 1]
                }
                Op::ReferenceCompareBranch(_, target) => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_initialized_reference(lhs) || !is_initialized_reference(rhs) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(
                        &out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                    vec![target, index + 1]
                }
                Op::NullBranch(_, target) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_initialized_reference(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(
                        &out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                    vec![target, index + 1]
                }
                Op::Goto(target) => {
                    check_uninitialized_back_edge(
                        &out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                    vec![target]
                }
                Op::Switch(id) => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let table = self
                        .switches
                        .get(id)
                        .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidSwitch))?;
                    for target in table.targets() {
                        check_uninitialized_back_edge(
                            &out,
                            instructions,
                            index,
                            target,
                            instruction.pc,
                        )?;
                    }
                    table.targets().collect()
                }
                Op::AddFloat
                | Op::SubtractFloat
                | Op::MultiplyFloat
                | Op::DivideFloat
                | Op::RemainderFloat
                | Op::CompareFloat { .. } => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Float || rhs != VerificationValue::Float {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let result = if matches!(instruction.op, Op::CompareFloat { .. }) {
                        VerificationValue::Int
                    } else {
                        VerificationValue::Float
                    };
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::AddDouble
                | Op::SubtractDouble
                | Op::MultiplyDouble
                | Op::DivideDouble
                | Op::RemainderDouble
                | Op::CompareDouble { .. } => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Double || rhs != VerificationValue::Double {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let result = if matches!(instruction.op, Op::CompareDouble { .. }) {
                        VerificationValue::Int
                    } else {
                        VerificationValue::Double
                    };
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::NegateFloat
                | Op::IntToFloat
                | Op::LongToFloat
                | Op::FloatToInt
                | Op::FloatToLong
                | Op::NegateDouble
                | Op::IntToDouble
                | Op::LongToDouble
                | Op::FloatToDouble
                | Op::DoubleToInt
                | Op::DoubleToLong
                | Op::DoubleToFloat => {
                    let (input, result) = match instruction.op {
                        Op::IntToFloat => (VerificationValue::Int, VerificationValue::Float),
                        Op::LongToFloat => (VerificationValue::Long, VerificationValue::Float),
                        Op::FloatToInt => (VerificationValue::Float, VerificationValue::Int),
                        Op::FloatToLong => (VerificationValue::Float, VerificationValue::Long),
                        Op::IntToDouble => (VerificationValue::Int, VerificationValue::Double),
                        Op::LongToDouble => (VerificationValue::Long, VerificationValue::Double),
                        Op::FloatToDouble => (VerificationValue::Float, VerificationValue::Double),
                        Op::DoubleToInt => (VerificationValue::Double, VerificationValue::Int),
                        Op::DoubleToLong => (VerificationValue::Double, VerificationValue::Long),
                        Op::DoubleToFloat => (VerificationValue::Double, VerificationValue::Float),
                        Op::NegateDouble => (VerificationValue::Double, VerificationValue::Double),
                        _ => (VerificationValue::Float, VerificationValue::Float),
                    };
                    if pop_type(&mut out.stack, instruction.pc)? != input {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::GetStatic(field_id) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if !field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    out.stack.push(verification_value_type(field.value_type));
                    vec![index + 1]
                }
                Op::PutStatic(field_id) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if !field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, field.value_type, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::GetField(field_id, symbolic_owner) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !matches!(receiver, VerificationValue::Null)
                        && !matches!(receiver, VerificationValue::Reference(class)
                            if environment.is_assignable(class, symbolic_owner) && protected_field_receiver(environment, field, self.owner, class))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(field.value_type));
                    vec![index + 1]
                }
                Op::PutField(field_id, symbolic_owner) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, field.value_type, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    let valid_receiver = match receiver {
                        VerificationValue::Null => true,
                        VerificationValue::Reference(class) => {
                            environment.is_assignable(class, symbolic_owner)
                                && protected_field_receiver(environment, field, self.owner, class)
                        }
                        VerificationValue::UninitializedThis(class) => {
                            self.constructor
                                && class == self.owner
                                && field.owner == self.owner
                                && environment.is_assignable(class, symbolic_owner)
                        }
                        _ => false,
                    };
                    if !valid_receiver {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::MonitorEnter | Op::MonitorExit => {
                    if !matches!(
                        pop_type(&mut out.stack, instruction.pc)?,
                        VerificationValue::Reference(_) | VerificationValue::Null
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::ObjectMonitor(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !matches!(
                        pop_type(&mut out.stack, instruction.pc)?,
                        VerificationValue::Reference(_) | VerificationValue::Null
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::AllocateObject(class) => {
                    out.stack.push(VerificationValue::Uninitialized {
                        site: instruction.pc,
                        class,
                    });
                    vec![index + 1]
                }
                Op::Pop
                | Op::Pop2
                | Op::Duplicate
                | Op::Duplicate2
                | Op::DuplicateUnder { .. }
                | Op::Swap => {
                    apply_stack_operation(instruction.op, &mut out.stack, |value| value.is_wide())
                        .map_err(|kind| error(instruction.pc, kind))?;
                    vec![index + 1]
                }
                Op::MidletNotify(_, owner) => {
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(receiver, ValueType::Reference(owner), environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::MidletAppProperty(owner) => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::String),
                        environment,
                    ) || !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(owner),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(ValueType::Reference(
                        ClassId::String,
                    )));
                    vec![index + 1]
                }
                Op::SetBacklight(_) => {
                    for _ in 0..2 {
                        if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    vec![index + 1]
                }
                Op::MidletPlatformRequest(owner) => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::String),
                        environment,
                    ) || !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(owner),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::SessionCall(service) => {
                    for _ in 0..service.argument_count() {
                        if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CurrentTimeMillis => {
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::SystemGc => vec![index + 1],
                Op::NativeCall(id) => {
                    if let Some(result) = id.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::SystemCall(call) => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        call.argument(),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Call(target) => {
                    let callee = &methods[target];
                    if !callee.is_static && !callee.constructor {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let parameter_count = callee.parameters.len();
                    let receiver_count = usize::from(callee.constructor);
                    let needed = parameter_count + receiver_count;
                    if out.stack.len() < needed {
                        return Err(error(instruction.pc, PrepareErrorKind::StackUnderflow));
                    }
                    let argument_start = out.stack.len() - parameter_count;
                    for (value, parameter) in
                        out.stack[argument_start..].iter().zip(&callee.parameters)
                    {
                        if !assignable_to(*value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    let base = out.stack.len() - needed;
                    let initialized = if callee.constructor {
                        let receiver = out.stack[base];
                        if is_protected_method(callee.access_flags)
                            && !same_runtime_package(environment, callee.owner, self.owner)
                            && !matches!(receiver, VerificationValue::UninitializedThis(_))
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "protected constructor requires superclass initialization",
                                ),
                            ));
                        }
                        let initialized_class = match receiver {
                            VerificationValue::Uninitialized { site, class }
                                if class == callee.owner =>
                            {
                                let token = VerificationValue::Uninitialized { site, class };
                                Some((token, VerificationValue::Reference(class)))
                            }
                            VerificationValue::UninitializedThis(class)
                                if self.constructor
                                    && class == self.owner
                                    && environment
                                        .is_constructor_delegation(class, callee.owner) =>
                            {
                                Some((
                                    VerificationValue::UninitializedThis(class),
                                    VerificationValue::Reference(class),
                                ))
                            }
                            _ => None,
                        };
                        Some(initialized_class.ok_or_else(|| {
                            diagnostics::record_prepare_detail(format!(
                                "invalid constructor receiver {receiver:?} for callee {:?}",
                                callee.owner
                            ));
                            error(instruction.pc, PrepareErrorKind::InvalidConstructor)
                        })?)
                    } else {
                        None
                    };
                    if self.constructor
                        && out.stack.get(base).is_some_and(|receiver| {
                            matches!(receiver, VerificationValue::UninitializedThis(class)
                                if *class == self.owner
                                    && environment.is_constructor_delegation(*class, callee.owner))
                        })
                    {
                        out.constructor_super_initialized = true;
                    }
                    out.stack.truncate(base);
                    if let Some((old, new)) = initialized {
                        for value in &mut out.stack {
                            if *value == old {
                                *value = new;
                            }
                        }
                        for value in out.locals.iter_mut().flatten() {
                            if *value == old {
                                *value = new;
                            }
                        }
                    }
                    match callee.return_type {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Float => out.stack.push(VerificationValue::Float),
                        ReturnType::Double => out.stack.push(VerificationValue::Double),
                        ReturnType::Reference(class) => {
                            out.stack.push(VerificationValue::Reference(class))
                        }
                        ReturnType::Void => {}
                    }
                    vec![index + 1]
                }
                Op::CallInstance(site_id) => {
                    let call_site = call_sites.get(site_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                    })?;
                    let needed = call_site.parameters.len() + 1;
                    let base =
                        out.stack.len().checked_sub(needed).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::StackUnderflow)
                        })?;
                    let receiver = out.stack[base];
                    if !is_initialized_reference(receiver)
                        || !assignable_to(
                            receiver,
                            ValueType::Reference(call_site.owner),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    for (value, parameter) in
                        out.stack[base + 1..].iter().zip(&call_site.parameters)
                    {
                        if !assignable_to(*value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.truncate(base);
                    match call_site.return_type {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Float => out.stack.push(VerificationValue::Float),
                        ReturnType::Double => out.stack.push(VerificationValue::Double),
                        ReturnType::Reference(class) => {
                            out.stack.push(VerificationValue::Reference(class))
                        }
                        ReturnType::Void => {}
                    }
                    vec![index + 1]
                }
                Op::ReturnInt | Op::ReturnFloat | Op::ReturnLong | Op::ReturnDouble => {
                    let (return_type, expected) = match instruction.op {
                        Op::ReturnFloat => (ReturnType::Float, VerificationValue::Float),
                        Op::ReturnLong => (ReturnType::Long, VerificationValue::Long),
                        Op::ReturnDouble => (ReturnType::Double, VerificationValue::Double),
                        _ => (ReturnType::Int, VerificationValue::Int),
                    };
                    if self.return_type != return_type || out.stack.is_empty() {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    if out.stack.pop() != Some(expected) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.clear();
                    Vec::new()
                }
                Op::ReturnReference => {
                    if !matches!(self.return_type, ReturnType::Reference(_)) || out.stack.is_empty()
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    let ReturnType::Reference(class) = self.return_type else {
                        unreachable!();
                    };
                    let value = out.stack.pop().expect("non-empty return stack");
                    if !assignable_to(value, ValueType::Reference(class), environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.clear();
                    Vec::new()
                }
                Op::ReturnVoid => {
                    if self.return_type != ReturnType::Void {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    if self.constructor && !out.constructor_super_initialized {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    out.stack.clear();
                    Vec::new()
                }
                Op::Throw => {
                    let thrown = pop_type(&mut out.stack, instruction.pc)?;
                    if !matches!(thrown, VerificationValue::Null)
                        && !matches!(
                            thrown,
                            VerificationValue::Reference(class)
                                if environment.is_throwable(class)
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    Vec::new()
                }
                Op::Invoke(_)
                | Op::InvokeSpecial(_)
                | Op::InvokeVirtual(_)
                | Op::InvokeInterface { .. } => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                Op::WideConstant(_) | Op::LoadConstant(_) => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidConstantReference,
                    ));
                }
                Op::New(_)
                | Op::NewReferenceArrayConstant(_)
                | Op::NewMultiArrayConstant { .. }
                | Op::CheckCastConstant(_)
                | Op::InstanceOfConstant(_) => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidClassReference,
                    ));
                }
            };
            if verification_stack_words(&out.stack) > self.max_stack {
                return Err(error(instruction.pc, PrepareErrorKind::StackOverflow));
            }
            let covered_handlers: Vec<(usize, ClassId)> = self
                .exception_handlers
                .iter()
                .filter(|handler| {
                    instruction.pc >= handler.start_pc && instruction.pc < handler.end_pc
                })
                .map(|handler| {
                    (
                        handler.handler_index,
                        handler.catch_class.unwrap_or(ClassId::Throwable),
                    )
                })
                .collect();
            // Freeze the handler's instruction-entry locals before successor
            // merges can update this slot through a back edge or self-handler.
            // Per JVMS §4.10.2.4: if an exception-covered constructor call promotes
            // an uninitialized local alias, clear that slot to top (None) on handler
            // entry so handlers that read it are rejected while valid try/catch
            // blocks that never touch the slot succeed.
            let exception_state = covered_handlers.first().map(|(_, catch_class)| {
                let mut state = states[index].as_ref().expect("queued state").clone();
                if matches!(instruction.op, Op::Call(_)) {
                    for (slot, after) in state.locals.iter_mut().zip(&out.locals) {
                        if slot.is_some_and(is_uninitialized) && *slot != *after {
                            *slot = None;
                        }
                    }
                }
                state.stack.clear();
                state.stack.push(VerificationValue::Reference(*catch_class));
                state
            });
            for successor in successors {
                if successor >= instructions.len() {
                    return Err(error(instruction.pc, PrepareErrorKind::MissingReturn));
                }
                merge_successor_state(
                    instructions,
                    &mut states,
                    &mut pending,
                    successor,
                    &out,
                    environment,
                )?;
            }
            for (successor, catch_class) in covered_handlers {
                let mut handler_state = exception_state
                    .as_ref()
                    .expect("handler entry state")
                    .clone();
                handler_state.stack[0] = VerificationValue::Reference(catch_class);
                if successor <= index {
                    if let Some(target_pc) = instructions.get(successor).map(|inst| inst.pc) {
                        for slot in &mut handler_state.locals {
                            if matches!(
                                *slot,
                                Some(VerificationValue::Uninitialized { site, .. }) if site >= target_pc
                            ) {
                                *slot = None;
                            }
                        }
                    }
                }
                check_uninitialized_back_edge(
                    &handler_state,
                    instructions,
                    index,
                    successor,
                    instruction.pc,
                )?;
                merge_successor_state(
                    instructions,
                    &mut states,
                    &mut pending,
                    successor,
                    &handler_state,
                    environment,
                )?;
            }
        }
        for (index, state) in states.iter().enumerate() {
            if state.is_none() {
                let kind = if index > 0 && is_return(instructions[index - 1].op) {
                    PrepareErrorKind::InstructionsAfterReturn
                } else {
                    PrepareErrorKind::UnreachableInstruction
                };
                return Err(error(instructions[index].pc, kind));
            }
        }
        let mut requested = Vec::new();
        requested
            .try_reserve_exact(requested_positions.len())
            .map_err(|_| error(self.code_len, PrepareErrorKind::AllocationFailed))?;
        for &position in requested_positions {
            let state = states
                .get(position)
                .and_then(Option::as_ref)
                .ok_or_else(|| error(self.code_len, PrepareErrorKind::UnreachableInstruction))?;
            requested.push(state.clone());
        }
        Ok(requested)
    }
}

pub(super) fn merge_successor_state(
    instructions: &[Instruction],
    states: &mut [Option<FrameShape>],
    pending: &mut VecDeque<usize>,
    successor: usize,
    incoming: &FrameShape,
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    let pc = instructions[successor].pc;
    match &mut states[successor] {
        None => {
            states[successor] = Some(incoming.clone());
            pending.push_back(successor);
        }
        Some(existing) => {
            if existing.stack.len() != incoming.stack.len() {
                return Err(error(pc, PrepareErrorKind::InconsistentStackJoin));
            }
            let mut changed = false;
            for (current, incoming) in existing.stack.iter_mut().zip(&incoming.stack) {
                let merged = merge_reference(*current, *incoming, environment)
                    .ok_or_else(|| error(pc, PrepareErrorKind::TypeMismatch))?;
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            for (current, incoming) in existing.locals.iter_mut().zip(&incoming.locals) {
                let merged = match (*current, *incoming) {
                    (Some(left), Some(right)) => merge_reference(left, right, environment),
                    _ => None,
                };
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            // Joining different wide types can erase the heads of both pairs.
            for slot in 1..existing.locals.len() {
                if existing.locals[slot] == Some(VerificationValue::WideTail)
                    && !existing.locals[slot - 1].is_some_and(VerificationValue::is_wide)
                {
                    existing.locals[slot] = None;
                    changed = true;
                }
            }
            let super_initialized =
                existing.constructor_super_initialized && incoming.constructor_super_initialized;
            if existing.constructor_super_initialized != super_initialized {
                existing.constructor_super_initialized = super_initialized;
                changed = true;
            }
            if changed {
                pending.push_back(successor);
            }
        }
    }
    Ok(())
}

pub(super) fn pop_type(
    stack: &mut Vec<VerificationValue>,
    pc: usize,
) -> Result<VerificationValue, PrepareError> {
    stack
        .pop()
        .ok_or_else(|| error(pc, PrepareErrorKind::StackUnderflow))
}

pub(super) fn invalidate_verifier_local_word(
    locals: &mut [Option<VerificationValue>],
    index: usize,
) {
    if index > 0 && locals[index - 1].is_some_and(VerificationValue::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(VerificationValue::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

pub(super) fn store_verifier_local(
    locals: &mut [Option<VerificationValue>],
    index: usize,
    value: VerificationValue,
    width: usize,
) {
    invalidate_verifier_local_word(locals, index);
    if width == 2 {
        invalidate_verifier_local_word(locals, index + 1);
        locals[index] = Some(value);
        locals[index + 1] = Some(VerificationValue::WideTail);
    } else {
        locals[index] = Some(value);
    }
}

pub(super) fn is_reference_value(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_)
            | VerificationValue::Null
            | VerificationValue::Uninitialized { .. }
            | VerificationValue::UninitializedThis(_)
    )
}

pub(super) fn is_initialized_reference(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_) | VerificationValue::Null
    )
}

pub(super) fn is_uninitialized(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)
    )
}

pub(super) fn assignable_to(
    value: VerificationValue,
    target: ValueType,
    environment: &ClassEnvironment,
) -> bool {
    match (value, target) {
        (VerificationValue::Int, ValueType::Int) => true,
        (VerificationValue::Long, ValueType::Long) => true,
        (VerificationValue::Float, ValueType::Float) => true,
        (VerificationValue::Double, ValueType::Double) => true,
        (VerificationValue::Null, ValueType::Reference(_)) => true,
        (VerificationValue::Reference(source), ValueType::Reference(target)) => {
            environment.is_assignable(source, target)
                || environment
                    .class(target)
                    .is_some_and(|class| class.is_interface)
        }
        _ => false,
    }
}

pub(super) fn verification_value_type(value_type: ValueType) -> VerificationValue {
    match value_type {
        ValueType::Int => VerificationValue::Int,
        ValueType::Long => VerificationValue::Long,
        ValueType::Float => VerificationValue::Float,
        ValueType::Double => VerificationValue::Double,
        ValueType::Reference(class) => VerificationValue::Reference(class),
    }
}

pub(super) fn merge_reference(
    left: VerificationValue,
    right: VerificationValue,
    environment: &ClassEnvironment,
) -> Option<VerificationValue> {
    if left == right {
        return Some(left);
    }
    match (left, right) {
        (VerificationValue::Null, VerificationValue::Reference(class))
        | (VerificationValue::Reference(class), VerificationValue::Null) => {
            Some(VerificationValue::Reference(class))
        }
        (VerificationValue::Reference(left), VerificationValue::Reference(right)) => Some(
            VerificationValue::Reference(environment.common_superclass(left, right)),
        ),
        _ => None,
    }
}

pub(super) fn superclass(class: ClassId) -> Option<ClassId> {
    match class {
        ClassId::Object
        | ClassId::Runnable
        | ClassId::Enumeration
        | ClassId::Connection
        | ClassId::InputConnection
        | ClassId::OutputConnection
        | ClassId::StreamConnection
        | ClassId::ContentConnection
        | ClassId::HttpConnection
        | ClassId::DataInput
        | ClassId::DataOutput
        | ClassId::Player
        | ClassId::PlayerListener
        | ClassId::Controllable
        | ClassId::MediaControl
        | ClassId::VolumeControl
        | ClassId::RecordEnumeration
        | ClassId::RecordFilter
        | ClassId::RecordComparator => None,
        ClassId::Throwable
        | ClassId::Midlet
        | ClassId::IntArray
        | ClassId::ByteArray
        | ClassId::BooleanArray
        | ClassId::CharArray
        | ClassId::ShortArray
        | ClassId::LongArray
        | ClassId::FloatArray
        | ClassId::DoubleArray
        | ClassId::ObjectArray
        | ClassId::TypedArray(_)
        | ClassId::String
        | ClassId::StringBuffer
        | ClassId::HttpConnectionImpl
        | ClassId::Connector
        | ClassId::Random
        | ClassId::BoxedByte
        | ClassId::BoxedLong
        | ClassId::BoxedInteger
        | ClassId::Class
        | ClassId::Math
        | ClassId::System
        | ClassId::Timer
        | ClassId::TimerTask
        | ClassId::MediaManager
        | ClassId::PcmPlayer
        | ClassId::Image
        | ClassId::Graphics
        | ClassId::Font
        | ClassId::Thread
        | ClassId::Display
        | ClassId::Displayable
        | ClassId::RecordEnumerationImpl
        | ClassId::User(_) => Some(ClassId::Object),
        ClassId::Canvas => Some(ClassId::Displayable),
        ClassId::GameCanvas => Some(ClassId::Canvas),
        ClassId::Layer => Some(ClassId::Object),
        ClassId::Sprite => Some(ClassId::Layer),
        ClassId::Screen => Some(ClassId::Displayable),
        ClassId::Form | ClassId::List => Some(ClassId::Screen),
        ClassId::Item => Some(ClassId::Object),
        ClassId::StringItem | ClassId::TextField | ClassId::ChoiceGroup => Some(ClassId::Item),
        ClassId::Alert => Some(ClassId::Screen),
        ClassId::AlertType | ClassId::Choice | ClassId::ItemStateListener => Some(ClassId::Object),
        ClassId::Command | ClassId::CommandListener | ClassId::RecordStore => Some(ClassId::Object),
        ClassId::OutputStream => Some(ClassId::Object),
        ClassId::ByteArrayOutputStream => Some(ClassId::OutputStream),
        ClassId::InputStream | ClassId::Reader | ClassId::Writer => Some(ClassId::Object),
        ClassId::HttpInputStream => Some(ClassId::InputStream),
        ClassId::InputStreamReader => Some(ClassId::Reader),
        ClassId::Vector | ClassId::VectorEnumeration | ClassId::Reference => Some(ClassId::Object),
        ClassId::Stack => Some(ClassId::Vector),
        ClassId::Hashtable => Some(ClassId::Object),
        ClassId::WeakReference => Some(ClassId::Reference),
        ClassId::ByteArrayInputStream | ClassId::PackageInputStream => Some(ClassId::InputStream),
        ClassId::DataInputStream => Some(ClassId::InputStream),
        ClassId::DataOutputStream => Some(ClassId::OutputStream),
        ClassId::PrintStream => Some(ClassId::OutputStream),
        ClassId::RecordStoreException => Some(ClassId::Exception),
        ClassId::RecordStoreNotFoundException
        | ClassId::RecordStoreNotOpenException
        | ClassId::RecordStoreFullException
        | ClassId::InvalidRecordIdException => Some(ClassId::RecordStoreException),
        ClassId::ArrayIndexOutOfBoundsException | ClassId::StringIndexOutOfBoundsException => {
            Some(ClassId::IndexOutOfBoundsException)
        }
        ClassId::NumberFormatException => Some(ClassId::IllegalArgumentException),
        ClassId::IllegalThreadStateException => Some(ClassId::IllegalArgumentException),
        ClassId::Exception => Some(ClassId::Throwable),
        ClassId::Error => Some(ClassId::Throwable),
        ClassId::NoClassDefFoundError => Some(ClassId::Error),
        ClassId::IoException | ClassId::MediaException => Some(ClassId::Exception),
        ClassId::ConnectionNotFoundException => Some(ClassId::IoException),
        ClassId::EofException | ClassId::UtfDataFormatException => Some(ClassId::IoException),
        ClassId::InterruptedException
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException => Some(ClassId::Exception),
        ClassId::RuntimeException | ClassId::MidletStateChangeException => Some(ClassId::Exception),
        ClassId::SecurityException => Some(ClassId::RuntimeException),
        ClassId::NullPointerException
        | ClassId::IllegalMonitorStateException
        | ClassId::IndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::IllegalArgumentException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::NoSuchElementException
        | ClassId::EmptyStackException
        | ClassId::ClassCastException => Some(ClassId::RuntimeException),
    }
}

pub(super) fn is_assignable(actual: ClassId, expected: ClassId) -> bool {
    let mut current = Some(actual);
    while let Some(class) = current {
        if class == expected {
            return true;
        }
        current = superclass(class);
    }
    false
}

pub(super) fn is_throwable_class(class: ClassId) -> bool {
    is_assignable(class, ClassId::Throwable)
}

pub(super) fn class_id_for_name(name: &[u8], guest_name: &[u8]) -> Option<ClassId> {
    match name {
        b"java/lang/Object" => Some(ClassId::Object),
        math::CLASS_NAME => Some(ClassId::Math),
        b"java/lang/Runnable" => Some(ClassId::Runnable),
        b"java/lang/String" => Some(ClassId::String),
        b"java/lang/StringBuffer" => Some(ClassId::StringBuffer),
        b"java/io/InputStreamReader" => Some(ClassId::InputStreamReader),
        b"java/io/Writer" => Some(ClassId::Writer),
        b"javax/microedition/io/Connection" => Some(ClassId::Connection),
        b"javax/microedition/io/InputConnection" => Some(ClassId::InputConnection),
        b"javax/microedition/io/OutputConnection" => Some(ClassId::OutputConnection),
        b"javax/microedition/io/StreamConnection" => Some(ClassId::StreamConnection),
        b"javax/microedition/io/ContentConnection" => Some(ClassId::ContentConnection),
        b"javax/microedition/io/HttpConnection" => Some(ClassId::HttpConnection),
        b"javax/microedition/io/Connector" => Some(ClassId::Connector),
        b"javax/microedition/io/ConnectionNotFoundException" => {
            Some(ClassId::ConnectionNotFoundException)
        }
        b"java/lang/SecurityException" => Some(ClassId::SecurityException),
        b"java/util/Random" => Some(ClassId::Random),
        b"java/lang/Throwable" => Some(ClassId::Throwable),
        b"java/lang/Exception" => Some(ClassId::Exception),
        b"java/lang/RuntimeException" => Some(ClassId::RuntimeException),
        b"java/lang/Error" => Some(ClassId::Error),
        b"java/lang/NoClassDefFoundError" => Some(ClassId::NoClassDefFoundError),
        b"java/lang/NullPointerException" => Some(ClassId::NullPointerException),
        b"java/lang/IllegalMonitorStateException" => Some(ClassId::IllegalMonitorStateException),
        b"java/lang/IllegalThreadStateException" => Some(ClassId::IllegalThreadStateException),
        b"java/lang/InterruptedException" => Some(ClassId::InterruptedException),
        b"java/lang/Thread" => Some(ClassId::Thread),
        b"[I" => Some(ClassId::IntArray),
        b"[B" => Some(ClassId::ByteArray),
        b"[Z" => Some(ClassId::BooleanArray),
        b"[C" => Some(ClassId::CharArray),
        b"[S" => Some(ClassId::ShortArray),
        b"[J" => Some(ClassId::LongArray),
        b"[F" => Some(ClassId::FloatArray),
        b"[D" => Some(ClassId::DoubleArray),
        b"[Ljava/lang/Object;" => Some(ClassId::ObjectArray),
        b"java/lang/IndexOutOfBoundsException" => Some(ClassId::IndexOutOfBoundsException),
        b"java/lang/ArrayIndexOutOfBoundsException" => {
            Some(ClassId::ArrayIndexOutOfBoundsException)
        }
        b"java/lang/NegativeArraySizeException" => Some(ClassId::NegativeArraySizeException),
        b"java/lang/ArrayStoreException" => Some(ClassId::ArrayStoreException),
        b"javax/microedition/lcdui/Image" => Some(ClassId::Image),
        b"javax/microedition/lcdui/Graphics" => Some(ClassId::Graphics),
        b"javax/microedition/lcdui/Font" => Some(ClassId::Font),
        layer_sprite::LAYER_NAME => Some(ClassId::Layer),
        layer_sprite::SPRITE_NAME => Some(ClassId::Sprite),
        b"java/lang/StringIndexOutOfBoundsException" => {
            Some(ClassId::StringIndexOutOfBoundsException)
        }
        b"javax/microedition/lcdui/game/GameCanvas" => Some(ClassId::GameCanvas),
        b"javax/microedition/lcdui/Command" => Some(ClassId::Command),
        b"javax/microedition/lcdui/CommandListener" => Some(ClassId::CommandListener),
        b"javax/microedition/rms/RecordStore" => Some(ClassId::RecordStore),
        b"javax/microedition/rms/RecordEnumeration" => Some(ClassId::RecordEnumeration),
        b"javax/microedition/rms/RecordFilter" => Some(ClassId::RecordFilter),
        b"javax/microedition/rms/RecordComparator" => Some(ClassId::RecordComparator),
        b"javax/microedition/rms/RecordStoreException" => Some(ClassId::RecordStoreException),
        b"javax/microedition/rms/RecordStoreNotFoundException" => {
            Some(ClassId::RecordStoreNotFoundException)
        }
        b"javax/microedition/rms/RecordStoreNotOpenException" => {
            Some(ClassId::RecordStoreNotOpenException)
        }
        b"javax/microedition/rms/RecordStoreFullException" => {
            Some(ClassId::RecordStoreFullException)
        }
        b"javax/microedition/rms/InvalidRecordIDException" => {
            Some(ClassId::InvalidRecordIdException)
        }
        b"java/lang/IllegalArgumentException" => Some(ClassId::IllegalArgumentException),
        b"java/lang/IllegalStateException" => Some(ClassId::IllegalStateException),
        b"java/lang/ArithmeticException" => Some(ClassId::ArithmeticException),
        b"java/lang/ClassCastException" => Some(ClassId::ClassCastException),
        b"java/lang/NumberFormatException" => Some(ClassId::NumberFormatException),
        name if name == guest_name => Some(ClassId::User(0)),
        _ => None,
    }
}

pub(super) fn exception_constructor_id(class: ClassId, root_count: usize) -> Option<usize> {
    match class {
        ClassId::Object => Some(1),
        ClassId::Throwable => Some(2),
        ClassId::Exception => root_count.checked_add(2),
        ClassId::RuntimeException => root_count.checked_add(3),
        ClassId::NullPointerException => root_count.checked_add(4),
        ClassId::IllegalMonitorStateException => root_count.checked_add(5),
        ClassId::Midlet
        | ClassId::Runnable
        | ClassId::Enumeration
        | ClassId::Vector
        | ClassId::Stack
        | ClassId::VectorEnumeration
        | ClassId::Hashtable
        | ClassId::Reference
        | ClassId::WeakReference
        | ClassId::MidletStateChangeException
        | ClassId::IllegalThreadStateException
        | ClassId::InterruptedException
        | ClassId::Thread
        | ClassId::User(_)
        | ClassId::IntArray
        | ClassId::ByteArray
        | ClassId::BooleanArray
        | ClassId::CharArray
        | ClassId::ShortArray
        | ClassId::LongArray
        | ClassId::FloatArray
        | ClassId::DoubleArray
        | ClassId::ObjectArray
        | ClassId::TypedArray(_)
        | ClassId::String
        | ClassId::StringBuffer
        | ClassId::Random
        | ClassId::BoxedByte
        | ClassId::BoxedLong
        | ClassId::BoxedInteger
        | ClassId::IndexOutOfBoundsException
        | ClassId::ArrayIndexOutOfBoundsException
        | ClassId::StringIndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::Image
        | ClassId::Graphics
        | ClassId::Font
        | ClassId::IllegalArgumentException
        | ClassId::NumberFormatException
        | ClassId::NoSuchElementException
        | ClassId::EmptyStackException
        | ClassId::IoException
        | ClassId::EofException
        | ClassId::UtfDataFormatException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::ClassCastException
        | ClassId::Error
        | ClassId::NoClassDefFoundError
        | ClassId::Display
        | ClassId::Displayable
        | ClassId::Canvas
        | ClassId::GameCanvas
        | ClassId::Layer
        | ClassId::Sprite
        | ClassId::Screen
        | ClassId::Form
        | ClassId::Item
        | ClassId::StringItem
        | ClassId::TextField
        | ClassId::ChoiceGroup
        | ClassId::List
        | ClassId::Choice
        | ClassId::Alert
        | ClassId::AlertType
        | ClassId::ItemStateListener
        | ClassId::Command
        | ClassId::CommandListener
        | ClassId::OutputStream
        | ClassId::ByteArrayOutputStream
        | ClassId::InputStream
        | ClassId::ByteArrayInputStream
        | ClassId::PackageInputStream
        | ClassId::Reader
        | ClassId::InputStreamReader
        | ClassId::Writer
        | ClassId::DataInput
        | ClassId::DataInputStream
        | ClassId::DataOutput
        | ClassId::DataOutputStream
        | ClassId::PrintStream
        | ClassId::System
        | ClassId::Class
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException
        | ClassId::Math
        | ClassId::Timer
        | ClassId::TimerTask
        | ClassId::MediaManager
        | ClassId::Player
        | ClassId::PcmPlayer
        | ClassId::PlayerListener
        | ClassId::MediaException
        | ClassId::Controllable
        | ClassId::MediaControl
        | ClassId::VolumeControl
        | ClassId::RecordStore
        | ClassId::RecordStoreException
        | ClassId::RecordStoreNotFoundException
        | ClassId::RecordStoreNotOpenException
        | ClassId::RecordStoreFullException
        | ClassId::InvalidRecordIdException
        | ClassId::RecordEnumeration
        | ClassId::RecordEnumerationImpl
        | ClassId::RecordFilter
        | ClassId::RecordComparator => None,
        ClassId::HttpConnectionImpl
        | ClassId::Connector
        | ClassId::HttpInputStream
        | ClassId::SecurityException
        | ClassId::ConnectionNotFoundException
        | ClassId::Connection
        | ClassId::InputConnection
        | ClassId::OutputConnection
        | ClassId::StreamConnection
        | ClassId::ContentConnection
        | ClassId::HttpConnection => None,
    }
}

pub(super) fn register_bootstrap_constructors(
    environment: &mut ClassEnvironment,
    root_count: usize,
) {
    for class in [
        ClassId::Object,
        ClassId::Throwable,
        ClassId::Exception,
        ClassId::RuntimeException,
        ClassId::NullPointerException,
        ClassId::IllegalMonitorStateException,
    ] {
        let Some(program_method) = exception_constructor_id(class, root_count) else {
            continue;
        };
        environment
            .class_mut(class)
            .expect("bootstrap class exists")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(program_method),
            });
    }
}

pub(super) fn bootstrap_super_constructor(
    owner: ClassId,
    super_constructor: usize,
) -> MethodProgram {
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(super_constructor),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner,
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(super) fn ensure_runtime_exception_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    owner: ClassId,
    pc: usize,
) -> Result<usize, PrepareError> {
    if superclass(owner) != Some(ClassId::RuntimeException) {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    }
    let existing = queue.environment.class(owner).and_then(|class| {
        class
            .methods
            .iter()
            .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
    });
    if let Some(id) = existing.and_then(|index| {
        queue
            .environment
            .class(owner)
            .and_then(|class| class.methods[index].program_method)
    }) {
        return Ok(id);
    }
    let parent = queue
        .environment
        .declared_method(ClassId::RuntimeException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    if existing.is_none() {
        queue
            .environment
            .class_mut(owner)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    }
    let id = queue.methods.len();
    queue
        .methods
        .push(Some(bootstrap_super_constructor(owner, parent)));
    let class = queue
        .environment
        .class_mut(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    if let Some(index) = existing {
        class.methods[index].program_method = Some(id);
    } else {
        class.methods.push(MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            access_flags: 0x0001,
            program_method: Some(id),
        });
    }
    Ok(id)
}

pub(super) fn number_format_exception_constructor_target(
    environment: &mut ClassEnvironment,
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    const NAME: &[u8] = b"<init>";
    const DESCRIPTOR: &[u8] = b"()V";

    if let Some(target) = environment
        .declared_method(ClassId::NumberFormatException, NAME, DESCRIPTOR)
        .and_then(|method| method.program_method)
    {
        return Ok(target);
    }

    let runtime_constructor = methods
        .iter()
        .position(|method| {
            method.as_ref().is_some_and(|method| {
                method.owner == ClassId::RuntimeException
                    && method.constructor
                    && method.name == NAME
                    && method.descriptor == DESCRIPTOR
            })
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    environment
        .class_mut(ClassId::NumberFormatException)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    methods
        .try_reserve(2)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;

    let illegal_argument_constructor = methods.len();
    let number_format_constructor = illegal_argument_constructor + 1;
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalArgumentException,
        runtime_constructor,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NumberFormatException,
        illegal_argument_constructor,
    )));
    environment
        .class_mut(ClassId::NumberFormatException)
        .expect("NumberFormatException was checked above")
        .methods
        .push(MethodDeclaration {
            name: NAME.to_vec(),
            descriptor: DESCRIPTOR.to_vec(),
            access_flags: 0x0001,
            program_method: Some(number_format_constructor),
        });
    Ok(number_format_constructor)
}

pub(super) fn class_name(class: ClassId) -> Option<&'static str> {
    match class {
        ClassId::Object => Some("java.lang.Object"),
        ClassId::Runnable => Some("java.lang.Runnable"),
        ClassId::Enumeration => Some("java.util.Enumeration"),
        ClassId::NoSuchElementException => Some("java.util.NoSuchElementException"),
        ClassId::Vector => Some("java.util.Vector"),
        ClassId::VectorEnumeration => Some("org.kilox.internal.VectorEnumeration"),
        ClassId::Stack => Some("java.util.Stack"),
        ClassId::Hashtable => Some("java.util.Hashtable"),
        ClassId::EmptyStackException => Some("java.util.EmptyStackException"),
        ClassId::Reference => Some("java.lang.ref.Reference"),
        ClassId::WeakReference => Some("java.lang.ref.WeakReference"),
        ClassId::Connection => Some("javax.microedition.io.Connection"),
        ClassId::InputConnection => Some("javax.microedition.io.InputConnection"),
        ClassId::OutputConnection => Some("javax.microedition.io.OutputConnection"),
        ClassId::StreamConnection => Some("javax.microedition.io.StreamConnection"),
        ClassId::ContentConnection => Some("javax.microedition.io.ContentConnection"),
        ClassId::HttpConnection => Some("javax.microedition.io.HttpConnection"),
        ClassId::HttpConnectionImpl => Some("kilox.internal.HttpConnectionImpl"),
        ClassId::Connector => Some("javax.microedition.io.Connector"),
        ClassId::HttpInputStream => Some("kilox.internal.HttpInputStream"),
        ClassId::SecurityException => Some("java.lang.SecurityException"),
        ClassId::ConnectionNotFoundException => {
            Some("javax.microedition.io.ConnectionNotFoundException")
        }
        ClassId::Class => Some("java.lang.Class"),
        ClassId::ClassNotFoundException => Some("java.lang.ClassNotFoundException"),
        ClassId::Math => Some("java.lang.Math"),
        ClassId::InstantiationException => Some("java.lang.InstantiationException"),
        ClassId::IllegalAccessException => Some("java.lang.IllegalAccessException"),
        ClassId::Timer => Some("java.util.Timer"),
        ClassId::TimerTask => Some("java.util.TimerTask"),
        ClassId::MediaManager => Some("javax.microedition.media.Manager"),
        ClassId::Player => Some("javax.microedition.media.Player"),
        ClassId::PcmPlayer => Some("kilox.internal.PcmPlayer"),
        ClassId::PlayerListener => Some("javax.microedition.media.PlayerListener"),
        ClassId::MediaException => Some("javax.microedition.media.MediaException"),
        ClassId::Controllable => Some("javax.microedition.media.Controllable"),
        ClassId::MediaControl => Some("javax.microedition.media.Control"),
        ClassId::VolumeControl => Some("javax.microedition.media.control.VolumeControl"),
        ClassId::String => Some("java.lang.String"),
        ClassId::StringBuffer => Some("java.lang.StringBuffer"),
        ClassId::Random => Some("java.util.Random"),
        ClassId::BoxedByte => Some("java.lang.Byte"),
        ClassId::BoxedLong => Some("java.lang.Long"),
        ClassId::BoxedInteger => Some("java.lang.Integer"),
        ClassId::Throwable => Some("java.lang.Throwable"),
        ClassId::Exception => Some("java.lang.Exception"),
        ClassId::RuntimeException => Some("java.lang.RuntimeException"),
        ClassId::Error => Some("java.lang.Error"),
        ClassId::NoClassDefFoundError => Some("java.lang.NoClassDefFoundError"),
        ClassId::NullPointerException => Some("java.lang.NullPointerException"),
        ClassId::IllegalMonitorStateException => Some("java.lang.IllegalMonitorStateException"),
        ClassId::IllegalThreadStateException => Some("java.lang.IllegalThreadStateException"),
        ClassId::InterruptedException => Some("java.lang.InterruptedException"),
        ClassId::Thread => Some("java.lang.Thread"),
        ClassId::Midlet => Some("javax.microedition.midlet.MIDlet"),
        ClassId::MidletStateChangeException => {
            Some("javax.microedition.midlet.MIDletStateChangeException")
        }
        ClassId::IntArray => Some("[I"),
        ClassId::ByteArray => Some("[B"),
        ClassId::BooleanArray => Some("[Z"),
        ClassId::CharArray => Some("[C"),
        ClassId::ShortArray => Some("[S"),
        ClassId::LongArray => Some("[J"),
        ClassId::FloatArray => Some("[F"),
        ClassId::DoubleArray => Some("[D"),
        ClassId::ObjectArray => Some("[Ljava/lang/Object;"),
        ClassId::IndexOutOfBoundsException => Some("java.lang.IndexOutOfBoundsException"),
        ClassId::ArrayIndexOutOfBoundsException => Some("java.lang.ArrayIndexOutOfBoundsException"),
        ClassId::StringIndexOutOfBoundsException => {
            Some("java.lang.StringIndexOutOfBoundsException")
        }
        ClassId::NegativeArraySizeException => Some("java.lang.NegativeArraySizeException"),
        ClassId::ArrayStoreException => Some("java.lang.ArrayStoreException"),
        ClassId::Image => Some("javax.microedition.lcdui.Image"),
        ClassId::Graphics => Some("javax.microedition.lcdui.Graphics"),
        ClassId::Font => Some("javax.microedition.lcdui.Font"),
        ClassId::IllegalArgumentException => Some("java.lang.IllegalArgumentException"),
        ClassId::IllegalStateException => Some("java.lang.IllegalStateException"),
        ClassId::ArithmeticException => Some("java.lang.ArithmeticException"),
        ClassId::ClassCastException => Some("java.lang.ClassCastException"),
        ClassId::NumberFormatException => Some("java.lang.NumberFormatException"),
        ClassId::IoException => Some("java.io.IOException"),
        ClassId::EofException => Some("java.io.EOFException"),
        ClassId::UtfDataFormatException => Some("java.io.UTFDataFormatException"),
        ClassId::Display => Some("javax.microedition.lcdui.Display"),
        ClassId::Displayable => Some("javax.microedition.lcdui.Displayable"),
        ClassId::Canvas => Some("javax.microedition.lcdui.Canvas"),
        ClassId::GameCanvas => Some("javax.microedition.lcdui.game.GameCanvas"),
        ClassId::Layer => Some("javax.microedition.lcdui.game.Layer"),
        ClassId::Sprite => Some("javax.microedition.lcdui.game.Sprite"),
        ClassId::Screen => Some("javax.microedition.lcdui.Screen"),
        ClassId::Form => Some("javax.microedition.lcdui.Form"),
        ClassId::Item => Some("javax.microedition.lcdui.Item"),
        ClassId::StringItem => Some("javax.microedition.lcdui.StringItem"),
        ClassId::TextField => Some("javax.microedition.lcdui.TextField"),
        ClassId::ChoiceGroup => Some("javax.microedition.lcdui.ChoiceGroup"),
        ClassId::List => Some("javax.microedition.lcdui.List"),
        ClassId::Choice => Some("javax.microedition.lcdui.Choice"),
        ClassId::Alert => Some("javax.microedition.lcdui.Alert"),
        ClassId::AlertType => Some("javax.microedition.lcdui.AlertType"),
        ClassId::ItemStateListener => Some("javax.microedition.lcdui.ItemStateListener"),
        ClassId::Command => Some("javax.microedition.lcdui.Command"),
        ClassId::CommandListener => Some("javax.microedition.lcdui.CommandListener"),
        ClassId::OutputStream => Some("java.io.OutputStream"),
        ClassId::ByteArrayOutputStream => Some("java.io.ByteArrayOutputStream"),
        ClassId::InputStream => Some("java.io.InputStream"),
        ClassId::Reader => Some("java.io.Reader"),
        ClassId::InputStreamReader => Some("java.io.InputStreamReader"),
        ClassId::Writer => Some("java.io.Writer"),
        ClassId::ByteArrayInputStream => Some("java.io.ByteArrayInputStream"),
        ClassId::PackageInputStream => Some("org.kilox.internal.PackageInputStream"),
        ClassId::DataInput => Some("java.io.DataInput"),
        ClassId::DataInputStream => Some("java.io.DataInputStream"),
        ClassId::DataOutput => Some("java.io.DataOutput"),
        ClassId::DataOutputStream => Some("java.io.DataOutputStream"),
        ClassId::PrintStream => Some("java.io.PrintStream"),
        ClassId::System => Some("java.lang.System"),
        ClassId::RecordStore => Some("javax.microedition.rms.RecordStore"),
        ClassId::RecordStoreException => Some("javax.microedition.rms.RecordStoreException"),
        ClassId::RecordStoreNotFoundException => {
            Some("javax.microedition.rms.RecordStoreNotFoundException")
        }
        ClassId::RecordStoreNotOpenException => {
            Some("javax.microedition.rms.RecordStoreNotOpenException")
        }
        ClassId::RecordStoreFullException => {
            Some("javax.microedition.rms.RecordStoreFullException")
        }
        ClassId::InvalidRecordIdException => {
            Some("javax.microedition.rms.InvalidRecordIDException")
        }
        ClassId::RecordEnumeration => Some("javax.microedition.rms.RecordEnumeration"),
        ClassId::RecordEnumerationImpl => Some("kilox.internal.RecordEnumerationImpl"),
        ClassId::RecordFilter => Some("javax.microedition.rms.RecordFilter"),
        ClassId::RecordComparator => Some("javax.microedition.rms.RecordComparator"),
        ClassId::User(_) | ClassId::TypedArray(_) => None,
    }
}

pub(super) fn check_uninitialized_back_edge(
    shape: &FrameShape,
    instructions: &[Instruction],
    index: usize,
    target: usize,
    pc: usize,
) -> Result<(), PrepareError> {
    if target <= index {
        let target_pc = instructions
            .get(target)
            .map_or(usize::MAX, |instruction| instruction.pc);
        let loops_over_new = |value| {
            matches!(
                value,
                VerificationValue::Uninitialized { site, .. } if site >= target_pc
            )
        };
        if shape.stack.iter().copied().any(loops_over_new)
            || shape.locals.iter().flatten().copied().any(loops_over_new)
        {
            diagnostics::record_prepare_detail(format!(
                "uninitialized back-edge to pc={target_pc} (stack={:?}, locals={:?})",
                shape.stack, shape.locals
            ));
            return Err(error(pc, PrepareErrorKind::InvalidConstructor));
        }
    }
    Ok(())
}

pub(super) fn is_return(op: Op) -> bool {
    matches!(
        op,
        Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object_init_program() -> MethodProgram {
        MethodProgram {
            owner: ClassId::Object,
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            max_stack: 1,
            max_locals: 1,
            code_len: 1,
            instructions: vec![Instruction {
                pc: 0,
                op: Op::ReturnVoid,
            }],
            switches: Vec::new(),
            exception_handlers: Vec::new(),
            native_hook: None,
        }
    }

    fn method_with_uninit_handler(handler_index: usize) -> MethodProgram {
        MethodProgram {
            owner: ClassId::User(0),
            name: b"run".to_vec(),
            descriptor: b"()I".to_vec(),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            max_stack: 2,
            max_locals: 1,
            code_len: 10,
            instructions: [
                Op::AllocateObject(ClassId::Object),
                Op::StoreReference(0),
                Op::Push(1),
                Op::Pop,
                Op::Goto(6),
                Op::Pop,
                Op::LoadReference(0),
                Op::Call(0),
                Op::Push(42),
                Op::ReturnInt,
            ]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
            switches: Vec::new(),
            exception_handlers: vec![ExceptionHandlerProgram {
                start_pc: 2,
                end_pc: 5,
                handler_index,
                catch_class: Some(ClassId::NullPointerException),
            }],
            native_hook: None,
        }
    }

    #[test]
    fn forward_exception_handler_allows_uninitialized_local_when_not_mutated() {
        let methods = [object_init_program()];
        let valid = method_with_uninit_handler(5);
        assert!(valid.validate(&methods, &[]).is_ok());

        let backward = method_with_uninit_handler(0);
        assert_eq!(
            backward.validate(&methods, &[]).unwrap_err().kind,
            PrepareErrorKind::InconsistentStackJoin
        );
    }

    #[test]
    fn constructor_allows_putfield_on_this_declared_field_before_super() {
        let methods = [object_init_program()];
        let fields = [
            FieldProgram {
                owner: ClassId::User(0),
                name: b"this$0".to_vec(),
                descriptor: b"Ljava/lang/Object;".to_vec(),
                value_type: ValueType::Reference(ClassId::Object),
                constant_value: None,
                access_flags: 0x0010,
                is_static: false,
                slot: 0,
            },
            FieldProgram {
                owner: ClassId::Object,
                name: b"superField".to_vec(),
                descriptor: b"I".to_vec(),
                value_type: ValueType::Int,
                constant_value: None,
                access_flags: 0x0001,
                is_static: false,
                slot: 0,
            },
        ];
        let valid_ctor = MethodProgram {
            owner: ClassId::User(0),
            name: b"<init>".to_vec(),
            descriptor: b"(Ljava/lang/Object;)V".to_vec(),
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            parameters: vec![ValueType::Reference(ClassId::Object)],
            return_type: ReturnType::Void,
            max_stack: 2,
            max_locals: 2,
            code_len: 5,
            instructions: [
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::PutField(0, ClassId::User(0)),
                Op::LoadReference(0),
                Op::Call(0),
                Op::ReturnVoid,
            ]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
            switches: Vec::new(),
            exception_handlers: Vec::new(),
            native_hook: None,
        };
        assert!(valid_ctor.validate(&methods, &fields).is_ok());

        let mut super_field_ctor = valid_ctor;
        super_field_ctor.instructions[1].op = Op::Push(7);
        super_field_ctor.instructions[2].op = Op::PutField(1, ClassId::Object);
        assert_eq!(
            super_field_ctor
                .validate(&methods, &fields)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch
        );
    }

    #[test]
    fn return_instructions_discard_extra_stack_entries() {
        let mut int_return = object_init_program();
        int_return.name = b"retInt".to_vec();
        int_return.descriptor = b"()I".to_vec();
        int_return.is_static = true;
        int_return.constructor = false;
        int_return.return_type = ReturnType::Int;
        int_return.max_stack = 2;
        int_return.instructions = [Op::Push(9), Op::Push(42), Op::ReturnInt]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect();
        assert!(int_return.validate(&[], &[]).is_ok());

        let mut ref_return = int_return.clone();
        ref_return.name = b"retRef".to_vec();
        ref_return.descriptor = b"()Ljava/lang/Object;".to_vec();
        ref_return.return_type = ReturnType::Reference(ClassId::Object);
        ref_return.instructions = [Op::Push(9), Op::PushNull, Op::ReturnReference]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect();
        assert!(ref_return.validate(&[], &[]).is_ok());

        let mut void_return = int_return;
        void_return.name = b"retVoid".to_vec();
        void_return.descriptor = b"()V".to_vec();
        void_return.return_type = ReturnType::Void;
        void_return.instructions = [Op::Push(9), Op::ReturnVoid]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect();
        assert!(void_return.validate(&[], &[]).is_ok());
    }
}
