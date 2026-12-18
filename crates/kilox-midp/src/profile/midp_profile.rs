// SPDX-License-Identifier: GPL-3.0-only
//! VM lifecycle hooks for the MIDP UI, media, renderer, and object arena.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod access;
pub(crate) mod calls;
pub(crate) mod classes;
pub(crate) use classes::{MidpClass, MidpClassIds, MidpOperand, MIDLET_STATE_CHANGE_EXCEPTION};
pub(crate) mod constants;
pub(crate) mod events;
pub(crate) mod linker;
pub(crate) mod snapshot;

use crate::profile::midp_arena::{MidpObjectArena, TAG_FORM, TAG_PLAYER, TAG_RECORD_STORE};
use crate::profile::midp_ui::ui::UiState;
use crate::profile::native_api::m3g_pass::M3gRuntime;
use crate::profile::natives::Renderer3dSlot;
use crate::profile::vm::{
    gc::AllocationNeed, heap::ObjectHeap, ClassEnvironment, ClassId, ExecutionError, IntFrame,
    IntMachine, MarkRoot, ObjectBody, ObjectId, ProfileCallDispatcher, ProfileCallId,
    SessionServiceHandler, ThreadStack, VmProfile,
};

pub use access::MidpPerfStats;

#[derive(Debug, Default)]
pub(crate) struct MidpProfileState {
    pub(crate) ui: Option<UiState>,
    pub(crate) polygon_vertices: Vec<kilox_host::Point>,
    pub(crate) player_objects: Vec<ObjectId>,
    pub(crate) uses_media: bool,
    pub(crate) m3g_runtime: Option<M3gRuntime>,
    pub(crate) renderer_3d: Option<Renderer3dSlot>,
    pub(crate) ui_foreground_override: Option<bool>,
    pub(crate) arena: MidpObjectArena,
    pub(crate) perf_stats: MidpPerfStats,
}

