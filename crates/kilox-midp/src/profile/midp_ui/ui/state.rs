// SPDX-License-Identifier: MPL-2.0
use std::collections::VecDeque;

use super::super::{alert, form, form_render, game_canvas};
use super::displayable;
use super::CUSTOM_ITEM_PAINT_EVENT;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap_object, ClassEnvironment, ExecutionError, MidpObjectArena, ObjectBody, ObjectId,
    ObjectRecord, TAG_DISPLAY,
};
use crate::surface::{Point, Rect, Surface};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanvasState {
    pub id: ObjectId,
    pub(crate) reported_height: Option<u32>,
    pub(crate) full_screen: bool,
    pub shown: bool,
    pub dirty: Option<Rect>,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub game: Option<game_canvas::GameCanvasState>,
}

impl CanvasState {
    pub(crate) fn new(id: ObjectId) -> Self {
        Self {
            id,
            reported_height: None,
            full_screen: false,
            shown: false,
            dirty: None,
            commands: Vec::new(),
            listener: None,
            game: None,
        }
    }

    pub(crate) fn dimensions(&self, display: (u32, u32)) -> (u32, u32) {
        let (width, height) = display;
        let content_height = if self.full_screen || self.commands.is_empty() {
            height
        } else {
            normal_height(height)
        };
        (width, content_height)
    }

    pub(super) fn repaint_all(&mut self, display: (u32, u32)) {
        let (width, height) = self.dimensions(display);
        self.dirty = Some(Rect {
            origin: Point { x: 0, y: 0 },
            width,
            height,
        });
    }
}

