// SPDX-License-Identifier: GPL-3.0-only
//! Nokia UI 1.6–2.0 multipoint touch and gesture callback dispatch.

use super::ui;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    enqueue_bundle_method, resolve_symbolic_method, BundleMethodQueue, ExecutionError, IntProgram,
    ObjectId, PrepareError, SchedulerActivationError, SchedulerMachine, Value, MAX_THREADS,
};
use kilox_host::PointerInput;

const NOKIA_TOUCH_DISPATCHER: &[u8] = b"com/nokia/mid/ui/NokiaTouchDispatcher";
const DISPATCH_POINTER: (&[u8], &[u8]) = (b"dispatchPointer", b"(Ljava/lang/Object;IIIIJ)V");
const DISPATCH_TICK: (&[u8], &[u8]) = (b"tick", b"(J)V");
const MULTIPOINT_LISTENER: &[u8] = b"com/nokia/mid/ui/multipointtouch/MultipointTouchListener";
const POINTERS_CHANGED: (&[u8], &[u8]) = (b"pointersChanged", b"([I)V");
const GESTURE_LISTENER: &[u8] = b"com/nokia/mid/ui/gestures/GestureListener";
const GESTURE_ACTION: (&[u8], &[u8]) = (
    b"gestureAction",
    b"(Ljava/lang/Object;Lcom/nokia/mid/ui/gestures/GestureInteractiveZone;Lcom/nokia/mid/ui/gestures/GestureEvent;)V",
);
const GESTURE_SINK: &[u8] = b"com/nokia/mid/ui/NokiaGestureSink";
const SINK_ON_POINTER: (&[u8], &[u8]) = (b"onPointer", b"(Ljava/lang/Object;IIIIJ)V");
const SINK_ON_TICK: (&[u8], &[u8]) = (b"onTick", b"(J)V");

pub(super) const NOKIA_TOUCH_EVENT: u8 = 15;
pub(super) const NOKIA_TOUCH_TICK_EVENT: u8 = 16;

pub(crate) fn prepare_dispatcher(
    queue: &mut BundleMethodQueue<'_, '_>,
) -> Result<(), PrepareError> {
    let Some(dispatcher) = queue.environment.id_for_name(NOKIA_TOUCH_DISPATCHER) else {
        return Ok(());
    };
    if let Some((owner, index)) = resolve_symbolic_method(
        queue.environment,
        dispatcher,
        DISPATCH_POINTER.0,
        DISPATCH_POINTER.1,
    ) {
        enqueue_bundle_method(owner, index, queue, 0)?;
    }
    if let Some((owner, index)) = resolve_symbolic_method(
        queue.environment,
        dispatcher,
        DISPATCH_TICK.0,
        DISPATCH_TICK.1,
    ) {
        enqueue_bundle_method(owner, index, queue, 0)?;
    }
    if let Some(sink) = queue.environment.id_for_name(GESTURE_SINK) {
        ui::prepare_listeners(queue, sink, SINK_ON_POINTER)?;
        ui::prepare_listeners(queue, sink, SINK_ON_TICK)?;
    }
    if let Some(listener) = queue.environment.id_for_name(MULTIPOINT_LISTENER) {
        ui::prepare_listeners(queue, listener, POINTERS_CHANGED)?;
    }
    if let Some(listener) = queue.environment.id_for_name(GESTURE_LISTENER) {
        ui::prepare_listeners(queue, listener, GESTURE_ACTION)?;
    }
    Ok(())
}

fn find_static_method(program: &IntProgram, sig: (&[u8], &[u8])) -> Option<usize> {
    let owner = program
        .class_environment
        .id_for_name(NOKIA_TOUCH_DISPATCHER)?;
    program.methods.iter().position(|method| {
        method.is_static
            && method.owner == owner
            && method.name == sig.0
            && method.descriptor == sig.1
    })
}

pub(crate) trait TouchEventsExt {
    fn dispatch_nokia_touch(
        &mut self,
        ui: &mut ui::UiState,
        container: ObjectId,
        pointer_id: i32,
        pointer: PointerInput,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError>;
    fn dispatch_nokia_touch_tick(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError>;
}

impl TouchEventsExt for SchedulerMachine {
    fn dispatch_nokia_touch(
        &mut self,
        ui: &mut ui::UiState,
        container: ObjectId,
        pointer_id: i32,
        pointer: PointerInput,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError> {
        let Some(method) = find_static_method(&self.engine.program, DISPATCH_POINTER) else {
            return Ok(false);
        };
        // Nokia MultipointTouch constants: PRESSED = 1, RELEASED = 2, DRAGGED = 3.
        let (state, point) = match pointer {
            PointerInput::Pressed(point) => (1, point),
            PointerInput::Released(point) => (2, point),
            PointerInput::Dragged(point) => (3, point),
            _ => return Ok(false),
        };
        if self.failure.is_some() {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        if self.contexts.len() == MAX_THREADS {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        let now_ms = (now_nanos / 1_000_000) as i64;
        let args = [
            Value::Object(container),
            Value::Int(pointer_id),
            Value::Int(state),
            Value::Int(point.x),
            Value::Int(point.y),
            Value::Long(now_ms),
        ];
        let context = self
            .prepare_activation(method, None, &args)
            .map_err(|err| match err {
                SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                _ => ExecutionError::UnsupportedClassOperation,
            })?;
        let id = context.id;
        self.contexts.push(context);
        self.enqueue_activation(id);
        ui.active = Some(ui::UiActivation {
            context: id,
            displayable: container,
            kind: NOKIA_TOUCH_EVENT,
            graphics: None,
            delivery: None,
        });
        Ok(true)
    }

    fn dispatch_nokia_touch_tick(
        &mut self,
        ui: &mut ui::UiState,
        displayable: ObjectId,
        now_nanos: u64,
    ) -> Result<bool, ExecutionError> {
        let Some(method) = find_static_method(&self.engine.program, DISPATCH_TICK) else {
            return Ok(false);
        };
        if self.failure.is_some() {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        if self.contexts.len() == MAX_THREADS {
            return Err(ExecutionError::UnsupportedClassOperation);
        }
        let now_ms = (now_nanos / 1_000_000) as i64;
        let args = [Value::Long(now_ms)];
        let context = self
            .prepare_activation(method, None, &args)
            .map_err(|err| match err {
                SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                _ => ExecutionError::UnsupportedClassOperation,
            })?;
        let id = context.id;
        self.contexts.push(context);
        self.enqueue_activation(id);
        ui.active = Some(ui::UiActivation {
            context: id,
            displayable,
            kind: NOKIA_TOUCH_TICK_EVENT,
            graphics: None,
            delivery: None,
        });
        Ok(true)
    }
}
