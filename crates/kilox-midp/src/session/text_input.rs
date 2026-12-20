// SPDX-License-Identifier: MPL-2.0
use super::{MidletError, MidletRuntime, MidletState};
use crate::execution::{HostObjectHandle, SchedulerActivationError};
use crate::profile::extensions::DisplayInspectionExt;

/// A foreground editor at a particular screen revision. TextBox uses slot 0.
/// Form slots follow visible_text_fields order, including read-only fields.
#[derive(Clone, PartialEq, Eq)]
pub struct TextInput {
    handle: HostObjectHandle,
    epoch: u64,
    boxed: bool,
    pub slot: usize,
    pub label: Option<String>,
    pub initial_text: Option<String>,
    pub constraints: i32,
    pub max_size: usize,
}
impl TextInput {
    /// PASSWORD or SENSITIVE. Never prefill or record the value.
    pub fn sensitive(&self) -> bool {
        self.constraints & 0x50000 != 0
    }
    pub fn editable(&self) -> bool {
        self.constraints & 0x20000 == 0
    }
}

impl MidletRuntime {
    pub fn text_input(&self, slot: usize) -> Option<TextInput> {
        self.text_inputs().nth(slot)
    }

    /// Enumerate visible fields in one pass even on long Forms.
    pub fn text_inputs(&self) -> impl Iterator<Item = TextInput> + '_ {
        let s = self.session().scheduler();
        let active = self.state() == Some(MidletState::Active);
        let text_box = active.then(|| s.visible_text_box()).flatten();
        let boxed = text_box.is_some();
        let epoch = s.display_summary().0;
        let fields = s
            .visible_text_fields()
            .take(if active && !boxed { usize::MAX } else { 0 });
        text_box
            .into_iter()
            .chain(fields)
            .enumerate()
            .map(move |(slot, field)| {
                let mut input = TextInput {
                    handle: field.handle,
                    epoch,
                    boxed,
                    slot,
                    label: field.label.map(String::from_utf16_lossy),
                    initial_text: None,
                    constraints: field.constraints,
                    max_size: field.max_size,
                };
                if !input.sensitive() {
                    input.initial_text = field.text.map(String::from_utf16_lossy);
                }
                input
            })
    }

    /// Commit synchronously at the current virtual tick. Refuse to overtake
    /// a queued key or pointer. Retry after driving the earlier input.
    /// Ok(false) means an accepted edit with unchanged content.
    pub fn submit_text(&mut self, input: &TextInput, text: &str) -> Result<bool, MidletError> {
        if self.session().is_paused() || self.session().timeline().ready_event().is_some() {
            return Err(MidletError::TransitionPending);
        }
        if self.text_input(input.slot).as_ref() != Some(input) {
            return Err(MidletError::InvalidState);
        }
        let units: Vec<_> = text
            .encode_utf16()
            .take(input.max_size.saturating_add(1))
            .collect();
        if units.len() > input.max_size {
            return Err(MidletError::Activation(
                SchedulerActivationError::InvalidArgument,
            ));
        }
        if input.boxed {
            self.edit_text_box(input.handle, &units)
        } else {
            self.edit_text_field(input.handle, &units)
        }
    }
}
