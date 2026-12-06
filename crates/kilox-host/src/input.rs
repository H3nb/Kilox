// SPDX-License-Identifier: GPL-3.0-only
//! Logical guest key and pointer input events supplied by a host frontend.

use crate::surface::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyInput {
    Pressed(i32),
    Released(i32),
    /// A host-generated repeat for a key that is still held.
    Repeated(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedInput {
    pub at_nanos: u64,
    pub key: KeyInput,
}

/// A host pointer transition in logical Canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerInput {
    Pressed(Point),
    Dragged(Point),
    Released(Point),
}

/// A host multi-touch pointer transition in logical Canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MultiPointerInput {
    pub pointer_id: i32,
    pub pointer: PointerInput,
}

/// Unified host input event delivered to the VM UI/Canvas subsystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputEvent {
    Key(KeyInput),
    Pointer(PointerInput),
    MultiPointer(MultiPointerInput),
}
