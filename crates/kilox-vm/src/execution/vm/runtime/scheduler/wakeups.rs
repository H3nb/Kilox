// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl SchedulerMachine {
    pub fn context(&self, thread_id: u64) -> Option<&SchedulerContext> {
        self.contexts.iter().find(|context| context.id == thread_id)
    }

    pub fn context_index(&self, thread_id: u64) -> Option<usize> {
        self.contexts
            .iter()
            .position(|context| context.id == thread_id)
    }

    pub fn consume_quantum(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.remaining_quantum -= 1;
        if self.remaining_quantum == 0 {
            self.ready.push_back(thread_id);
            self.select_next();
        }
    }

    pub fn finish_selected(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.selected = None;
        self.remaining_quantum = 0;
        self.select_next();
    }

    /// Preempts the currently selected thread so a newly spawned urgent UI
    /// lifecycle callback (such as `sizeChanged`, `showNotify`, or `hideNotify`)
    /// completes its visibility transition before background threads observe
    /// intermediate `isShown()` state.
    pub fn promote_ready_context(&mut self, id: u64) {
        if self.selected == Some(id) {
            return;
        }
        let Some(pos) = self.ready.iter().position(|&queued| queued == id) else {
            return;
        };
        self.ready.remove(pos);
        if let Some(previous) = self.selected.replace(id) {
            self.ready.push_front(previous);
        }
        self.priority_skips.remove(&id);
        self.remaining_quantum = self.quantum;
    }

    pub fn select_next(&mut self) {
        let priority_context = self.engine.profile.priority_context(self);
        let use_priority = self.ready.len() > 1
            && (java_thread::has_priorities(&self.engine.program)
                || priority_context.is_some_and(|id| self.ready.contains(&id)));
        self.selected = if use_priority {
            let Some(index) = self
                .ready
                .iter()
                .enumerate()
                .max_by_key(|&(index, thread)| {
                    let base_priority = if Some(*thread) == priority_context {
                        java_thread::MAX_PRIORITY
                    } else {
                        self.context(*thread)
                            .and_then(|context| context.guest_thread.or(context.implicit_thread))
                            .and_then(|id| {
                                java_thread::priority(
                                    &self.engine.program,
                                    &self.engine.objects,
                                    id,
                                )
                            })
                            .unwrap_or(java_thread::NORM_PRIORITY)
                    };
                    let skips = self.priority_skips.get(thread).copied().unwrap_or(0);
                    let effective =
                        base_priority.saturating_add(i32::from(skips / PRIORITY_AGING_STRIDE));
                    (effective, std::cmp::Reverse(index))
                })
                .map(|(index, _)| index)
            else {
                self.fail_scheduler_step(
                    0,
                    self.engine.program.entry,
                    0,
                    ExecutionError::InternalInvariant("ready queue has no selectable context"),
                );
                return;
            };
            let chosen = self.ready.remove(index);
            if let Some(chosen_id) = chosen {
                self.priority_skips.remove(&chosen_id);
                for &waiting_id in &self.ready {
                    let entry = self.priority_skips.entry(waiting_id).or_insert(0);
                    *entry = entry.saturating_add(1);
                }
            }
            chosen
        } else {
            self.priority_skips.clear();
            self.ready.pop_front()
        };
        self.remaining_quantum = if self.selected.is_some() {
            self.quantum
        } else {
            0
        };
    }

    pub(super) fn acquire_pending_root_monitor(
        &mut self,
        context_index: usize,
        thread_id: u64,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        let receiver = self.contexts[context_index]
            .frames
            .first()
            .and_then(|frame| frame.invocation_receiver)
            .ok_or(ExecutionError::InvalidMonitorState)?;
        let Some(obj_idx) = object_index(&self.engine.objects, receiver) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        let object = &self.engine.objects[obj_idx];
        if !object.construction_complete && !matches!(object.class, ClassId::User(_)) {
            return Err(ExecutionError::InvalidMonitorState);
        }
        let Some(monitor_slot) = self.monitors.get_mut(obj_idx) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        match monitor_slot {
            None => {
                *monitor_slot = Some(MonitorRecord {
                    owner_thread: Some(thread_id),
                    reentry_count: 1,
                    entry_queue: VecDeque::new(),
                });
                if let Err(pos) = self.active_monitors.binary_search(&obj_idx) {
                    self.active_monitors.insert(pos, obj_idx);
                }
                Ok(None)
            }
            Some(monitor) if monitor.owner_thread == Some(thread_id) => {
                monitor.reentry_count = monitor
                    .reentry_count
                    .checked_add(1)
                    .ok_or(ExecutionError::MonitorReentryLimitExceeded)?;
                Ok(None)
            }
            Some(monitor) if monitor.owner_thread.is_some() => {
                if monitor.entry_queue.contains(&thread_id)
                    || monitor.entry_queue.len() >= self.contexts.len()
                    || monitor.entry_queue.try_reserve(1).is_err()
                {
                    return Err(ExecutionError::MonitorQueueLimitExceeded);
                }
                monitor.entry_queue.push_back(thread_id);
                Ok(Some(receiver))
            }
            Some(monitor) if monitor.entry_queue.is_empty() => {
                monitor.owner_thread = Some(thread_id);
                monitor.reentry_count = 1;
                Ok(None)
            }
            Some(_) => Err(ExecutionError::InvalidMonitorState),
        }
    }

    pub fn wake_released_monitors(&mut self) {
        // `active_monitors` is kept sorted, so wake order matches a full
        // ascending scan of the monitor table.
        let mut position = 0;
        while position < self.active_monitors.len() {
            let index = self.active_monitors[position];
            let released = self.monitors[index]
                .as_ref()
                .is_none_or(|monitor| monitor.owner_thread.is_none());
            if !released {
                position += 1;
                continue;
            }
            self.active_monitors.remove(position);
            let Some(mut monitor) = self.monitors[index].take() else {
                continue;
            };
            debug_assert_eq!(monitor.reentry_count, 0);
            let object = self.engine.objects[index].id;
            for thread_id in monitor.entry_queue.drain(..) {
                let Some(context_index) = self.context_index(thread_id) else {
                    self.fail_scheduler_step(
                        thread_id,
                        self.engine.program.entry,
                        0,
                        ExecutionError::InternalInvariant("monitor entry context is absent"),
                    );
                    return;
                };
                let context = &mut self.contexts[context_index];
                debug_assert_eq!(context.blocked, Some(SchedulerBlock::Monitor(object)));
                context.blocked = None;
                self.ready.push_back(thread_id);
            }
        }
        // Grant unowned monitors to notified / timed-out Object.wait() waiters.
        let mut woke_waiter = false;
        for ctx in &mut self.contexts {
            let Some(SchedulerBlock::ObjectWaitReacquire {
                object,
                saved_reentry,
            }) = ctx.blocked
            else {
                continue;
            };
            let Some(obj_idx) = object_index(&self.engine.objects, object) else {
                continue;
            };
            if let Some(slot) = self.monitors.get_mut(obj_idx) {
                if slot.is_none() {
                    *slot = Some(MonitorRecord {
                        owner_thread: Some(ctx.id),
                        reentry_count: saved_reentry,
                        entry_queue: VecDeque::new(),
                    });
                    if let Err(pos) = self.active_monitors.binary_search(&obj_idx) {
                        self.active_monitors.insert(pos, obj_idx);
                    }
                    ctx.blocked = None;
                    self.ready.push_back(ctx.id);
                    woke_waiter = true;
                }
            }
        }
        if woke_waiter && self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }

    pub fn wake_due_timers(&mut self, now: u64) {
        if self
            .contexts
            .iter()
            .all(|context| context.blocked.is_none())
        {
            if self.selected.is_none() && !self.ready.is_empty() {
                self.select_next();
            }
            return;
        }
        while let Some((_, _, index)) = self
            .contexts
            .iter()
            .enumerate()
            .filter_map(|(index, context)| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, sequence }) if deadline <= now => {
                    Some((deadline, sequence, index))
                }
                _ => None,
            })
            .min()
        {
            let context = &mut self.contexts[index];
            context.blocked = None;
            self.ready.push_back(context.id);
        }
        let mut transitioned_wait = false;
        for ctx in &mut self.contexts {
            match ctx.blocked {
                Some(SchedulerBlock::ThreadJoin {
                    deadline: Some(deadline),
                    ..
                }) if deadline <= now => {
                    ctx.blocked = None;
                    self.ready.push_back(ctx.id);
                }
                Some(SchedulerBlock::ObjectWait {
                    object,
                    saved_reentry,
                    deadline: Some(deadline),
                    ..
                }) if deadline <= now => {
                    ctx.blocked = Some(SchedulerBlock::ObjectWaitReacquire {
                        object,
                        saved_reentry,
                    });
                    transitioned_wait = true;
                }
                _ => {}
            }
        }
        if transitioned_wait {
            self.wake_released_monitors();
        }
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }

    pub fn wake_service_repaints(
        &mut self,
        waiters: impl ExactSizeIterator<Item = (u64, ObjectId)>,
    ) -> Result<(), ExecutionError> {
        self.ready
            .try_reserve(waiters.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for (waiter_context, waiter_canvas) in waiters {
            let context_index = self.context_index(waiter_context).ok_or_else(|| {
                diagnostics::record_runtime_detail(format!(
                    "wake_service_repaints: missing context {}",
                    waiter_context
                ));
                ExecutionError::InvalidHeapState
            })?;
            let context = &mut self.contexts[context_index];
            if context.blocked != Some(SchedulerBlock::ServiceRepaints(waiter_canvas)) {
                diagnostics::record_runtime_detail(format!(
                    "wake_service_repaints: unexpected blocked={:?} expected={:?}",
                    context.blocked, waiter_canvas
                ));
                return Err(ExecutionError::InvalidHeapState);
            }
            context.blocked = None;
            self.ready.push_back(waiter_context);
        }
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
        Ok(())
    }
}
