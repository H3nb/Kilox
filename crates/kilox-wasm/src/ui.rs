// SPDX-License-Identifier: MPL-2.0
use crate::session::{Failure, Session};
use kilox_ffi::{HostEvent, TextInput, UiSnapshot};
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub(crate) struct Ui {
    snapshot: Option<UiSnapshot>,
    fields: Vec<TextInput>,
    events: Vec<HostEvent>,
}

#[wasm_bindgen]
impl Session {
    pub fn generation(&self) -> u64 {
        self.engine.frame_generation()
    }
    pub fn rgba(&mut self, len: usize) -> Option<usize> {
        let pixels = self.engine.cpu_frame()?;
        if pixels.len().checked_mul(4)? != len || !crate::video::convert(pixels, &mut self.scratch)
        {
            return None;
        }
        Some(self.scratch.as_ptr() as usize)
    }
    pub fn refresh(&mut self) -> String {
        let snapshot = self.engine.ui_snapshot();
        let kind = format!("{:?}", snapshot.kind);
        self.ui.snapshot = Some(snapshot);
        self.ui.fields.clear();
        self.ui.fields.extend(self.engine.text_inputs());
        kind
    }
    pub fn title(&self) -> Option<String> {
        self.ui.snapshot.as_ref()?.title.clone()
    }
    pub fn command_count(&self) -> usize {
        self.ui.snapshot.as_ref().map_or(0, |s| s.commands.len())
    }
    pub fn command_label(&self, i: usize) -> Option<String> {
        Some(self.ui.snapshot.as_ref()?.commands.get(i)?.label.clone())
    }
    pub fn long_label(&self, i: usize) -> Option<String> {
        self.ui
            .snapshot
            .as_ref()?
            .commands
            .get(i)?
            .long_label
            .clone()
    }
    pub fn command_info(&self, i: usize) -> Option<Vec<i32>> {
        let c = self.ui.snapshot.as_ref()?.commands.get(i)?;
        Some(vec![c.command_type, c.priority])
    }
    pub fn activate(&mut self, i: usize) -> Result<bool, Failure> {
        let Some(s) = &self.ui.snapshot else {
            return Ok(false);
        };
        self.engine
            .activate_command(&s.revision, i)
            .map_err(Failure)
    }
    pub fn field_count(&self) -> usize {
        self.ui.fields.len()
    }
    pub fn field_label(&self, i: usize) -> Option<String> {
        self.ui.fields.get(i)?.label.clone()
    }
    pub fn field_text(&self, i: usize) -> Option<String> {
        let f = self.ui.fields.get(i)?;
        if f.sensitive() {
            None
        } else {
            f.initial_text.clone()
        }
    }
    pub fn field_info(&self, i: usize) -> Option<Vec<i32>> {
        let f = self.ui.fields.get(i)?;
        Some(vec![
            f.constraints,
            f.max_size as i32,
            i32::from(f.editable()),
            i32::from(f.sensitive()),
        ])
    }
    pub fn open_text(&mut self, i: usize) -> Option<u64> {
        self.engine.open_text_input(self.ui.fields.get(i)?)
    }
    pub fn submit(&mut self, id: u64, value: Option<String>) -> Result<bool, Failure> {
        self.engine
            .submit_text_input(id, value.as_deref())
            .map_err(Failure)
    }
    pub fn drain(&mut self) -> usize {
        self.ui.events.clear();
        self.engine.drain_events(&mut self.ui.events);
        self.ui.events.len()
    }
    pub fn event(&self, i: usize) -> Option<Vec<u64>> {
        match self.ui.events.get(i)? {
            HostEvent::TextInputOpened { request_id, input } => {
                Some(vec![0, *request_id, input.slot as u64])
            }
            HostEvent::TextInputClosed { request_id } => Some(vec![1, *request_id]),
            HostEvent::Restored => Some(vec![2]),
            HostEvent::Overflow { dropped } => Some(vec![3, *dropped as u64]),
            _ => None,
        }
    }
}
