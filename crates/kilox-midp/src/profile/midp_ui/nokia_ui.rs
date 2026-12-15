// SPDX-License-Identifier: GPL-3.0-only
//! Nokia UI 1.6 `DisplayStateListener` and `OrientationListener` callback dispatch.

use super::ui;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    enqueue_bundle_method, resolve_symbolic_method, BundleMethodQueue, ExecutionError, IntProgram,
    ObjectId, PrepareError, SchedulerActivationError, SchedulerMachine, SessionServiceHandler,
    Value, MAX_THREADS,
};
use kilox_host::{InputEvent, KeyInput, PointerInput};

const LCDUI_UTILS: &[u8] = b"com/nokia/mid/ui/lcdui/LCDUIUtils";
const DISPATCH_DISPLAY_STATE: (&[u8], &[u8]) = (
    b"dispatchDisplayState",
    b"(Ljavax/microedition/lcdui/Display;Z)V",
);
const DISPLAY_STATE_LISTENER: &[u8] = b"com/nokia/mid/ui/lcdui/DisplayStateListener";
const DISPLAY_ACTIVE: (&[u8], &[u8]) = (b"displayActive", b"(Ljavax/microedition/lcdui/Display;)V");
const DISPLAY_INACTIVE: (&[u8], &[u8]) =
    (b"displayInactive", b"(Ljavax/microedition/lcdui/Display;)V");

const ORIENTATION_CLASS: &[u8] = b"com/nokia/mid/ui/orientation/Orientation";
const DISPATCH_ORIENTATION: (&[u8], &[u8]) = (b"dispatchOrientationChanged", b"(I)V");
const ORIENTATION_LISTENER: &[u8] = b"com/nokia/mid/ui/orientation/OrientationListener";
const DISPLAY_ORIENTATION_CHANGED: (&[u8], &[u8]) = (b"displayOrientationChanged", b"(I)V");

const FRAME_ANIMATOR_CLASS: &[u8] = b"com/nokia/mid/ui/frameanimator/FrameAnimator";
const DISPATCH_FRAME_ANIMATOR_TICK: (&[u8], &[u8]) = (b"dispatchTick", b"(J)V");
const FRAME_ANIMATOR_LISTENER: &[u8] = b"com/nokia/mid/ui/frameanimator/FrameAnimatorListener";
const FRAME_ANIMATOR_ANIMATE: (&[u8], &[u8]) = (
    b"animate",
    b"(Lcom/nokia/mid/ui/frameanimator/FrameAnimator;IISSSZ)V",
);

const CANVAS_ITEM_REGISTRY: &[u8] = b"com/nokia/mid/ui/CanvasItemRegistry";
const PAINT_OVERLAYS: (&[u8], &[u8]) = (
    b"paintOverlays",
    b"(Ljava/lang/Object;Ljavax/microedition/lcdui/Graphics;)V",
);
const DISPATCH_OVERLAY_POINTER: (&[u8], &[u8]) = (b"dispatchPointer", b"(Ljava/lang/Object;III)Z");
const DISPATCH_OVERLAY_KEY: (&[u8], &[u8]) = (b"dispatchKey", b"(Ljava/lang/Object;II)Z");
const ON_PARENT_VISIBILITY: (&[u8], &[u8]) =
    (b"onParentVisibilityChanged", b"(Ljava/lang/Object;Z)V");

const KEYBOARD_VISIBILITY_LISTENER: &[u8] = b"com/nokia/mid/ui/KeyboardVisibilityListener";
const KEYBOARD_SHOW_NOTIFY: (&[u8], &[u8]) = (b"showNotify", b"(I)V");
const KEYBOARD_HIDE_NOTIFY: (&[u8], &[u8]) = (b"hideNotify", b"(I)V");

const TEXT_EDITOR_LISTENER: &[u8] = b"com/nokia/mid/ui/TextEditorListener";
const TEXT_EDITOR_INPUT_ACTION: (&[u8], &[u8]) =
    (b"inputAction", b"(Lcom/nokia/mid/ui/TextEditor;I)V");

