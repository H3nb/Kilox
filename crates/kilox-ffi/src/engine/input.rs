// SPDX-License-Identifier: MPL-2.0
use super::KiloxEngine;
use crate::{FfiError, MidletError, PointerAction};
use kilox::execution::{midp::*, SchedulerActivationError};
use kilox_host::{KeyInput, MultiPointerInput, Point, PointerInput, TimedInput};
impl KiloxEngine {
    /// Enqueues a logical J2ME key press or release at the current virtual clock instant.
    pub fn send_key(&mut self, key_code: i32, pressed: bool) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let key = if pressed {
            KeyInput::Pressed(key_code)
        } else {
            KeyInput::Released(key_code)
        };
        self.runtime
            .enqueue_input(TimedInput { at_nanos: now, key })
            .map_err(FfiError::Timeline)
    }

    /// Enqueues a host repeat for a key that is still held.
    pub fn send_key_repeat(&mut self, key_code: i32) -> Result<(), FfiError> {
        let at_nanos = self.runtime.session().timeline().now_nanos();
        self.runtime
            .enqueue_input(TimedInput {
                at_nanos,
                key: KeyInput::Repeated(key_code),
            })
            .map_err(FfiError::Timeline)
    }

    /// Activates a command on the foreground screen by zero-based visible slot.
    /// Returns `false` when there is no matching command that can be dispatched.
    pub fn activate_visible_command(&mut self, slot: usize) -> Result<bool, FfiError> {
        let scheduler = self.runtime.session().scheduler();
        let Some(displayable) = scheduler.current_displayable() else {
            return Ok(false);
        };
        let Some(command) = scheduler
            .visible_commands()
            .nth(slot)
            .map(|command| command.handle)
        else {
            return Ok(false);
        };
        match self.runtime.activate_command(displayable, command) {
            Ok(()) => Ok(true),
            Err(MidletError::Activation(SchedulerActivationError::InvalidContext)) => Ok(false),
            Err(error) => Err(FfiError::Midlet(error)),
        }
    }

    /// Enqueues a logical pointer press, drag, or release at `(x, y)`.
    pub fn send_pointer(&mut self, x: i32, y: i32, action: PointerAction) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let point = Point { x, y };
        let pointer = match action {
            PointerAction::Pressed => PointerInput::Pressed(point),
            PointerAction::Dragged => PointerInput::Dragged(point),
            PointerAction::Released => PointerInput::Released(point),
        };
        self.runtime
            .enqueue_pointer(now, pointer)
            .map_err(FfiError::Timeline)
    }

    /// Enqueues a logical multi-touch pointer transition for `pointer_id` at `(x, y)`.
    ///
    /// Pointer `0` also drives standard MIDP `Canvas.pointer*` callbacks, while all
    /// pointers drive Nokia `MultipointTouch` and `GestureRegistrationManager` on
    /// `DeviceProfile::NokiaTouch`.
    pub fn send_multi_pointer(
        &mut self,
        pointer_id: i32,
        x: i32,
        y: i32,
        action: PointerAction,
    ) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let point = Point { x, y };
        let pointer = match action {
            PointerAction::Pressed => PointerInput::Pressed(point),
            PointerAction::Dragged => PointerInput::Dragged(point),
            PointerAction::Released => PointerInput::Released(point),
        };
        self.runtime
            .enqueue_multi_pointer(
                now,
                MultiPointerInput {
                    pointer_id,
                    pointer,
                },
            )
            .map_err(FfiError::Timeline)
    }
}