fn normal_height(display_height: u32) -> u32 {
    let row = form_render::canvas_command_row_height();
    if display_height > row {
        display_height - row
    } else {
        display_height
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScreenState {
    pub id: ObjectId,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub scroll: u32,
    pub dirty: bool,
    pub painted_key: Option<displayable::ScreenPaintKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiState {
    pub screen: Surface,
    pub(crate) raster: super::super::screen_raster::ScreenRaster,
    // Host presentation cache, separate from the VM raster.
    pub(crate) last_completed_screen: Option<Surface>,
    pub display: Option<ObjectId>,
    pub current: Option<ObjectId>,
    pub pending: Option<Option<ObjectId>>,
    pub foreground: bool,
    pub desired_foreground: bool,
    pub started: bool,
    pub(crate) startup_polled_shown: bool,
    pub canvases: Vec<CanvasState>,
    pub screens: Vec<ScreenState>,
    pub form_objects: Vec<ObjectId>,
    pub active: Option<UiActivation>,
    pub(crate) service_waiters: Vec<UiServiceWaiter>,
    pub(crate) service_batches: Vec<UiServiceBatch>,
    pub pending_alert_return: Option<ObjectId>,
    pub alert: Option<AlertPresentation>,
    pub nokia_gesture_deadline: Option<u64>,
    pub frame_animator_next_tick_nanos: Option<u64>,
    pub serial_runnables: VecDeque<ObjectId>,
    pub display_state_active: bool,
    pub orientation: u8,
    pub pending_orientation_event: Option<u8>,
    pub nokia_overlays_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AlertPresentation {
    pub return_to: Option<ObjectId>,
    pub(crate) timer: AlertTimer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlertTimer {
    Idle,
    Armed(u64),
    Modal,
    Fired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UiActivation {
    pub context: u64,
    pub displayable: ObjectId,
    pub kind: u8,
    pub graphics: Option<ObjectId>,
    pub delivery: Option<UiDelivery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UiServiceWaiter {
    pub(crate) context: u64,
    pub(crate) canvas: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiServiceBatch {
    pub(crate) paint_context: u64,
    pub(crate) parent: Option<UiActivation>,
    pub(crate) waiters: Vec<UiServiceWaiter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UiDelivery {
    pub receiver: ObjectId,
    pub argument: ObjectId,
}

impl UiState {
    pub(crate) fn new(screen: Surface) -> Self {
        let (width, height) = screen.dimensions();
        let orientation = if width > height { 3 } else { 1 };
        Self {
            screen,
            last_completed_screen: None,
            raster: Default::default(),
            display: None,
            current: None,
            pending: None,
            foreground: false,
            desired_foreground: false,
            started: false,
            startup_polled_shown: false,
            canvases: Vec::new(),
            screens: Vec::new(),
            form_objects: Vec::new(),
            active: None,
            service_waiters: Vec::new(),
            service_batches: Vec::new(),
            pending_alert_return: None,
            alert: None,
            nokia_gesture_deadline: None,
            frame_animator_next_tick_nanos: None,
            serial_runnables: VecDeque::new(),
            display_state_active: false,
            orientation,
            pending_orientation_event: None,
            nokia_overlays_active: false,
        }
    }
    pub(crate) fn is_painting(&self) -> bool {
        self.active.is_some_and(|active| {
            active.kind == 2
                || active.kind == CUSTOM_ITEM_PAINT_EVENT
                || active.kind == super::super::nokia_ui::NOKIA_OVERLAY_PAINT_EVENT
        }) || self
            .service_batches
            .iter()
            .any(|batch| batch.parent.is_some_and(|parent| parent.kind == 2))
    }
    pub(crate) fn reset_alert_timer(&mut self, id: ObjectId) {
        if self.current == Some(id) {
            if let Some(alert) = &mut self.alert {
                alert.timer = AlertTimer::Idle;
            }
        }
    }

    pub(super) fn apply_pending_selection(
        &mut self,
        environment: &ClassEnvironment,
        objects: &[ObjectRecord],
    ) {
        if let Some(next) = self.pending.take() {
            let return_to = self.pending_alert_return.take();
            if let Some(id) = next {
                self.raster.selection = self.raster.selection.wrapping_add(1);
                self.current = Some(id);
                self.alert =
                    alert::is_alert(environment, objects, id).then_some(AlertPresentation {
                        return_to,
                        timer: AlertTimer::Idle,
                    });
            }
        }
    }

    pub(super) fn schedule_alert_return(&mut self) -> Result<(), ExecutionError> {
        let presentation = self.alert.ok_or(ExecutionError::InvalidHeapState)?;
        self.pending_alert_return = None;
        if let Some(next) = presentation.return_to {
            self.pending = Some(Some(next));
        } else {
            self.current = None;
            self.alert = None;
            self.foreground = false;
            self.raster.pending_cpu = true;
            self.screen.pixels_mut().fill(0xffff_ffff);
        }
        Ok(())
    }

    pub(super) fn knows_displayable(
        &self,
        environment: &ClassEnvironment,
        objects: &[ObjectRecord],
        arena: &MidpObjectArena,
        id: ObjectId,
    ) -> bool {
        self.canvas(id).is_some()
            || form::get(objects, arena, id).is_some()
            || displayable::is_screen_object(environment, objects, id)
    }

    pub(super) fn can_show(
        &self,
        objects: &[ObjectRecord],
        arena: &MidpObjectArena,
        target: ObjectId,
    ) -> bool {
        self.display
            .and_then(|id| heap_object(objects, id))
            .and_then(|object| match object.body {
                ObjectBody::ProfileHandle {
                    tag: TAG_DISPLAY,
                    slot,
                } => arena
                    .display(slot)
                    .and_then(|display| heap_object(objects, display.midlet)),
                _ => None,
            })
            .is_some_and(|owner| owner.construction_complete)
            && heap_object(objects, target).is_some_and(|object| object.construction_complete)
    }

    pub(crate) fn canvas(&self, id: ObjectId) -> Option<&CanvasState> {
        self.canvases.iter().find(|c| c.id == id)
    }

    pub(crate) fn canvas_mut(&mut self, id: ObjectId) -> Option<&mut CanvasState> {
        self.canvases.iter_mut().find(|canvas| canvas.id == id)
    }

    pub(crate) fn screen_state(&self, id: ObjectId) -> Option<&ScreenState> {
        self.screens.iter().find(|screen| screen.id == id)
    }

    pub(crate) fn screen_state_mut(&mut self, id: ObjectId) -> &mut ScreenState {
        if let Some(index) = self.screens.iter().position(|screen| screen.id == id) {
            return &mut self.screens[index];
        }
        self.screens.push_mut(ScreenState {
            id,
            commands: Vec::new(),
            listener: None,
            scroll: 0,
            dirty: true,
            painted_key: None,
        })
    }
}
