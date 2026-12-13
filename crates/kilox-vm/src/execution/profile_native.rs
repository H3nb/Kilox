// SPDX-License-Identifier: GPL-3.0-only
//! Interfaces for native bindings supplied alongside a classlib profile.

use super::vm::{ClassEnvironment, ValueType};

/// An opaque native index in the selected profile's registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileNativeId(pub u16);
use super::vm::gc::AllocationNeed;
use super::vm::{IntFrame, IntMachine, NativeFault, SessionServiceHandler, ThreadStack, Value};
pub type NativeDispatch = fn(
    ProfileNativeId,
    &mut IntMachine,
    usize,
    Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault>;

pub type NativeBudget = fn(
    ProfileNativeId,
    &IntMachine,
    &ThreadStack,
    &IntFrame,
    Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed>;
pub type NativeResolver = fn(&[u8], &[u8], &[u8]) -> Option<ProfileNativeId>;

#[derive(Clone, Copy)]
pub struct NativeBindings {
    pub result: fn(ProfileNativeId, &ClassEnvironment) -> Option<ValueType>,
    pub resolve: NativeResolver,
    pub dispatch: NativeDispatch,
    pub budget: NativeBudget,
}
