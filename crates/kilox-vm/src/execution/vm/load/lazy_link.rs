// SPDX-License-Identifier: GPL-3.0-only
//! Deferred / lazy class linking helpers for `BundleMode::MidletSession`.
//!
//! Per JVMS §5.4 (Linking) and CLDC 1.1, commercial MIDlets frequently ship
//! optional vendor adapters (e.g., Motorola/Siemens `FileConnection`, Samsung
//! SMS, Nokia S40/Touch listeners) guarded behind `Class.forName(...)` or
//! `instanceof` checks, as well as defensive singleton branches (`new MyMIDlet()`).
//! In `MidletSession` mode:
//! - Non-root guest classes whose superclass or implemented interfaces are
//!   absent from the runtime are excluded from eager bundle linking so loading
//!   them via `Class.forName` fails lazily instead of aborting startup.
//! - Field and method descriptors referencing unloaded types resolve as
//!   Object slots, retaining the outer array for reference arrays. Member
//!   lookup still uses the original descriptor bytes.
//! - Exception handlers catching unloaded exception classes are omitted since
//!   no runtime instance of an unloaded class can ever be thrown.
//! - Unexecuted class/member linkage mismatches and defensive guest `MIDlet`
//!   allocations lower to verified runtime traps (`Error` / `SecurityException`)
//!   while unconditional MIDlet entry traps remain rejected at prepare time.

#[path = "lazy_link/descriptors.rs"]
mod descriptors;
#[path = "lazy_link/entry_checks.rs"]
mod entry_checks;

use std::collections::BTreeSet;

use super::*;

pub use descriptors::{
    filter_linkable_guest_classes, is_valid_internal_class_name, parse_field_descriptor_in_mode,
    parse_reference_descriptor_in_mode, resolve_catch_classes, CatchClasses,
};
pub use entry_checks::{
    check_midlet_entry_linkage, entry_unconditionally_fails_linkage, record_stack_map_in_mode,
    validate_bundle_methods,
};

