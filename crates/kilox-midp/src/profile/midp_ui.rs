// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 LCDUI, Canvas, GameCanvas, Form, Alert, List, Command, Font,
//! Nokia touch, and 2D screen rasterizer execution bindings.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(super) mod alert;
pub(crate) mod choice;
pub(super) mod command;
pub(super) mod font;
pub(super) mod form;
pub(super) mod form_binding;
pub(super) mod form_items;
pub(crate) mod form_render;
pub(super) mod game_canvas;
pub(super) mod game_canvas_binding;
pub(super) mod image_stream;
pub(super) mod lcdui;
pub(crate) mod list;
pub(super) mod nokia_touch;
pub(super) mod nokia_ui;
pub(super) mod screen_raster;
pub(crate) mod text_field_value;
pub(super) mod ui;

pub use choice::ChoiceGroupKind;
pub(super) use command::{CommandCall, CommandConstructor};
pub(super) use game_canvas_binding::GameCanvasCall;
pub(super) use lcdui::{is_lcdui_object_class, LcduiCall};
pub use ui::{
    DisplayChoiceElement, DisplayChoiceGroup, DisplayCommand, DisplayList, DisplayListKind,
    DisplayTextField,
};

use super::vm::{ClassId, NativeFault, SessionServiceHandler, Value};

/// Dispatches MIDP 2.0 `Display.vibrate(int)` and `Display.flashBacklight(int)`
/// to an optional host [`kilox_host::DeviceFeedback`] adapter.
pub(super) fn invoke_display_feedback(
    vibrate: bool,
    duration: i32,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    if duration < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) else {
        return Ok(Some(Value::Int(0)));
    };
    let duration_ms = duration as u64;
    let handled = if vibrate {
        if duration_ms == 0 {
            feedback.stop_vibra();
            true
        } else {
            feedback.start_vibra(100, duration_ms)
        }
    } else {
        feedback.flash_lights(duration_ms);
        true
    };
    Ok(Some(Value::Int(i32::from(handled))))
}

#[cfg(test)]
mod feedback_tests {
    use std::sync::Mutex;

    use kilox_host::DeviceFeedback;

    use super::super::vm::{ExecutionError, SessionCallOutcome, SessionService};
    use super::*;

    struct MockFeedback {
        allow_vibra: bool,
        events: Mutex<Vec<(&'static str, u8, u64)>>,
    }

    impl DeviceFeedback for MockFeedback {
        fn flash_lights(&self, duration_ms: u64) {
            if let Ok(mut log) = self.events.lock() {
                log.push(("flash", 0, duration_ms));
            }
        }

        fn start_vibra(&self, frequency: u8, duration_ms: u64) -> bool {
            if let Ok(mut log) = self.events.lock() {
                log.push(("vibra", frequency, duration_ms));
            }
            self.allow_vibra
        }

        fn stop_vibra(&self) {
            if let Ok(mut log) = self.events.lock() {
                log.push(("stop", 0, 0));
            }
        }
    }

    struct MockServices(MockFeedback);

    impl SessionServiceHandler for MockServices {
        fn now_nanos(&self) -> u64 {
            0
        }

        fn call(
            &mut self,
            _service: SessionService,
            _arguments: [i32; 3],
        ) -> Result<SessionCallOutcome, ExecutionError> {
            Err(ExecutionError::UnsupportedClassOperation)
        }

        fn device_feedback(&self) -> Option<&dyn DeviceFeedback> {
            Some(&self.0)
        }
    }

    #[test]
    fn display_feedback_validates_negative_and_returns_false_without_host_adapter() {
        assert!(matches!(
            invoke_display_feedback(true, -1, None),
            Err(NativeFault::Guest(ClassId::IllegalArgumentException))
        ));
        assert!(matches!(
            invoke_display_feedback(false, -5, None),
            Err(NativeFault::Guest(ClassId::IllegalArgumentException))
        ));
        assert!(matches!(
            invoke_display_feedback(true, 200, None),
            Ok(Some(Value::Int(0)))
        ));
        assert!(matches!(
            invoke_display_feedback(false, 200, None),
            Ok(Some(Value::Int(0)))
        ));
    }

    #[test]
    fn display_feedback_forwards_vibrate_stop_and_flash_to_host_adapter() {
        let services = MockServices(MockFeedback {
            allow_vibra: true,
            events: Mutex::new(Vec::new()),
        });
        assert!(matches!(
            invoke_display_feedback(true, 250, Some(&services)),
            Ok(Some(Value::Int(1)))
        ));
        assert!(matches!(
            invoke_display_feedback(true, 0, Some(&services)),
            Ok(Some(Value::Int(1)))
        ));
        assert!(matches!(
            invoke_display_feedback(false, 400, Some(&services)),
            Ok(Some(Value::Int(1)))
        ));
        let events = services.0.events.lock().unwrap().clone();
        assert_eq!(
            events,
            vec![("vibra", 100, 250), ("stop", 0, 0), ("flash", 0, 400)]
        );

        let rejected = MockServices(MockFeedback {
            allow_vibra: false,
            events: Mutex::new(Vec::new()),
        });
        assert!(matches!(
            invoke_display_feedback(true, 100, Some(&rejected)),
            Ok(Some(Value::Int(0)))
        ));
    }
}
