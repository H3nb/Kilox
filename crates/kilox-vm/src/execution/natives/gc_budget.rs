// SPDX-License-Identifier: GPL-3.0-only
//! Exhaustive pre-flight GC allocation budgets for every `NativeId`.
//!
//! Keeping this `match` exhaustive (no `_ =>` wildcard) guarantees at compile
//! time that every newly added `NativeId` explicitly declares its allocation
//! budget before execution.

use super::NativeId;
use crate::execution::vm::gc::AllocationNeed;
use crate::execution::vm::{IntFrame, IntMachine, SessionServiceHandler, ThreadStack};

pub(in crate::execution) fn allocation_need(
    id: NativeId,
    machine: &IntMachine,
    stack: &ThreadStack,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
    match id {
        NativeId::RuntimeFreeMemory
        | NativeId::RuntimeTotalMemory
        | NativeId::DecodeLegacyStep
        | NativeId::EncodeLegacyChar => None,
        NativeId::ByteArrayOutputCapacity
        | NativeId::ByteArrayOutputClosed
        | NativeId::ResolveInputStreamEncoding
        | NativeId::ResolveLegacyEncoding
        | NativeId::FloatParse => Some(AllocationNeed::Object),
        NativeId::Profile(index) => machine
            .program
            .class_environment
            .profile_factory
            .native_bindings()
            .and_then(|bindings| (bindings.budget)(index, machine, stack, frame, services)),
    }
}