const ELEMENT_LISTENER: &[u8] = b"com/nokia/mid/ui/ElementListener";
const ELEMENT_SELECTED: (&[u8], &[u8]) = (
    b"notifyElementSelected",
    b"(Lcom/nokia/mid/ui/CategoryBar;I)V",
);
const INVOCATION_LISTENER: &[u8] = b"com/nokia/mid/midlet/InvocationListener";
const ON_ARGS_UPDATED: (&[u8], &[u8]) = (b"onArgsUpdated", b"()V");

const NOKIA_DISPLAY_STATE_EVENT: u8 = 17;
const NOKIA_ORIENTATION_EVENT: u8 = 18;
const NOKIA_FRAME_ANIMATOR_EVENT: u8 = 19;
pub(crate) const NOKIA_OVERLAY_PAINT_EVENT: u8 = 20;
pub(crate) const NOKIA_OVERLAY_INPUT_EVENT: u8 = 21;
const NOKIA_OVERLAY_VISIBILITY_EVENT: u8 = 22;

pub(crate) fn prepare_dispatcher(
    queue: &mut BundleMethodQueue<'_, '_>,
) -> Result<(), PrepareError> {
    if let Some(utils) = queue.environment.id_for_name(LCDUI_UTILS) {
        if let Some((owner, index)) = resolve_symbolic_method(
            queue.environment,
            utils,
            DISPATCH_DISPLAY_STATE.0,
            DISPATCH_DISPLAY_STATE.1,
        ) {
            enqueue_bundle_method(owner, index, queue, 0)?;
        }
    }
    if let Some(listener) = queue.environment.id_for_name(DISPLAY_STATE_LISTENER) {
        ui::prepare_listeners(queue, listener, DISPLAY_ACTIVE)?;
        ui::prepare_listeners(queue, listener, DISPLAY_INACTIVE)?;
    }
    if let Some(orientation) = queue.environment.id_for_name(ORIENTATION_CLASS) {
        if let Some((owner, index)) = resolve_symbolic_method(
            queue.environment,
            orientation,
            DISPATCH_ORIENTATION.0,
            DISPATCH_ORIENTATION.1,
        ) {
            enqueue_bundle_method(owner, index, queue, 0)?;
        }
    }
    if let Some(listener) = queue.environment.id_for_name(ORIENTATION_LISTENER) {
        ui::prepare_listeners(queue, listener, DISPLAY_ORIENTATION_CHANGED)?;
    }
    if let Some(animator) = queue.environment.id_for_name(FRAME_ANIMATOR_CLASS) {
        if let Some((owner, index)) = resolve_symbolic_method(
            queue.environment,
            animator,
            DISPATCH_FRAME_ANIMATOR_TICK.0,
            DISPATCH_FRAME_ANIMATOR_TICK.1,
        ) {
            enqueue_bundle_method(owner, index, queue, 0)?;
        }
    }
    if let Some(listener) = queue.environment.id_for_name(FRAME_ANIMATOR_LISTENER) {
        ui::prepare_listeners(queue, listener, FRAME_ANIMATOR_ANIMATE)?;
    }
    if let Some(registry) = queue.environment.id_for_name(CANVAS_ITEM_REGISTRY) {
        for sig in [
            PAINT_OVERLAYS,
            DISPATCH_OVERLAY_POINTER,
            DISPATCH_OVERLAY_KEY,
            ON_PARENT_VISIBILITY,
        ] {
            if let Some((owner, index)) =
                resolve_symbolic_method(queue.environment, registry, sig.0, sig.1)
            {
                enqueue_bundle_method(owner, index, queue, 0)?;
            }
        }
    }
    if let Some(listener) = queue.environment.id_for_name(KEYBOARD_VISIBILITY_LISTENER) {
        ui::prepare_listeners(queue, listener, KEYBOARD_SHOW_NOTIFY)?;
        ui::prepare_listeners(queue, listener, KEYBOARD_HIDE_NOTIFY)?;
    }
    if let Some(listener) = queue.environment.id_for_name(TEXT_EDITOR_LISTENER) {
        ui::prepare_listeners(queue, listener, TEXT_EDITOR_INPUT_ACTION)?;
    }
    if let Some(listener) = queue.environment.id_for_name(ELEMENT_LISTENER) {
        ui::prepare_listeners(queue, listener, ELEMENT_SELECTED)?;
    }
    if let Some(listener) = queue.environment.id_for_name(INVOCATION_LISTENER) {
        ui::prepare_listeners(queue, listener, ON_ARGS_UPDATED)?;
    }
    Ok(())
}

