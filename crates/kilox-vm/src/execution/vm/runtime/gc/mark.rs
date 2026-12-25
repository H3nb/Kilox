// SPDX-License-Identifier: MPL-2.0
use super::super::*;

/// Reusable mark-sweep scratch buffers owned by [`IntMachine`] to avoid
/// per-collection allocations and keep the mark bitmap compact in L1 cache.
#[derive(Debug, Default)]
pub struct GcScratch {
    marked_bits: Vec<u64>,
    pending: Vec<usize>,
    weak_refs: Vec<(usize, usize)>,
}

impl GcScratch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.marked_bits.clear();
        self.pending.clear();
        self.weak_refs.clear();
    }

    #[cfg(test)]
    pub fn capacities(&self) -> (usize, usize, usize) {
        (
            self.marked_bits.capacity(),
            self.pending.capacity(),
            self.weak_refs.capacity(),
        )
    }

    #[inline(always)]
    pub fn is_marked(&self, index: usize) -> bool {
        let word = index >> 6;
        let bit = 1u64 << (index & 63);
        self.marked_bits.get(word).is_some_and(|w| (w & bit) != 0)
    }

    #[inline(always)]
    fn mark(&mut self, index: usize) -> bool {
        let word = index >> 6;
        let bit = 1u64 << (index & 63);
        let Some(slot) = self.marked_bits.get_mut(word) else {
            return false;
        };
        if (*slot & bit) != 0 {
            return false;
        }
        *slot |= bit;
        true
    }

    fn prepare(&mut self, object_count: usize) -> Result<(), ExecutionError> {
        let words = object_count.div_ceil(64);
        self.marked_bits.clear();
        if self.marked_bits.capacity() < words {
            self.marked_bits
                .try_reserve(words)
                .map_err(|_| ExecutionError::AllocationFailed)?;
        }
        self.marked_bits.resize(words, 0);
        self.pending.clear();
        if self.pending.capacity() < object_count {
            self.pending
                .try_reserve(object_count)
                .map_err(|_| ExecutionError::AllocationFailed)?;
        }
        self.weak_refs.clear();
        Ok(())
    }
}

pub struct CollectionPlan {
    scratch: GcScratch,
    pub object_count: usize,
    pub reclaimed: usize,
    pub reclaims_incomplete: bool,
}

impl CollectionPlan {
    #[inline(always)]
    pub fn is_marked(&self, index: usize) -> bool {
        index < self.object_count && self.scratch.is_marked(index)
    }
}

pub struct Marker<'a> {
    objects: &'a super::super::heap::ObjectHeap,
    profile: &'a dyn VmProfile,
    environment: &'a ClassEnvironment,
    referent_slot: Option<usize>,
    scratch: GcScratch,
}

impl<'a> Marker<'a> {
    pub fn new(
        objects: &'a super::super::heap::ObjectHeap,
        profile: &'a dyn VmProfile,
        environment: &'a ClassEnvironment,
        referent_slot: Option<usize>,
    ) -> Result<Self, ExecutionError> {
        Self::with_scratch(
            objects,
            profile,
            environment,
            referent_slot,
            GcScratch::new(),
        )
    }

    pub fn with_scratch(
        objects: &'a super::super::heap::ObjectHeap,
        profile: &'a dyn VmProfile,
        environment: &'a ClassEnvironment,
        referent_slot: Option<usize>,
        mut scratch: GcScratch,
    ) -> Result<Self, ExecutionError> {
        scratch.prepare(objects.len())?;
        Ok(Self {
            objects,
            profile,
            environment,
            referent_slot,
            scratch,
        })
    }

