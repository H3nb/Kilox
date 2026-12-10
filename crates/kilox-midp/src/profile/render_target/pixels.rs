// SPDX-License-Identifier: GPL-3.0-only

use super::*;
#[allow(unused_imports)]
use crate::profile::extensions::*;

impl Info {
    pub fn with_read_pixels(
        self,
        machine: &mut IntMachine,
        output: Value,
        read: impl FnOnce(&Surface, &mut [i32]) -> Result<bool, ExecutionError>,
    ) -> Result<bool, ExecutionError> {
        let Value::Object(output_id) = output else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let surface = match self.place {
            Place::Screen(_) => {
                machine.sync_screen()?;
                &machine
                    .profile
                    .ui()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .screen
            }
            Place::Image(index) => {
                let image_id = machine.objects[index].id;
                machine.sync_hd_image_for_read(image_id)?;
                let slot = image_slot(machine, index)?;
                machine
                    .profile
                    .arena()
                    .image(slot)
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .surface()
            }
        };
        let output = heap_object_mut(&mut machine.objects, output_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let ObjectBody::IntArray(words) = &mut output.body else {
            return Err(ExecutionError::InvalidHeapState);
        };
        read(surface, words)
    }

    pub fn with_copy_pixels(
        self,
        machine: &mut IntMachine,
        destination: Self,
        copy: impl FnOnce(&Surface, &mut Surface) -> Result<bool, ExecutionError>,
    ) -> Result<bool, ExecutionError> {
        let Place::Image(index) = destination.place else {
            return Ok(false);
        };
        let slot = image_slot(machine, index)?;
        let (input, output) = match self.place {
            Place::Screen(_) => {
                machine.sync_screen()?;
                let profile = machine
                    .profile
                    .midp_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let surface = &profile
                    .ui
                    .as_ref()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .screen;
                let output = profile
                    .arena
                    .image_mut(slot)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                (surface, output)
            }
            Place::Image(src) if src == index => return Ok(true),
            Place::Image(src) => {
                let src_id = machine.objects[src].id;
                let dst_id = machine.objects[index].id;
                machine.sync_hd_image_for_read(src_id)?;
                machine.sync_hd_image_for_cpu_write(dst_id)?;
                let src_slot = image_slot(machine, src)?;
                let (output, input) = machine
                    .profile
                    .arena_mut()?
                    .image_mut_and_ref(slot, src_slot)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                (input.surface(), output)
            }
        };
        let Some(output) = output.render_surface() else {
            return Ok(false);
        };
        copy(input, output)
    }

    pub fn is_screen(self) -> bool {
        matches!(self.place, Place::Screen(_))
    }

    pub fn same_location(machine: &IntMachine, a: Value, b: Value) -> bool {
        place(machine, a)
            .zip(place(machine, b))
            .is_some_and(|(a, b)| a == b)
    }
}

fn image_slot(machine: &IntMachine, index: usize) -> Result<u32, ExecutionError> {
    match crate::profile::vm::profile_handle(&machine.objects[index].body) {
        Some((crate::profile::vm::TAG_IMAGE, slot)) => Ok(slot),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}