fn find_static_method(
    program: &IntProgram,
    class_name: &[u8],
    sig: (&[u8], &[u8]),
) -> Option<usize> {
    let owner = program.class_environment.id_for_name(class_name)?;
    program.methods.iter().position(|method| {
        method.is_static
            && method.owner == owner
            && method.name == sig.0
            && method.descriptor == sig.1
    })
}

fn spawn_static_ui_callback_inner(
    scheduler: &mut SchedulerMachine,
    ui: &mut ui::UiState,
    method: usize,
    displayable: ObjectId,
    kind: u8,
    graphics: Option<ObjectId>,
    args: &[Value],
) -> Result<u64, ExecutionError> {
    if scheduler.failure.is_some() || scheduler.contexts.len() == MAX_THREADS {
        return Err(ExecutionError::UnsupportedClassOperation);
    }
    let context = scheduler
        .prepare_activation(method, None, args)
        .map_err(|err| match err {
            SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
            _ => ExecutionError::UnsupportedClassOperation,
        })?;
    let id = context.id;
    scheduler.contexts.push(context);
    scheduler.enqueue_activation(id);
    ui.active = Some(ui::UiActivation {
        context: id,
        displayable,
        kind,
        graphics,
        delivery: None,
    });
    scheduler.promote_ready_context(id);
    Ok(id)
}

fn spawn_static_ui_callback(
    scheduler: &mut SchedulerMachine,
    ui: &mut ui::UiState,
    method: usize,
    displayable: ObjectId,
    kind: u8,
    args: &[Value],
) -> Result<(), ExecutionError> {
    let _ = spawn_static_ui_callback_inner(scheduler, ui, method, displayable, kind, None, args)?;
    Ok(())
}

pub(crate) fn is_valid_overlay_terminal(
    kind: u8,
    terminal: &crate::profile::vm::SchedulerTerminalOutcome,
) -> bool {
    kind == NOKIA_OVERLAY_INPUT_EVENT
        && matches!(
            terminal,
            crate::profile::vm::SchedulerTerminalOutcome::Returned(_)
        )
}

pub(crate) fn finish_overlay_input_terminal(
    kind: u8,
    terminal: &crate::profile::vm::SchedulerTerminalOutcome,
    handler: &mut dyn SessionServiceHandler,
    completed_input: &mut bool,
    completed_overlay_input: &mut bool,
) {
    if kind != NOKIA_OVERLAY_INPUT_EVENT {
        return;
    }
    if matches!(terminal, crate::profile::vm::SchedulerTerminalOutcome::Returned(v) if *v != 0) {
        handler.consume_ui_input();
        *completed_input = true;
    } else {
        *completed_overlay_input = true;
    }
}

pub(crate) trait NokiaUiEventsExt {
    fn pump_nokia_orientation(&mut self, ui: &mut ui::UiState) -> Result<bool, ExecutionError>;
    fn pump_nokia_display_state(&mut self, ui: &mut ui::UiState) -> Result<bool, ExecutionError>;
    fn pump_nokia_frame_animator(
        &mut self,
        ui: &mut ui::UiState,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError>;
    fn start_nokia_overlay_paint(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        graphics: ObjectId,
    ) -> Result<Option<u64>, ExecutionError>;
    fn maybe_start_nokia_overlay_paint(
        &mut self,
        ui: &mut ui::UiState,
        active: ui::UiActivation,
    ) -> Result<bool, ExecutionError>;
    fn maybe_notify_nokia_overlay_visibility(
        &mut self,
        ui: &mut ui::UiState,
        active: ui::UiActivation,
    ) -> Result<bool, ExecutionError>;
    fn dispatch_nokia_overlay_canvas_event(
        &mut self,
        ui: &mut ui::UiState,
        canvas: ObjectId,
        event: InputEvent,
        handler: &dyn SessionServiceHandler,
    ) -> Result<bool, ExecutionError>;
    fn dispatch_nokia_overlay_pointer(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        pointer: PointerInput,
    ) -> Result<bool, ExecutionError>;
    fn dispatch_nokia_overlay_key(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        key: KeyInput,
        profile: crate::session::DeviceProfile,
    ) -> Result<bool, ExecutionError>;
    fn dispatch_nokia_overlay_visibility(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        shown: bool,
    ) -> Result<bool, ExecutionError>;
}

impl NokiaUiEventsExt for SchedulerMachine {
    fn pump_nokia_orientation(&mut self, ui: &mut ui::UiState) -> Result<bool, ExecutionError> {
        let Some(orientation) = ui.pending_orientation_event.take() else {
            return Ok(false);
        };
        let Some(method) = find_static_method(
            &self.engine.program,
            ORIENTATION_CLASS,
            DISPATCH_ORIENTATION,
        ) else {
            return Ok(false);
        };
        let Some(displayable) = ui.current.or(ui.display).or_else(|| {
            self.launch_receiver()
                .and_then(|handle| self.engine.resolve_host_handle(handle))
        }) else {
            return Ok(false);
        };
        let args = [Value::Int(i32::from(orientation))];
        spawn_static_ui_callback(
            self,
            ui,
            method,
            displayable,
            NOKIA_ORIENTATION_EVENT,
            &args,
        )?;
        Ok(true)
    }