    pub fn object(&mut self, id: ObjectId) -> Result<(), ExecutionError> {
        let index = object_index(self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if self.scratch.mark(index) {
            self.scratch.pending.push(index);
        }
        Ok(())
    }

    pub fn value(&mut self, value: Value) -> Result<(), ExecutionError> {
        match value {
            Value::Object(id) | Value::UninitializedObject(id) => self.object(id),
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {
                Ok(())
            }
        }
    }

    pub fn frames(
        &mut self,
        frames: &[IntFrame],
        stack: &ThreadStack,
    ) -> Result<(), ExecutionError> {
        for frame in frames {
            if let Some(id) = frame.invocation_receiver {
                self.object(id)?;
            }
        }
        let live_len = live_stack_len(frames);
        if stack.tags.len() < live_len || stack.vals.len() < live_len {
            return Err(ExecutionError::InvalidHeapState);
        }
        for (i, &tag) in stack.tags[..live_len].iter().enumerate() {
            if SlotTag::is_object_ref(tag) {
                self.object(ObjectId(stack.vals[i]))?;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<CollectionPlan, ExecutionError> {
        let objects = self.objects;
        let profile = self.profile;
        while let Some(index) = self.scratch.pending.pop() {
            let object = &objects[index];
            let class_id = object.class;
            profile.trace_object_roots(object.id, profile_handle(&object.body), &mut |id| {
                self.object(id)
            })?;
            let instance_fields: Option<&[u64]> = match &object.body {
                ObjectBody::Instance(fields) => Some(fields),
                ObjectBody::ProfileHandle { tag, slot } => {
                    profile.handle_instance_fields(*tag, *slot)
                }
                _ => None,
            };
            if let Some(fields) = instance_fields {
                let ref_slots = self
                    .environment
                    .class(class_id)
                    .map(|info| info.ref_slots.as_ref())
                    .unwrap_or(&[]);
                let skip_referent = self
                    .referent_slot
                    .filter(|_| reference::is_weak_reference(self.environment, class_id));
                for &slot in ref_slots {
                    let slot = usize::from(slot);
                    if Some(slot) == skip_referent {
                        continue;
                    }
                    let raw = *fields.get(slot).ok_or(ExecutionError::InvalidHeapState)?;
                    if raw != 0 {
                        self.object(ObjectId(raw))?;
                    }
                }
            }
            if let ObjectBody::ReferenceArray(values) = &object.body {
                for id in values.iter().copied().filter(|id| id.0 != 0) {
                    self.object(id)?;
                }
            }
        }
        if let Some(referent_slot) = self.referent_slot {
            for (index, object) in objects.iter().enumerate() {
                if !self.scratch.is_marked(index)
                    || !reference::is_weak_reference(self.environment, object.class)
                {
                    continue;
                }
                let raw = object
                    .instance_fields()
                    .and_then(|fields| fields.get(referent_slot))
                    .copied()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if raw != 0 {
                    let referent_index = object_index(objects, ObjectId(raw))
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    if !self.scratch.is_marked(referent_index) {
                        self.scratch
                            .weak_refs
                            .try_reserve(1)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        self.scratch.weak_refs.push((index, referent_slot));
                    }
                }
            }
        }
        let marked_count: usize = self
            .scratch
            .marked_bits
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum();
        let reclaimed = objects.len().saturating_sub(marked_count);
        let reclaims_incomplete = objects
            .iter()
            .enumerate()
            .any(|(index, object)| !object.construction_complete && !self.scratch.is_marked(index));
        Ok(CollectionPlan {
            scratch: self.scratch,
            object_count: objects.len(),
            reclaimed,
            reclaims_incomplete,
        })
    }
}

impl IntMachine {
    pub fn plan_collection(
        &mut self,
        contexts: &[SchedulerContext],
        monitors: &[Option<MonitorRecord>],
    ) -> Result<CollectionPlan, ExecutionError> {
        let scratch = std::mem::take(&mut self.gc_scratch);
        let mut marker = Marker::with_scratch(
            &self.objects,
            self.profile.as_ref(),
            &self.program.class_environment,
            reference::referent_slot(&self.program),
            scratch,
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
        marker.frames(&self.frames, &self.thread_stack)?;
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
            marker.frames(&context.frames, &context.thread_stack)?;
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

    /// Returns a planned scratch buffer back to `self` when a collection plan
    /// is discarded without calling [`Self::apply_collection`].
    pub fn recycle_collection_plan(&mut self, plan: CollectionPlan) {
        self.gc_scratch = plan.scratch;
    }

    pub fn apply_collection(
        &mut self,
        plan: CollectionPlan,
        monitors: &mut [Option<MonitorRecord>],
        active_monitors: Option<&mut Vec<usize>>,
    ) {
        debug_assert_eq!(plan.object_count, self.objects.len());
        if !monitors.is_empty() {
            let skip_compaction = active_monitors.as_ref().is_some_and(|a| a.is_empty());
            if !skip_compaction {
                let mut destination = 0;
                for source in 0..plan.object_count {
                    if plan.scratch.is_marked(source) {
                        if source != destination {
                            monitors[destination] = monitors[source].take();
                        }
                        destination += 1;
                    } else {
                        monitors[source] = None;
                    }
                }
                debug_assert!(monitors[destination..plan.object_count]
                    .iter()
                    .all(Option::is_none));
                if let Some(active) = active_monitors {
                    active.clear();
                    for (i, slot) in monitors.iter().enumerate().take(destination) {
                        if slot.is_some() {
                            active.push(i);
                        }
                    }
                }
            }
        }
        for &(object_index, referent_slot) in &plan.scratch.weak_refs {
            if let Some(referent) = self
                .objects
                .get_mut(object_index)
                .and_then(ObjectRecord::instance_fields_mut)
                .and_then(|fields| fields.get_mut(referent_slot))
            {
                *referent = 0;
            }
        }
        let mut index = 0;
        let scratch = &plan.scratch;
        let mut kept_user_slots = Some(0usize);
        let env = &self.program.class_environment;
        self.objects.retain(|object| {
            let keep = scratch.is_marked(index);
            index += 1;
            if keep {
                if env.is_bundle_class(object.class) {
                    kept_user_slots = kept_user_slots.and_then(|total| {
                        let len = match &object.body {
                            ObjectBody::Instance(fields) => fields.len(),
                            ObjectBody::ProfileHandle { tag, slot } => {
                                self.profile.handle_instance_fields(*tag, *slot)?.len()
                            }
                            _ => return None,
                        };
                        total.checked_add(len)
                    });
                }
            } else {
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
        self.gc_scratch = plan.scratch;
        self.profile
            .on_gc_complete(&mut |id| heap_object(&self.objects, id).is_some());
        self.user_instance_field_slots_total =
            kept_user_slots.map(|total| (self.objects.len(), total));
        self.incomplete_clean = true;
        self.gc_collections = self.gc_collections.saturating_add(1);
        self.gc_reclaimed_objects = self
            .gc_reclaimed_objects
            .saturating_add(plan.reclaimed as u64);
    }
}