/// Lowers class-referencing opcodes (`checkcast`, `instanceof`, `new`,
/// `anewarray`, `multianewarray`). In `midlet` mode, references to absent
/// classes defer resolution to runtime (`Op::InstanceOfMissing` returns `false`
/// for `instanceof <missing>`; all other ops lower to `Op::LinkageError`),
/// inaccessible classes lower to `Op::DeferredTrap(LinkageOrVerify)`, and
/// concrete guest `MIDlet` allocations lower to
/// `Op::DeferredTrap(GuestMidletCreation)`.
pub fn rewrite_class_constant_op(
    op: Op,
    pc: usize,
    class: &ClassFile<'_>,
    owner: ClassId,
    environment: &mut ClassEnvironment,
    active_classes: &mut BTreeSet<ClassId>,
    midlet: bool,
) -> Result<Op, PrepareError> {
    match op {
        Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(target) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(if matches!(op, Op::InstanceOfConstant(_)) {
                        Op::InstanceOfMissing
                    } else {
                        Op::LinkageError(environment.record_missing_class(name))
                    });
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, target, owner) {
                if midlet {
                    return Ok(Op::DeferredTrap(DeferredTrap::LinkageOrVerify));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            Ok(if matches!(op, Op::CheckCastConstant(_)) {
                Op::CheckCast(target)
            } else {
                Op::InstanceOf(target)
            })
        }
        Op::New(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(allocated) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError(environment.record_missing_class(name)));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, allocated, owner) {
                if midlet {
                    return Ok(Op::DeferredTrap(DeferredTrap::LinkageOrVerify));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            let Some(info) = environment.class(allocated) else {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if info.is_interface
                || info.is_abstract
                || matches!(allocated, ClassId::Class | ClassId::Math)
                || is_array_class(allocated)
                || !environment
                    .profile_factory
                    .bootstrap()
                    .permits_allocation(environment, allocated)
            {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            if midlet
                && environment.is_class_assignable(
                    allocated,
                    environment
                        .application_base
                        .unwrap_or(ClassId::User(u16::MAX)),
                )
            {
                return Ok(Op::DeferredTrap(DeferredTrap::GuestMidletCreation));
            }
            active_classes.insert(allocated);
            Ok(Op::AllocateObject(allocated))
        }
        Op::NewReferenceArrayConstant(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(component) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError(environment.record_missing_class(name)));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, component, owner) {
                if midlet {
                    return Ok(Op::DeferredTrap(DeferredTrap::LinkageOrVerify));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            let array = environment
                .prepare_anewarray(component, name)?
                .ok_or_else(|| {
                    error(
                        pc,
                        PrepareErrorKind::UnsupportedMethod(
                            "anewarray component outside supported array dimensions",
                        ),
                    )
                })?;
            Ok(if array == ClassId::ObjectArray {
                Op::NewArray(ArrayKind::Reference)
            } else {
                Op::NewTypedArray(array)
            })
        }
        Op::NewMultiArrayConstant { index, dimensions } => {
            let name = referenced_class_name(class, index, pc)?;
            let Some(target) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError(environment.record_missing_class(name)));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !is_array_class(target) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            if !class_is_accessible_from(environment, target, owner) {
                if midlet {
                    return Ok(Op::DeferredTrap(DeferredTrap::LinkageOrVerify));
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            if dimensions == 0 || usize::from(dimensions) > multi_array::rank(name) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            Ok(Op::NewMultiArray {
                class: target,
                dimensions,
            })
        }
        other => Ok(other),
    }
}

impl IntMachine {
    pub fn step_type_check(
        &mut self,
        current: usize,
        op: Op,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        if op == Op::InstanceOfMissing {
            let mut args = [Value::Null; 1];
            let Ok(start) = self.frame_stack_args(current, 1, &mut args) else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            if let Err(reason) = self.finish_stack_call(current, start, Some(Value::Int(0))) {
                return self.fail_step(reason);
            }
            return Step::Advanced { next_pc: self.pc() };
        }
        let (target, is_checkcast) = match op {
            Op::CheckCast(target) => (target, true),
            Op::InstanceOf(target) => (target, false),
            _ => {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        };
        let Some(value) = self.frame_stack_peek(current) else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        let is_instance = match value {
            Value::Null => Some(false),
            Value::Object(id) => heap_object(&self.objects, id).map(|object| {
                self.program
                    .class_environment
                    .is_assignable(object.class, target)
            }),
            _ => None,
        };
        let Some(is_instance) = is_instance else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        if is_checkcast {
            if value != Value::Null && !is_instance {
                return self.throw_implicit_exception(
                    ClassId::ClassCastException,
                    pc,
                    owns_monitor,
                );
            }
            self.frames[current].position += 1;
        } else {
            let start = self.frames[current].sp - 1;
            if let Err(reason) =
                self.finish_stack_call(current, start, Some(Value::Int(i32::from(is_instance))))
            {
                return self.fail_step(reason);
            }
        }
        Step::Advanced { next_pc: self.pc() }
    }
}

/// Decodes a JVMS `goto_w` (0xC8) 32-bit signed branch offset relative to `at`.
pub fn wide_branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let b0 = operand(bytes, at, at + 1)?;
    let b1 = operand(bytes, at, at + 2)?;
    let b2 = operand(bytes, at, at + 3)?;
    let b3 = operand(bytes, at, at + 4)?;
    let offset = i64::from(i32::from_be_bytes([b0, b1, b2, b3]));
    let target = (at as i64).saturating_add(offset);
    if target < 0 || target >= bytes.len() as i64 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}

/// Parses and orders bundle class files. In `MidletSession` mode, accepts
/// mismatched `.class` archive paths (e.g. case-insensitive Windows repacking
/// like `A.class` -> `a`) while preferring exact path matches on duplicates.
pub fn collect_parsed_classes<'a>(
    class_bytes: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)>,
    midlet: bool,
) -> Result<Vec<ClassFile<'a>>, ReferenceProgramError> {
    let mut parsed: Vec<(&'a [u8], bool, ClassFile<'a>)> = Vec::new();
    parsed
        .try_reserve_exact(class_bytes.len())
        .map_err(|_| ReferenceProgramError::AllocationFailed)?;
    for (bytes, expected_name) in class_bytes {
        let class = parse_class(bytes).map_err(|err| {
            diagnostics::record_class_parse_error(expected_name, &err);
            ReferenceProgramError::ClassFile(err)
        })?;
        let name = class.class_name_bytes().ok_or_else(|| {
            diagnostics::record_class_name_error(expected_name, None);
            ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
        })?;
        let exact = expected_name.is_none_or(|expected| expected == name);
        if !exact && !midlet {
            diagnostics::record_class_name_error(expected_name, Some(name));
            return Err(ReferenceProgramError::Prepare(error(
                0,
                PrepareErrorKind::InvalidClassReference,
            )));
        }
        parsed.push((name, exact, class));
    }
    parsed.sort_by(|a, b| a.0.cmp(b.0).then_with(|| b.1.cmp(&a.1)));
    let mut classes = Vec::new();
    classes
        .try_reserve_exact(parsed.len())
        .map_err(|_| ReferenceProgramError::AllocationFailed)?;
    let mut last_name: Option<&[u8]> = None;
    for (name, exact, class) in parsed {
        if midlet && last_name == Some(name) && !exact {
            continue;
        }
        last_name = Some(name);
        classes.push(class);
    }
    Ok(classes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classfile::Code;

    #[test]
    fn missing_array_components_only_use_the_midlet_fallback_for_valid_names() {
        let env = ClassEnvironment::test_environment();
        let field = |d: &[u8], lazy| parse_field_descriptor_in_mode(d, &env, lazy);
        assert_eq!(field(b"[Loptional/Clip;", false), None);
        assert_eq!(
            field(b"[Loptional/Clip;", true),
            Some(ValueType::Reference(ClassId::ObjectArray))
        );
        assert_eq!(
            field(b"[I", true),
            Some(ValueType::Reference(ClassId::IntArray))
        );
        for bad in [
            b"[L;".as_slice(),
            b"[Lbad.name;",
            b"[Lbad//name;",
            b"[Lx;I",
            b"[V",
        ] {
            assert_eq!(field(bad, true), None);
        }
        assert!(parse_reference_descriptor_in_mode(b"([Lbad.name;)V", &env, true).is_none());
    }

    #[test]
    fn goto_w_decodes_and_executes_forward_branch() {
        let code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &[0xc8, 0, 0, 0, 6, 0x04, 0x10, 42, 0xac],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            true,
        )
        .expect("goto_w decodes");
        let env = ClassEnvironment::test_environment();
        assert_eq!(
            method.validate_with_environment_mode(&[], &[], &env, &[], &[], true),
            Ok(())
        );
        let mut vm = IntMachine::new(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: env,
            string_literals: Vec::new(),
        });
        assert_eq!(vm.run(16), Some(42));
    }

    #[test]
    fn jsr_ret_opcodes_remain_rejected_in_all_modes() {
        for (opcode, instructions) in [
            (0xa8u8, [0xa8u8, 0, 3, 0xb1].as_slice()),
            (0xa9u8, [0xa9u8, 0].as_slice()),
            (0xc9u8, [0xc9u8, 0, 0, 0, 5, 0xb1].as_slice()),
        ] {
            let code = Code {
                max_stack: 1,
                max_locals: 1,
                instructions,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            };
            for large_methods in [false, true] {
                let admission = OpcodeAdmission {
                    calls: true,
                    references: true,
                    monitors: true,
                    large_methods,
                };
                let err = MethodProgram::decode_typed_with_admission(
                    &code,
                    Vec::new(),
                    ReturnType::Void,
                    ClassId::User(0),
                    false,
                    admission,
                    true,
                )
                .unwrap_err();
                assert_eq!(err.kind, PrepareErrorKind::UnsupportedOpcode(opcode));
            }
        }
    }
}