impl VmProfile for MidpProfileState {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.renderer_3d = Some(Renderer3dSlot::new(renderer));
    }

    fn uses_media_flag(&self) -> bool {
        self.uses_media
    }

    fn foreground_override(&self) -> Option<bool> {
        self.ui_foreground_override
    }

    fn set_foreground_override(&mut self, value: Option<bool>) {
        self.ui_foreground_override = value;
    }

    fn initialize_instance(
        &mut self,
        id: ObjectId,
        class: ClassId,
        fields: Box<[u64]>,
        environment: &ClassEnvironment,
    ) -> ObjectBody {
        let body = crate::profile::midp_ui::ui::displayable::init_object_body(
            environment,
            class,
            fields,
            &mut self.arena,
        );
        if let Some(ui) = self.ui.as_mut() {
            ui.register_if_form(id, &body);
        }
        body
    }

    fn trace_global_roots(&self, mark: &mut MarkRoot<'_>) -> Result<(), ExecutionError> {
        if let Some(ui) = self.ui.as_ref() {
            for id in [
                ui.display,
                ui.current,
                ui.pending.flatten(),
                ui.pending_alert_return,
                ui.alert.and_then(|alert| alert.return_to),
            ]
            .into_iter()
            .flatten()
            .chain(ui.serial_runnables.iter().copied())
            {
                mark(id)?;
            }
            if let Some(active) = ui.active {
                mark(active.displayable)?;
                if let Some(graphics) = active.graphics {
                    mark(graphics)?;
                }
                if let Some(delivery) = active.delivery {
                    mark(delivery.receiver)?;
                    mark(delivery.argument)?;
                }
            }
            for waiter in &ui.service_waiters {
                mark(waiter.canvas)?;
            }
            for batch in &ui.service_batches {
                for waiter in &batch.waiters {
                    mark(waiter.canvas)?;
                }
                if let Some(parent) = batch.parent {
                    mark(parent.displayable)?;
                    if let Some(graphics) = parent.graphics {
                        mark(graphics)?;
                    }
                    if let Some(delivery) = parent.delivery {
                        mark(delivery.receiver)?;
                        mark(delivery.argument)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn trace_object_roots(
        &self,
        id: ObjectId,
        handle: Option<(u16, u32)>,
        mark: &mut MarkRoot<'_>,
    ) -> Result<(), ExecutionError> {
        if let Some(canvas) = self.ui.as_ref().and_then(|ui| ui.canvas(id)) {
            for id in canvas.commands.iter().copied().chain(canvas.listener) {
                mark(id)?;
            }
            if let Some(game) = &canvas.game {
                mark(game.buffer)?;
            }
        } else if let Some(screen) = self.ui.as_ref().and_then(|ui| ui.screen_state(id)) {
            for id in screen.commands.iter().copied().chain(screen.listener) {
                mark(id)?;
            }
        }
        if let Some((tag, slot)) = handle {
            self.arena.trace_roots(tag, slot, mark)?;
        }
        Ok(())
    }

    fn is_active_root_handle(&self, tag: u16, slot: u32) -> bool {
        match tag {
            TAG_RECORD_STORE => self
                .arena
                .record_store(slot)
                .is_some_and(|store| store.opens != 0),
            TAG_PLAYER => self
                .arena
                .player(slot)
                .is_some_and(crate::profile::midp_media::active_player),
            _ => false,
        }
    }

    fn reclaim_handle(&mut self, tag: u16, slot: u32) {
        self.arena.reclaim(tag, slot);
    }

    fn on_gc_complete(&mut self, is_live: &mut dyn FnMut(ObjectId) -> bool) {
        if let Some(renderer) = self.renderer_3d.as_mut() {
            renderer.retain_textures(&mut |id| is_live(ObjectId(id)));
            if let Some(screen) = renderer.resident_screen() {
                screen.retain_offscreen(&mut |id| is_live(ObjectId(id)));
            }
        }
        self.player_objects.retain(|&id| is_live(id));
        if let Some(ui) = self.ui.as_mut() {
            ui.retain_live_objects(is_live);
        }
    }

    fn handle_memory_bytes(&self, tag: u16, slot: u32) -> usize {
        self.arena.memory_bytes(tag, slot)
    }

    fn handle_instance_fields(&self, tag: u16, slot: u32) -> Option<&[u64]> {
        (tag == TAG_FORM).then_some(())?;
        Some(&self.arena.form(slot)?.fields)
    }

    fn handle_instance_fields_mut(&mut self, tag: u16, slot: u32) -> Option<&mut [u64]> {
        (tag == TAG_FORM).then_some(())?;
        Some(&mut self.arena.form_mut(slot)?.fields)
    }

    fn describe_handle(
        &self,
        tag: u16,
        slot: u32,
    ) -> Option<(crate::profile::vm::HeapObjectKind, String)> {
        use crate::profile::vm::{HeapObjectKind, TAG_DISPLAY, TAG_IMAGE};
        match tag {
            TAG_IMAGE => {
                let (width, height) = self.arena.image(slot)?.surface().dimensions();
                Some((
                    HeapObjectKind::Image { width, height },
                    format!("Image {width}x{height}"),
                ))
            }
            TAG_RECORD_STORE => {
                let store = self.arena.record_store(slot)?;
                Some((
                    HeapObjectKind::NativeHandle,
                    format!("RecordStore(\"{}\", opens={})", store.name, store.opens),
                ))
            }
            TAG_DISPLAY => {
                let display = self.arena.display(slot)?;
                Some((
                    HeapObjectKind::NativeHandle,
                    format!("Display(midlet=#{})", display.midlet.logical_id()),
                ))
            }
            _ => None,
        }
    }

    fn audio_memory(&self, objects: &ObjectHeap) -> (usize, usize) {
        use crate::profile::midp_media as media;
        if self.uses_media {
            (
                media::AUDIO_HEAP_BUDGET,
                media::audio_bytes(objects, &self.arena),
            )
        } else {
            (0, 0)
        }
    }

    fn audio_under_pressure(&self, objects: &ObjectHeap, requested: usize) -> bool {
        crate::profile::midp_media::audio_under_pressure_for_players(
            objects,
            &self.arena,
            &self.player_objects,
            requested,
        )
    }

    fn allocation_need(
        &self,
        id: ProfileCallId,
        machine: &IntMachine,
        stack: &ThreadStack,
        frame: &IntFrame,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Option<AllocationNeed> {
        calls::allocation_need(id, machine, stack, frame, services)
    }

    fn invoke_call(&self) -> Option<ProfileCallDispatcher> {
        Some(calls::invoke_call)
    }

    fn prepare_snapshot(&self) -> Option<crate::profile::vm::ProfileSnapshotPrepare> {
        Some(snapshot::prepare)
    }

    fn encode_snapshot(
        &self,
        enc: &mut crate::snapshot::Encoder<'_>,
        ctx: &crate::profile::vm::SnapshotEncodeContext<'_>,
    ) -> Result<(), crate::snapshot::SnapshotError> {
        snapshot::encode(self, enc, ctx)
    }

    fn stage_snapshot(
        &self,
        dec: &mut crate::snapshot::Decoder<'_>,
        ctx: &crate::profile::vm::SnapshotStageContext<'_>,
    ) -> Result<crate::profile::vm::StagedProfileSnapshot, crate::snapshot::SnapshotError> {
        snapshot::stage(self, dec, ctx)
    }

    fn commit_snapshot(
        &mut self,
        heap: crate::profile::vm::StagedProfileSnapshot,
        runtime: crate::profile::vm::StagedProfileSnapshot,
        objects: &ObjectHeap,
    ) {
        snapshot::commit(self, heap, runtime, objects);
    }

    fn pump_events(&self) -> Option<crate::profile::vm::ProfileEventPump> {
        Some(events::pump)
    }

    fn pending_repaint_context(&self, context: u64) -> Option<ObjectId> {
        events::pending_repaint_context(self, context)
    }

    fn has_work(&self, machine: &crate::profile::vm::SchedulerMachine) -> bool {
        machine.ui_work_ready()
    }

    fn priority_context(&self, machine: &crate::profile::vm::SchedulerMachine) -> Option<u64> {
        let ui = self.ui.as_ref()?;
        ui.active
            .map(|active| active.context)
            .or_else(|| machine.initial_canvas_startup(ui))
    }

    fn isolates_stack_overflow(&self, thread_id: u64) -> bool {
        // AMS isolates stack overflow during its sizeChanged callback.
        self.ui
            .as_ref()
            .and_then(|ui| ui.active)
            .is_some_and(|active| active.context == thread_id && active.kind == 0)
    }

    fn has_active_timers(&self, objects: &ObjectHeap) -> bool {
        crate::profile::midp_media::has_playing(objects, &self.arena, &self.player_objects)
    }

    fn event_deadline(&self, machine: &crate::profile::vm::SchedulerMachine) -> Option<u64> {
        machine
            .alert_deadline()
            .into_iter()
            .chain(machine.nokia_gesture_deadline())
            .chain(machine.frame_animator_deadline())
            .chain(crate::profile::midp_media::player_deadlines(
                &machine.engine.objects,
                &self.arena,
                &self.player_objects,
            ))
            .min()
    }

    fn has_presentation(&self) -> bool {
        self.ui.is_some()
    }

    fn is_presenting(&self) -> bool {
        self.ui.as_ref().is_some_and(UiState::is_painting)
    }

    fn constructor_returned(
        &mut self,
        owner: ClassId,
        receiver: Option<ObjectId>,
        env: &ClassEnvironment,
    ) -> Result<(), ExecutionError> {
        if owner != env.midp_id(MidpClass::Canvas) {
            return Ok(());
        }
        let id = receiver.ok_or(ExecutionError::InvalidConstructorState)?;
        let ui = self
            .ui
            .as_mut()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        if ui.canvases.iter().any(|canvas| canvas.id == id) {
            return Err(ExecutionError::InvalidConstructorState);
        }
        ui.canvases
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        ui.canvases
            .push(crate::profile::midp_ui::ui::CanvasState::new(id));
        Ok(())
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self {
            ui: self.ui.clone(),
            polygon_vertices: Vec::new(),
            player_objects: self.player_objects.clone(),
            uses_media: self.uses_media,
            // Detached forks start without a bound 3D runtime or renderer,
            // matching the pre-trait `fork_detached` field resets.
            m3g_runtime: None,
            renderer_3d: None,
            ui_foreground_override: self.ui_foreground_override,
            arena: self.arena.clone(),
            perf_stats: MidpPerfStats::default(),
        })
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        match other.as_any().downcast_ref::<Self>() {
            Some(other) => self.ui == other.ui && self.arena == other.arena,
            None => false,
        }
    }
}
