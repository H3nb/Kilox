// SPDX-License-Identifier: GPL-3.0-only
//! Interfaces for native bindings supplied alongside a classlib profile.

pub use super::natives::NativeId;
use super::vm::gc::AllocationNeed;
use super::vm::{IntFrame, IntMachine, NativeFault, SessionServiceHandler, Value};
use kilox_host::Renderer3d;
pub type NativeDispatch = fn(
    NativeId,
    &mut IntMachine,
    usize,
    Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault>;

pub type RendererFactory = fn() -> Box<dyn Renderer3d + Send>;
pub type NativeBudget = fn(
    NativeId,
    &IntMachine,
    &IntFrame,
    Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed>;
pub type NativeResolver = fn(&[u8], &[u8], &[u8]) -> Option<NativeId>;

#[derive(Clone, Copy)]
pub struct NativeBindings {
    pub resolve: NativeResolver,
    pub dispatch: NativeDispatch,
    pub budget: NativeBudget,
    pub renderer: RendererFactory,
    pub backlight_level: fn(&super::IntProgram, &[Value]) -> Option<u8>,
    pub record_activity: fn(&mut IntMachine, u64),
}