    fn pump_nokia_display_state(&mut self, ui: &mut ui::UiState) -> Result<bool, ExecutionError> {
        let now_active = ui.foreground && ui.current.is_some();
        if now_active == ui.display_state_active {
            return Ok(false);
        }
        ui.display_state_active = now_active;
        let Some(display) = ui.display else {
            return Ok(false);
        };
        let Some(method) =
            find_static_method(&self.engine.program, LCDUI_UTILS, DISPATCH_DISPLAY_STATE)
        else {
            return Ok(false);
        };
        let args = [Value::Object(display), Value::Int(i32::from(now_active))];
        spawn_static_ui_callback(self, ui, method, display, NOKIA_DISPLAY_STATE_EVENT, &args)?;
        Ok(true)
    }

    fn pump_nokia_frame_animator(
        &mut self,
        ui: &mut ui::UiState,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError> {
        let Some(deadline) = ui.frame_animator_next_tick_nanos else {
            return Ok(false);
        };
        if now_nanos < deadline {
            return Ok(false);
        }
        ui.frame_animator_next_tick_nanos = None;
        let Some(method) = find_static_method(
            &self.engine.program,
            FRAME_ANIMATOR_CLASS,
            DISPATCH_FRAME_ANIMATOR_TICK,
        ) else {
            return Ok(false);
        };
        let Some(displayable) = ui.current.or(ui.display).or_else(|| {
            self.launch_receiver()
                .and_then(|handle| self.engine.resolve_host_handle(handle))
        }) else {
            return Ok(false);
        };
        let now_ms = (now_nanos / 1_000_000) as i64;
        let args = [Value::Long(now_ms)];
        spawn_static_ui_callback(
            self,
            ui,
            method,
            displayable,
            NOKIA_FRAME_ANIMATOR_EVENT,
            &args,
        )?;
        Ok(true)
    }

    fn start_nokia_overlay_paint(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        graphics: ObjectId,
    ) -> Result<Option<u64>, ExecutionError> {
        let Some(method) =
            find_static_method(&self.engine.program, CANVAS_ITEM_REGISTRY, PAINT_OVERLAYS)
        else {
            return Ok(None);
        };
        let args = [Value::Object(parent), Value::Object(graphics)];
        let id = spawn_static_ui_callback_inner(
            self,
            ui,
            method,
            displayable,
            NOKIA_OVERLAY_PAINT_EVENT,
            Some(graphics),
            &args,
        )?;
        Ok(Some(id))
    }

    fn maybe_start_nokia_overlay_paint(
        &mut self,
        ui: &mut ui::UiState,
        active: ui::UiActivation,
    ) -> Result<bool, ExecutionError> {
        if !ui.nokia_overlays_active || !matches!(active.kind, 2 | ui::CUSTOM_ITEM_PAINT_EVENT) {
            return Ok(false);
        }
        let Some(graphics) = active.graphics else {
            return Ok(false);
        };
        let parent = if active.kind == ui::CUSTOM_ITEM_PAINT_EVENT {
            active.delivery.map_or(active.displayable, |d| d.receiver)
        } else {
            active.displayable
        };
        let Some(overlay_ctx) =
            self.start_nokia_overlay_paint(ui, active.displayable, parent, graphics)?
        else {
            return Ok(false);
        };
        if let Some(batch) = ui
            .service_batches
            .last_mut()
            .filter(|batch| batch.paint_context == active.context)
        {
            batch.paint_context = overlay_ctx;
        }
        Ok(true)
    }

    fn maybe_notify_nokia_overlay_visibility(
        &mut self,
        ui: &mut ui::UiState,
        active: ui::UiActivation,
    ) -> Result<bool, ExecutionError> {
        if !ui.nokia_overlays_active || !matches!(active.kind, 1 | 5) {
            return Ok(false);
        }
        self.dispatch_nokia_overlay_visibility(
            ui,
            active.displayable,
            active.displayable,
            active.kind == 1,
        )
    }

    fn dispatch_nokia_overlay_canvas_event(
        &mut self,
        ui: &mut ui::UiState,
        canvas: ObjectId,
        event: InputEvent,
        handler: &dyn SessionServiceHandler,
    ) -> Result<bool, ExecutionError> {
        match event {
            InputEvent::Pointer(pointer) if handler.pointer_supported() => {
                self.dispatch_nokia_overlay_pointer(ui, canvas, canvas, pointer)
            }
            InputEvent::MultiPointer(mp) if handler.pointer_supported() && mp.pointer_id == 0 => {
                self.dispatch_nokia_overlay_pointer(ui, canvas, canvas, mp.pointer)
            }
            InputEvent::Key(key) => {
                let profile = crate::session::DeviceProfile::from_services(Some(handler));
                self.dispatch_nokia_overlay_key(ui, canvas, canvas, key, profile)
            }
            _ => Ok(false),
        }
    }

    fn dispatch_nokia_overlay_pointer(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        pointer: PointerInput,
    ) -> Result<bool, ExecutionError> {
        let (state, point) = match pointer {
            PointerInput::Pressed(point) => (1, point),
            PointerInput::Released(point) => (2, point),
            PointerInput::Dragged(point) => (3, point),
            _ => return Ok(false),
        };
        let Some(method) = find_static_method(
            &self.engine.program,
            CANVAS_ITEM_REGISTRY,
            DISPATCH_OVERLAY_POINTER,
        ) else {
            return Ok(false);
        };
        let args = [
            Value::Object(parent),
            Value::Int(state),
            Value::Int(point.x),
            Value::Int(point.y),
        ];
        spawn_static_ui_callback(
            self,
            ui,
            method,
            displayable,
            NOKIA_OVERLAY_INPUT_EVENT,
            &args,
        )?;
        Ok(true)
    }

    fn dispatch_nokia_overlay_key(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        key: KeyInput,
        profile: crate::session::DeviceProfile,
    ) -> Result<bool, ExecutionError> {
        let code = match key {
            KeyInput::Pressed(code) | KeyInput::Repeated(code) => code,
            _ => return Ok(false),
        };
        let Some(method) = find_static_method(
            &self.engine.program,
            CANVAS_ITEM_REGISTRY,
            DISPATCH_OVERLAY_KEY,
        ) else {
            return Ok(false);
        };
        let action = profile.game_action(code).unwrap_or(0);
        let args = [Value::Object(parent), Value::Int(code), Value::Int(action)];
        spawn_static_ui_callback(
            self,
            ui,
            method,
            displayable,
            NOKIA_OVERLAY_INPUT_EVENT,
            &args,
        )?;
        Ok(true)
    }

    fn dispatch_nokia_overlay_visibility(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        parent: ObjectId,
        shown: bool,
    ) -> Result<bool, ExecutionError> {
        let Some(method) = find_static_method(
            &self.engine.program,
            CANVAS_ITEM_REGISTRY,
            ON_PARENT_VISIBILITY,
        ) else {
            return Ok(false);
        };
        let args = [Value::Object(parent), Value::Int(i32::from(shown))];
        spawn_static_ui_callback(
            self,
            ui,
            method,
            displayable,
            NOKIA_OVERLAY_VISIBILITY_EVENT,
            &args,
        )?;
        Ok(true)
    }
}
