// SPDX-License-Identifier: MPL-2.0

use super::game_canvas_binding::GameCanvasCall;
use super::lcdui::LcduiCall;
use super::ui;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap_object, ClassId, ExecutionError, IntMachine, MachineOutcome, NativeFault, ObjectId, Step,
    Value,
};
use crate::surface::{Point, Rect};

use crate::session::DeviceProfile;

const STANDARD_GAME_KEYS: &[(i32, u8)] = &[
    (-1, 1),
    (-2, 6),
    (-3, 2),
    (-4, 5),
    (-5, 8),
    (-6, 9),
    (-7, 10),
    (-8, 11),
    (-9, 12),
    (50, 1),
    (56, 6),
    (52, 2),
    (54, 5),
    (53, 8),
];

const SIEMENS_GAME_KEYS: &[(i32, u8)] = &[
    (-59, 1),
    (-60, 6),
    (-61, 2),
    (-62, 5),
    (-26, 8),
    (49, 9),
    (51, 10),
    (55, 11),
    (57, 12),
    (50, 1),
    (56, 6),
    (52, 2),
    (54, 5),
    (53, 8),
];

fn game_keys(profile: DeviceProfile) -> &'static [(i32, u8)] {
    match profile {
        DeviceProfile::Siemens => SIEMENS_GAME_KEYS,
        DeviceProfile::Generic
        | DeviceProfile::SonyEricssonK800i
        | DeviceProfile::NokiaS40
        | DeviceProfile::NokiaTouch => STANDARD_GAME_KEYS,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GameCanvasState {
    pub buffer: ObjectId,
    pub suppress: bool,
    pub held: u16,
    pub latched: u16,
}

impl GameCanvasState {
    #[cfg(test)]
    pub(super) fn note_key(&mut self, pressed: bool, code: i32) {
        self.note_key_for(DeviceProfile::Generic, pressed, code);
    }

    pub(super) fn note_key_for(&mut self, profile: DeviceProfile, pressed: bool, code: i32) {
        let Some((index, &(_, action))) = game_keys(profile)
            .iter()
            .enumerate()
            .find(|(_, key)| key.0 == code)
        else {
            return;
        };
        let physical = 1 << index;
        if pressed {
            if self.held & physical == 0 {
                self.latched |= 1 << action;
            }
            self.held |= physical;
        } else {
            self.held &= !physical;
        }
    }

    fn poll_keys(&mut self) -> i32 {
        // Both STANDARD_GAME_KEYS and SIEMENS_GAME_KEYS share the exact same
        // action order per bit index (0..14).
        let pressed = STANDARD_GAME_KEYS.iter().enumerate().fold(
            self.latched,
            |bits, (index, &(_, action))| {
                if self.held & (1 << index) != 0 {
                    bits | (1 << action)
                } else {
                    bits
                }
            },
        );
        self.latched = 0;
        i32::from(pressed)
    }

    pub(super) fn clear_keys(&mut self) {
        self.held = 0;
        self.latched = 0;
    }
}

/// Canonical logical key codes are a host policy. The numeric keypad has
/// equivalent directional and fire keys.
pub(super) fn is_game_key(profile: DeviceProfile, code: i32) -> bool {
    game_keys(profile).iter().any(|&(key, _)| key == code)
}

pub(crate) trait GameCanvasDispatchExt {
    fn initialize_game_canvas(&mut self, frame: usize) -> Result<(), ExecutionError>;
    fn step_game_canvas(
        &mut self,
        frame: usize,
        call: GameCanvasCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
    ) -> Step;
    fn call_game_canvas(
        &mut self,
        call: GameCanvasCall,
        args: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, NativeFault>;
}

impl GameCanvasDispatchExt for IntMachine {
    fn initialize_game_canvas(&mut self, frame: usize) -> Result<(), ExecutionError> {
        let id = self.frames[frame]
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let suppress = self.frame_local(frame, 1) != Some(Value::Int(0));
        let ui = self
            .profile
            .ui()
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let canvas = ui
            .canvas(id)
            .ok_or(ExecutionError::InvalidConstructorState)?;
        if canvas.game.is_some() {
            return Err(ExecutionError::InvalidConstructorState);
        }
        let (width, height) = ui.screen.dimensions();
        let buffer = self.call_lcdui(
            LcduiCall::CreateImage,
            &[Value::Int(width as i32), Value::Int(height as i32)],
            None,
        );
        let buffer = match buffer {
            Ok(Some(Value::Object(id))) => id,
            Err(NativeFault::Host(reason)) => return Err(reason),
            Err(_) => return Err(ExecutionError::InvalidHeapState),
            _ => return Err(ExecutionError::InvalidConstructorState),
        };
        self.profile
            .ui_mut()
            .and_then(|ui| ui.canvas_mut(id))
            .ok_or(ExecutionError::InvalidHeapState)?
            .game = Some(GameCanvasState {
            buffer,
            suppress,
            held: 0,
            latched: 0,
        });
        Ok(())
    }
    fn step_game_canvas(
        &mut self,
        frame: usize,
        call: GameCanvasCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
    ) -> Step {
        let count = call.parameters().len() + 1;
        let mut args = [Value::Null; 5];
        let start = match self.frame_stack_args(frame, count, &mut args) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        match self.call_game_canvas(call, &args[..count], context_id) {
            Ok(value) => {
                if let Err(reason) = self.finish_stack_call(frame, start, value) {
                    return self.fail_step(reason);
                }
                Step::Advanced { next_pc: self.pc() }
            }
            Err(NativeFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(NativeFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
            Err(_) => {
                let reason = ExecutionError::InvalidHeapState;
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
    fn call_game_canvas(
        &mut self,
        call: GameCanvasCall,
        args: &[Value],
        context_id: Option<u64>,
    ) -> Result<Option<Value>, NativeFault> {
        let id = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(NativeFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::UnsupportedClassOperation.into()),
        };
        let ui = self
            .profile
            .ui_mut()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let display = ui.screen.dimensions();
        let canvas = ui
            .canvas_mut(id)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let game = canvas
            .game
            .as_mut()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let buffer = game.buffer;
        match call {
            GameCanvasCall::GetGraphics => {
                self.call_lcdui(LcduiCall::GetGraphics, &[Value::Object(buffer)], context_id)
            }
            GameCanvasCall::GetKeyStates => {
                let pressed = if canvas.shown { game.poll_keys() } else { 0 };
                Ok(Some(Value::Int(pressed)))
            }
            GameCanvasCall::Flush | GameCanvasCall::FlushRegion => {
                if !canvas.shown {
                    return Ok(None);
                }
                let (width, height) = canvas.dimensions(display);
                let rect = if call == GameCanvasCall::Flush {
                    Some(Rect {
                        origin: Point { x: 0, y: 0 },
                        width,
                        height,
                    })
                } else {
                    ui::clipped_region(args, width, height)
                };
                if let Some(rect) = rect {
                    let is_hd = self.is_hd_image(buffer);
                    let mut flushed_hd = false;
                    if is_hd {
                        let profile = self
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::UnsupportedClassOperation)?;
                        let ui = profile
                            .ui
                            .as_mut()
                            .ok_or(ExecutionError::UnsupportedClassOperation)?;
                        let painting = ui.is_painting();
                        if let Some(screen) = profile
                            .renderer_3d
                            .as_deref_mut()
                            .and_then(|renderer| renderer.resident_screen())
                        {
                            ui.flush_screen_layer(screen)?;
                            if screen
                                .flush_hd_game_buffer(&ui.screen, buffer.0, rect, painting)
                                .map_err(ExecutionError::from)?
                            {
                                ui.mark_screen_rendered();
                                if !painting {
                                    ui.publish_raster(profile.renderer_3d.as_deref_mut())?;
                                }
                                flushed_hd = true;
                            }
                        }
                    }
                    if !flushed_hd {
                        self.sync_hd_image_for_read(buffer)?;
                        let (_, image_slot) = crate::profile::vm::profile_handle(
                            &heap_object(&self.objects, buffer)
                                .ok_or(ExecutionError::InvalidHeapState)?
                                .body,
                        )
                        .filter(|(tag, _)| *tag == crate::profile::vm::TAG_IMAGE)
                        .ok_or(ExecutionError::InvalidHeapState)?;
                        let profile = self
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::UnsupportedClassOperation)?;
                        let Some(image) = profile.arena.image(image_slot) else {
                            return Err(ExecutionError::InvalidHeapState.into());
                        };
                        let ui = profile
                            .ui
                            .as_mut()
                            .ok_or(ExecutionError::UnsupportedClassOperation)?;
                        let painting = ui.is_painting();
                        if let Some(screen) = profile
                            .renderer_3d
                            .as_deref_mut()
                            .and_then(|renderer| renderer.resident_screen())
                        {
                            ui.flush_screen_layer(screen)?;
                            screen
                                .flush_game_buffer(&ui.screen, image.surface(), rect, painting)
                                .map_err(ExecutionError::from)?;
                            ui.mark_screen_rendered();
                            if !painting {
                                ui.publish_raster(profile.renderer_3d.as_deref_mut())?;
                            }
                        } else {
                            ui.screen.blit(image.surface(), rect, rect.origin);
                            ui.raster.generation = ui.raster.generation.wrapping_add(1);
                        }
                        if painting && !ui.raster.published_gpu {
                            if let Some(presented) = &mut ui.last_completed_screen {
                                presented.blit(image.surface(), rect, rect.origin);
                            }
                        }
                    }
                }
                Ok(None)
            }
            GameCanvasCall::Paint => self.call_lcdui(
                LcduiCall::DrawImage,
                &[
                    args[1],
                    Value::Object(buffer),
                    Value::Int(0),
                    Value::Int(0),
                    Value::Int(20),
                ],
                context_id,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_aliases_keep_the_action_down_until_both_are_released() {
        let mut game = GameCanvasState {
            buffer: ObjectId(1),
            suppress: false,
            held: 0,
            latched: 0,
        };
        game.note_key(true, -5);
        game.note_key(true, 53);
        game.note_key(false, -5);
        assert_eq!(game.poll_keys(), 0x100);
        game.note_key(false, 53);
        assert_eq!(game.poll_keys(), 0);
        game.note_key(true, -5);
        game.clear_keys();
        assert_eq!(game.poll_keys(), 0);

        // Siemens profile maps -26 to FIRE (action 8 -> bit 0x100) and -59 to UP (action 1 -> bit 0x002).
        game.note_key_for(DeviceProfile::Siemens, true, -26);
        game.note_key_for(DeviceProfile::Siemens, true, -59);
        assert_eq!(game.poll_keys(), (1 << 8) | (1 << 1));
        game.note_key_for(DeviceProfile::Siemens, false, -26);
        game.note_key_for(DeviceProfile::Siemens, false, -59);
        assert_eq!(game.poll_keys(), 0);
    }
}
