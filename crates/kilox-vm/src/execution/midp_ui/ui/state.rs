// SPDX-License-Identifier: GPL-3.0-only
use std::collections::VecDeque;

use super::super::{alert, form, form_render, game_canvas};
use super::displayable;
use super::CUSTOM_ITEM_PAINT_EVENT;
use crate::execution::vm::{
    heap_object, ClassEnvironment, ExecutionError, MidpObjectArena, ObjectBody, ObjectId,
    ObjectRecord, TAG_DISPLAY,
};
use crate::surface::{Point, Rect, Surface};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct CanvasState {
    pub id: ObjectId,
    pub(in crate::execution) reported_height: Option<u32>,
    pub(in crate::execution) full_screen: bool,
    pub shown: bool,
    pub dirty: Option<Rect>,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub game: Option<game_canvas::GameCanvasState>,
}

impl CanvasState {
    pub(in crate::execution) fn new(id: ObjectId) -> Self {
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

    pub(in crate::execution::midp_ui) fn dimensions(&self, display: (u32, u32)) -> (u32, u32) {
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
pub(in crate::execution) struct ScreenState {
    pub id: ObjectId,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub scroll: u32,
    pub dirty: bool,
    pub painted_key: Option<displayable::ScreenPaintKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct UiState {
    pub screen: Surface,
    pub(in crate::execution) raster: super::super::screen_raster::ScreenRaster,
    // Host presentation cache, separate from the VM raster.
    pub(in crate::execution) last_completed_screen: Option<Surface>,
    pub display: Option<ObjectId>,
    pub current: Option<ObjectId>,
    pub pending: Option<Option<ObjectId>>,
    pub foreground: bool,
    pub desired_foreground: bool,
    pub started: bool,
    pub(in crate::execution) startup_polled_shown: bool,
    pub canvases: Vec<CanvasState>,
    pub screens: Vec<ScreenState>,
    pub form_objects: Vec<ObjectId>,
    pub active: Option<UiActivation>,
    pub(in crate::execution) service_waiters: Vec<UiServiceWaiter>,
    pub(in crate::execution) service_batches: Vec<UiServiceBatch>,
    pub pending_alert_return: Option<ObjectId>,
    pub alert: Option<AlertPresentation>,
    pub serial_runnables: VecDeque<ObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct AlertPresentation {
    pub return_to: Option<ObjectId>,
    pub(in crate::execution) timer: AlertTimer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum AlertTimer {
    Idle,
    Armed(u64),
    Modal,
    Fired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiActivation {
    pub context: u64,
    pub displayable: ObjectId,
    pub kind: u8,
    pub graphics: Option<ObjectId>,
    pub delivery: Option<UiDelivery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiServiceWaiter {
    pub(in crate::execution) context: u64,
    pub(in crate::execution) canvas: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct UiServiceBatch {
    pub(in crate::execution) paint_context: u64,
    pub(in crate::execution) parent: Option<UiActivation>,
    pub(in crate::execution) waiters: Vec<UiServiceWaiter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiDelivery {
    pub receiver: ObjectId,
    pub argument: ObjectId,
}

impl UiState {
    pub(in crate::execution) fn new(screen: Surface) -> Self {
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
            serial_runnables: VecDeque::new(),
        }
    }
    pub(in crate::execution) fn is_painting(&self) -> bool {
        self.active
            .is_some_and(|active| active.kind == 2 || active.kind == CUSTOM_ITEM_PAINT_EVENT)
            || self
                .service_batches
                .iter()
                .any(|batch| batch.parent.is_some_and(|parent| parent.kind == 2))
    }
    pub(in crate::execution::midp_ui) fn reset_alert_timer(&mut self, id: ObjectId) {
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

    pub(in crate::execution) fn canvas(&self, id: ObjectId) -> Option<&CanvasState> {
        self.canvases.iter().find(|c| c.id == id)
    }

    pub(in crate::execution::midp_ui) fn canvas_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut CanvasState> {
        self.canvases.iter_mut().find(|canvas| canvas.id == id)
    }

    pub(in crate::execution) fn screen_state(&self, id: ObjectId) -> Option<&ScreenState> {
        self.screens.iter().find(|screen| screen.id == id)
    }

    pub(in crate::execution::midp_ui) fn screen_state_mut(
        &mut self,
        id: ObjectId,
    ) -> &mut ScreenState {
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
