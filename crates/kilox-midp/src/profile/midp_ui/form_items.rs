// SPDX-License-Identifier: GPL-3.0-only
//! Inspection, formatting, layout slot tracking, and callback helpers for
//! classlib LCDUI `Item` subclasses (`Gauge`, `DateField`, `ImageItem`, `Spacer`,
//! and `CustomItem`).

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod custom_item;
pub(crate) mod item_edit;
pub(crate) mod widgets;

pub(crate) const STRING_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/StringItem";
pub(super) const TEXT_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/TextField";
pub(super) const GAUGE_NAME: &[u8] = b"javax/microedition/lcdui/Gauge";
pub(super) const DATE_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/DateField";
pub(crate) const IMAGE_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/ImageItem";
pub(super) const SPACER_NAME: &[u8] = b"javax/microedition/lcdui/Spacer";
pub(super) const CUSTOM_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/CustomItem";
pub(super) const DATE_NAME: &[u8] = b"java/util/Date";
pub(super) const FIXED_TIME_ZONE_NAME: &[u8] = b"java/util/FixedTimeZone";

pub(super) const CUSTOM_MEASURE: (&[u8], &[u8]) = (b"_kiloxMeasure", b"(II)V");
pub(super) const CUSTOM_PAINT: (&[u8], &[u8]) =
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;II)V");
pub(super) const CUSTOM_SHOW_NOTIFY: (&[u8], &[u8]) = (b"showNotify", b"()V");
pub(super) const CUSTOM_HIDE_NOTIFY: (&[u8], &[u8]) = (b"hideNotify", b"()V");
pub(super) const CUSTOM_KEY_PRESSED: (&[u8], &[u8]) = (b"keyPressed", b"(I)V");
pub(super) const CUSTOM_KEY_RELEASED: (&[u8], &[u8]) = (b"keyReleased", b"(I)V");
pub(super) const CUSTOM_KEY_REPEATED: (&[u8], &[u8]) = (b"keyRepeated", b"(I)V");
pub(super) const CUSTOM_POINTER_PRESSED: (&[u8], &[u8]) = (b"pointerPressed", b"(II)V");
pub(super) const CUSTOM_POINTER_DRAGGED: (&[u8], &[u8]) = (b"pointerDragged", b"(II)V");
pub(super) const CUSTOM_POINTER_RELEASED: (&[u8], &[u8]) = (b"pointerReleased", b"(II)V");

const CUSTOM_ITEM_CALLBACKS: &[(&[u8], &[u8])] = &[
    CUSTOM_MEASURE,
    CUSTOM_PAINT,
    CUSTOM_SHOW_NOTIFY,
    CUSTOM_HIDE_NOTIFY,
    (b"sizeChanged", b"(II)V"),
    CUSTOM_KEY_PRESSED,
    CUSTOM_KEY_RELEASED,
    CUSTOM_KEY_REPEATED,
    CUSTOM_POINTER_PRESSED,
    CUSTOM_POINTER_DRAGGED,
    CUSTOM_POINTER_RELEASED,
];

pub(crate) use custom_item::{notify_item_dirty, prepare_custom_item_callbacks};
pub(crate) use widgets::CustomItemSlot;
pub(super) use widgets::{
    custom_item_info, date_field_info, format_date_field, gauge_info, image_item_content,
    set_custom_item_dirty, spacer_height, string_item_text, text_field_info,
    write_text_field_string,
};
