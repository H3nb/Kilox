// SPDX-License-Identifier: GPL-3.0-only
//! VM-owned logical display state. Host presentation never owns these pixels.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod binding;
pub(crate) mod callbacks;
pub(crate) mod dispatch;
pub(crate) mod displayable;
pub(crate) mod input;
pub(crate) mod inspect;
mod inspection_types;
pub(crate) mod pump;
mod service_repaints;
pub(crate) mod state;

pub(crate) const PAINT_CALLBACK: (&[u8], &[u8]) =
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V");

pub(crate) const CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"sizeChanged", b"(II)V"),
    (b"showNotify", b"()V"),
    PAINT_CALLBACK,
    (b"keyPressed", b"(I)V"),
    (b"keyReleased", b"(I)V"),
    (b"hideNotify", b"()V"),
    REPEAT_CALLBACK,
];
const REPEAT_CALLBACK: (&[u8], &[u8]) = (b"keyRepeated", b"(I)V");
const POINTER_CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"pointerPressed", b"(II)V"),
    (b"pointerDragged", b"(II)V"),
    (b"pointerReleased", b"(II)V"),
];

const COMMAND_EVENT: u8 = 6;
pub(super) const ITEM_STATE_EVENT: u8 = 7;
const POINTER_PRESSED: u8 = 8;
const POINTER_DRAGGED: u8 = 9;
const POINTER_RELEASED: u8 = 10;
const SERIAL_RUNNABLE_EVENT: u8 = 11;
const KEY_REPEATED_EVENT: u8 = 12;
pub(super) const CUSTOM_ITEM_PAINT_EVENT: u8 = 13;
pub(super) const CUSTOM_ITEM_EVENT: u8 = 14;

pub(crate) use binding::{builtin_call, enqueue_builtin, is_ui_class, register_methods, UiCall};
pub(crate) use callbacks::{
    is_canvas_callback, is_listener_callback, prepare_listeners, prepare_pointer_callbacks,
    references_call_serially,
};
pub(super) use displayable::{clipped_region, scroll_line};
pub use inspection_types::{
    DisplayChoiceElement, DisplayChoiceGroup, DisplayCommand, DisplayList, DisplayListKind,
    DisplayTextField,
};
pub(crate) use state::{
    AlertPresentation, AlertTimer, CanvasState, ScreenState, UiActivation, UiDelivery,
    UiServiceBatch, UiServiceWaiter, UiState,
};
