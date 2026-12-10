// SPDX-License-Identifier: GPL-3.0-only
//! Generic native method registry for clean-room Java `classlib/` classes.
//!
//! Pure-Java standard library classes in `classlib/` declare `native` hooks for
//! low-level VM or host operations. All such hooks resolve through this single
//! registry and execute through `Op::NativeCall(NativeId)` instead of adding
//! per-class `Op` or `ClassId` enum variants.

mod dispatch;
pub(super) mod gc_budget;
mod registry;

pub(super) use dispatch::invoke;
pub use dispatch::{device_backlight_level, record_user_activity};
pub use registry::{build_method_program, NativeId};
