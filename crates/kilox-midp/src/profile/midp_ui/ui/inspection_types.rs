// SPDX-License-Identifier: GPL-3.0-only

use super::super::choice::{self, ChoiceGroupKind};
use crate::graphics::image::RasterImage;
use crate::profile::vm::{HostObjectHandle, ObjectRecord};
use crate::surface::Surface;

/// A registered command on the visible displayable. Labels borrow VM-owned UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayCommand<'a> {
    pub handle: HostObjectHandle,
    pub short_label: &'a [u16],
    pub long_label: Option<&'a [u16]>,
    pub command_type: i32,
    pub priority: i32,
}

/// Host presentation data for a TextField in the foreground Form.
pub struct DisplayTextField<'a> {
    pub handle: HostObjectHandle,
    pub label: Option<&'a [u16]>,
    /// Password fields omit their contents from host presentation metadata.
    pub text: Option<&'a [u16]>,
    pub max_size: usize,
    pub constraints: i32,
}

/// A ChoiceGroup in the foreground Form and its visual option data.
pub struct DisplayChoiceGroup<'a> {
    pub handle: HostObjectHandle,
    pub label: Option<&'a [u16]>,
    pub kind: ChoiceGroupKind,
    pub(super) choices: choice::ChoiceView<'a>,
    pub(super) objects: &'a [ObjectRecord],
    pub(super) arena: &'a crate::profile::vm::MidpObjectArena,
}

impl<'a> DisplayChoiceGroup<'a> {
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(self.choices, self.objects, self.arena)
    }
}

fn display_choice_elements<'a>(
    choices: choice::ChoiceView<'a>,
    objects: &'a [ObjectRecord],
    arena: &'a crate::profile::vm::MidpObjectArena,
) -> impl Iterator<Item = DisplayChoiceElement<'a>> {
    (0..choices.len()).filter_map(move |index| {
        Some(DisplayChoiceElement {
            text: choices.element_text(objects, index)?,
            image: choices
                .element_image(objects, arena, index)
                .map(RasterImage::surface),
            selected: choices.is_selected(index).unwrap_or(false),
        })
    })
}

/// A rendered choice label, its display image and selected state.
pub struct DisplayChoiceElement<'a> {
    pub text: &'a [u16],
    pub image: Option<&'a Surface>,
    pub selected: bool,
}

/// Selection behavior of a foreground MIDP List.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayListKind {
    Exclusive,
    Multiple,
    Implicit,
}

/// Presentation and input data for the foreground List.
pub struct DisplayList<'a> {
    pub handle: HostObjectHandle,
    pub title: Option<&'a [u16]>,
    pub kind: DisplayListKind,
    pub focus: Option<usize>,
    pub select_command: Option<HostObjectHandle>,
    pub(super) choices: choice::ChoiceView<'a>,
    pub(super) objects: &'a [ObjectRecord],
    pub(super) arena: &'a crate::profile::vm::MidpObjectArena,
}

impl<'a> DisplayList<'a> {
    /// Lists elements in guest order with their rendered image snapshots.
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(self.choices, self.objects, self.arena)
    }
}
