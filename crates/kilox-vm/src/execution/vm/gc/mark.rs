// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

pub(in crate::execution) struct CollectionPlan {
    pub(super) marked: Vec<bool>,
    pub(super) weak_references_to_clear: Vec<(usize, usize)>,
    pub reclaimed: usize,
    pub reclaims_incomplete: bool,
}

pub(super) struct Marker<'a> {
    objects: &'a super::super::heap::ObjectHeap,
    profile: &'a dyn VmProfile,
    environment: &'a ClassEnvironment,
    referent_slot: Option<usize>,
    marked: Vec<bool>,
    pending: Vec<usize>,
}

impl<'a> Marker<'a> {
    pub(super) fn new(
        objects: &'a super::super::heap::ObjectHeap,
        profile: &'a dyn VmProfile,
        environment: &'a ClassEnvironment,
        referent_slot: Option<usize>,
    ) -> Result<Self, ExecutionError> {
        let mut marked = Vec::new();
        marked
            .try_reserve_exact(objects.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        marked.resize(objects.len(), false);
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(objects.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        Ok(Self {
            objects,
            profile,
            environment,
            referent_slot,
            marked,
            pending,
        })
    }

    pub(super) fn object(&mut self, id: ObjectId) -> Result<(), ExecutionError> {
        let index = object_index(self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if !self.marked[index] {
            self.marked[index] = true;
            self.pending.push(index);
        }
        Ok(())
    }

    pub(super) fn value(&mut self, value: Value) -> Result<(), ExecutionError> {
        match value {
            Value::Object(id) | Value::UninitializedObject(id) => self.object(id),
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {
                Ok(())
            }
        }
    }

    pub(super) fn frames(&mut self, frames: &[IntFrame]) -> Result<(), ExecutionError> {
        for frame in frames {
            if let Some(id) = frame.invocation_receiver {
                self.object(id)?;
            }
            // Even verifier-unusable locals can contain saved references.
            for value in frame.locals.iter().flatten().chain(&frame.stack) {
                self.value(*value)?;
            }
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<CollectionPlan, ExecutionError> {
        let objects = self.objects;
        let profile = self.profile;
        while let Some(index) = self.pending.pop() {
            profile.trace_object_roots(
                objects[index].id,
                profile_handle(&objects[index].body),
                &mut |id| self.object(id),
            )?;
            if let Some(fields) = objects[index].instance_fields() {
                for (slot, value) in fields.iter().enumerate() {
                    if Some(slot) == self.referent_slot
                        && reference::is_weak_reference(self.environment, objects[index].class)
                    {
                        continue;
                    }
                    self.value(*value)?;
                }
            }
            match &objects[index].body {
                ObjectBody::ReferenceArray(values) => {
                    for id in values.iter().copied().filter(|id| id.0 != 0) {
                        self.object(id)?;
                    }
                }
                ObjectBody::ProfileHandle { .. } => {}
                ObjectBody::Instance(_)
                | ObjectBody::PackageInput(_)
                | ObjectBody::String { .. }
                | ObjectBody::IntArray(_)
                | ObjectBody::ByteArray(_)
                | ObjectBody::BooleanArray(_)
                | ObjectBody::CharArray(_)
                | ObjectBody::ShortArray(_)
                | ObjectBody::LongArray(_)
                | ObjectBody::FloatArray(_)
                | ObjectBody::DoubleArray(_) => {}
            }
        }
        let mut weak_references_to_clear = Vec::new();
        if let Some(referent_slot) = self.referent_slot {
            for (index, object) in objects.iter().enumerate() {
                if !self.marked[index]
                    || !reference::is_weak_reference(self.environment, object.class)
                {
                    continue;
                }
                let value = object
                    .instance_fields()
                    .and_then(|fields| fields.get(referent_slot))
                    .copied()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if let Value::Object(referent) = value {
                    let referent_index =
                        object_index(objects, referent).ok_or(ExecutionError::InvalidHeapState)?;
                    if !self.marked[referent_index] {
                        weak_references_to_clear
                            .try_reserve(1)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        weak_references_to_clear.push((index, referent_slot));
                    }
                } else if value != Value::Null {
                    return Err(ExecutionError::InvalidHeapState);
                }
            }
        }
        let reclaimed = self.marked.iter().filter(|marked| !**marked).count();
        let reclaims_incomplete = objects
            .iter()
            .zip(&self.marked)
            .any(|(object, marked)| !marked && !object.construction_complete);
        Ok(CollectionPlan {
            marked: self.marked,
            weak_references_to_clear,
            reclaimed,
            reclaims_incomplete,
        })
    }
}

impl IntMachine {
    pub(in crate::execution) fn plan_collection(
        &self,
        contexts: &[SchedulerContext],
        monitors: &[Option<MonitorRecord>],
    ) -> Result<CollectionPlan, ExecutionError> {
        let mut marker = Marker::new(
            &self.objects,
            self.profile.as_ref(),
            &self.program.class_environment,
            reference::referent_slot(&self.program),
        )?;
        if let Some(id) = self.out_of_memory {
            marker.object(id)?;
        }
        for object in &self.objects {
            if matches!(object.body, ObjectBody::String { interned: true, .. })
                || profile_handle(&object.body)
                    .is_some_and(|(tag, slot)| self.profile.is_active_root_handle(tag, slot))
            {
                marker.object(object.id)?;
            }
        }
        marker.frames(&self.frames)?;
        for value in &self.static_fields {
            marker.value(*value)?;
        }
        if self.program.launch_constructor().is_some() {
            marker.object(ObjectId(1))?;
        }
        if let MachineOutcome::Uncaught(id) = self.outcome {
            marker.object(id)?;
        }
        for context in contexts {
            marker.frames(&context.frames)?;
            if let Some(id) = context.guest_thread {
                marker.object(id)?;
            }
            if let Some(id) = context.implicit_thread {
                marker.object(id)?;
            }
            if let Some(SchedulerTerminalOutcome::Uncaught(id)) = context.terminal {
                marker.object(id)?;
            }
            match context.blocked {
                Some(SchedulerBlock::Monitor(id))
                | Some(SchedulerBlock::ObjectWait { object: id, .. })
                | Some(SchedulerBlock::ObjectWaitReacquire { object: id, .. })
                | Some(SchedulerBlock::ThreadJoin { thread: id, .. })
                | Some(SchedulerBlock::ServiceRepaints(id)) => marker.object(id)?,
                _ => {}
            }
        }
        for (index, monitor) in monitors.iter().enumerate().take(self.objects.len()) {
            if monitor.as_ref().is_some_and(|monitor| {
                monitor.owner_thread.is_some() || !monitor.entry_queue.is_empty()
            }) {
                marker.object(
                    self.objects
                        .get(index)
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .id,
                )?;
            }
        }
        self.profile
            .trace_global_roots(&mut |id| marker.object(id))?;
        marker.finish()
    }

    pub(in crate::execution) fn apply_collection(
        &mut self,
        plan: CollectionPlan,
        monitors: &mut [Option<MonitorRecord>],
        active_monitors: Option<&mut Vec<usize>>,
    ) {
        debug_assert_eq!(plan.marked.len(), self.objects.len());
        if !monitors.is_empty() {
            let mut destination = 0;
            for (source, marked) in plan.marked.iter().copied().enumerate() {
                if marked {
                    if source != destination {
                        monitors[destination] = monitors[source].take();
                    }
                    destination += 1;
                } else {
                    monitors[source] = None;
                }
            }
            for monitor in &mut monitors[destination..] {
                *monitor = None;
            }
            if let Some(active) = active_monitors {
                active.clear();
                for (i, slot) in monitors.iter().enumerate().take(destination) {
                    if slot.is_some() {
                        active.push(i);
                    }
                }
            }
        }
        for (object_index, referent_slot) in plan.weak_references_to_clear {
            if let Some(referent) = self
                .objects
                .get_mut(object_index)
                .and_then(ObjectRecord::instance_fields_mut)
                .and_then(|fields| fields.get_mut(referent_slot))
            {
                *referent = Value::Null;
            }
        }
        let mut index = 0;
        self.objects.retain(|object| {
            let keep = plan.marked[index];
            index += 1;
            if !keep {
                self.string_bytes -= object.string_bytes();
                self.fixed_array_bytes -= object.fixed_array_bytes();
                if let Some((tag, slot)) = profile_handle(&object.body) {
                    self.image_bytes -= self.profile.handle_memory_bytes(tag, slot);
                    self.profile.reclaim_handle(tag, slot);
                } else {
                    self.image_bytes -= object.image_bytes();
                }
            }
            keep
        });
        self.profile
            .on_gc_complete(&mut |id| heap_object(&self.objects, id).is_some());
        self.user_instance_field_slots_total = None;
        self.incomplete_clean = true;
        self.gc_collections = self.gc_collections.saturating_add(1);
        self.gc_reclaimed_objects = self
            .gc_reclaimed_objects
            .saturating_add(plan.reclaimed as u64);
    }
}
