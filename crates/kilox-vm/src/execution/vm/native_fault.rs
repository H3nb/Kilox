// SPDX-License-Identifier: GPL-3.0-only
use super::*;

pub(in crate::execution) enum NativeFault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<kilox_host::RenderError3d> for NativeFault {
    fn from(error: kilox_host::RenderError3d) -> Self {
        ExecutionError::from(error).into()
    }
}
impl From<ExecutionError> for NativeFault {
    fn from(value: ExecutionError) -> Self {
        Self::Host(value)
    }
}
