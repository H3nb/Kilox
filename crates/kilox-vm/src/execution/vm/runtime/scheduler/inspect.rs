// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl SchedulerMachine {
    pub fn midlet_instance_count(&self) -> usize {
        self.engine
            .objects
            .iter()
            .filter(|object| {
                self.engine.program.class_environment.is_class_assignable(
                    object.class,
                    self.engine
                        .program
                        .class_environment
                        .application_base
                        .unwrap_or(ClassId::User(u16::MAX)),
                )
            })
            .count()
    }

    pub fn launch_callback_is_selected(&self, launch_index: usize) -> bool {
        let Some(receiver) = self.launch_receiver_id() else {
            return false;
        };
        let Some(id) = self.thread_id_at(launch_index) else {
            return false;
        };
        let Some(method) = self.thread_root_method(id) else {
            return false;
        };
        let root = &self.engine.program.methods[method];
        self.callback_method(receiver, &root.name, &root.descriptor) == Ok(method)
    }

    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.engine.method_owner_name(method_id)
    }

    pub fn method_signature(&self, method_id: usize) -> Option<(&[u8], &[u8])> {
        let method = self.engine.program.methods.get(method_id)?;
        Some((&method.name, &method.descriptor))
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.contexts.iter().map(|context| context.id)
    }

    pub fn thread_frame_owner_name(&self, thread_id: u64, depth: usize) -> Option<&[u8]> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        self.engine.method_owner_name(frame.method)
    }

    pub fn object_id(&self, handle: HostObjectHandle) -> Option<ObjectId> {
        self.engine.resolve_host_handle(handle)
    }

    pub fn object_class_name(&self, handle: HostObjectHandle) -> Option<&[u8]> {
        self.engine.object_class_name(self.object_id(handle)?)
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .static_field_for_class(class_name, name, descriptor)
    }

    pub fn instance_field_for_class(
        &self,
        handle: HostObjectHandle,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field_for_class(self.object_id(handle)?, class_name, name, descriptor)
    }

    pub fn thread_frame_pc(&self, thread_id: u64, depth: usize) -> Option<usize> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }

    pub fn thread_frame_method_signature(
        &self,
        thread_id: u64,
        depth: usize,
    ) -> Option<(&[u8], &[u8])> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some((&method.name, &method.descriptor))
    }

    /// Returns a scoped handle when the selected local currently contains an
    /// initialized guest object reference.
    pub fn thread_frame_local_object(
        &self,
        thread_id: u64,
        depth: usize,
        local_index: usize,
    ) -> Option<HostObjectHandle> {
        let context = self.context(thread_id)?;
        let frame = context.frames.get(depth)?;
        let value = context.thread_stack.local(frame, local_index)?;
        let Value::Object(id) = value else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    /// Decodes the logical operand stack of one frame belonging to `thread_id`.
    pub fn thread_frame_operand_stack(&self, thread_id: u64, depth: usize) -> Option<Vec<Value>> {
        let context = self.context(thread_id)?;
        let frame = context.frames.get(depth)?;
        context.thread_stack.decode_frame_stack(frame).ok()
    }

    /// Decodes the local variable slots of one frame belonging to `thread_id`.
    pub fn thread_frame_locals(&self, thread_id: u64, depth: usize) -> Option<Vec<Option<Value>>> {
        let context = self.context(thread_id)?;
        let frame = context.frames.get(depth)?;
        context.thread_stack.decode_frame_locals(frame).ok()
    }

    pub fn thread_terminal_outcome(&self, thread_id: u64) -> Option<SchedulerTerminalOutcome> {
        self.context(thread_id)?.terminal
    }

    /// Returns a scoped handle for a thread's uncaught exception when it has
    /// terminated with one.
    pub fn thread_uncaught_exception(&self, thread_id: u64) -> Option<HostObjectHandle> {
        let SchedulerTerminalOutcome::Uncaught(id) = self.thread_terminal_outcome(thread_id)?
        else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn selected_thread_id(&self) -> Option<u64> {
        self.selected
    }

    pub fn remaining_quantum(&self) -> u8 {
        self.remaining_quantum
    }

    /// Earliest registered deadline, including due timers awaiting the next step.
    pub fn next_timer_deadline(&self) -> Option<u64> {
        self.contexts
            .iter()
            .filter_map(|context| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, .. }) => Some(deadline),
                Some(SchedulerBlock::ObjectWait {
                    deadline: Some(deadline),
                    ..
                }) => Some(deadline),
                Some(SchedulerBlock::ThreadJoin {
                    deadline: Some(deadline),
                    ..
                }) => Some(deadline),
                _ => None,
            })
            .chain(self.engine.profile.event_deadline(self))
            .min()
    }

    pub fn ready_order(&self) -> impl Iterator<Item = u64> + '_ {
        self.ready.iter().copied()
    }

    pub fn failure(&self) -> Option<SchedulerFailure> {
        self.failure
    }

    pub fn object_count(&self) -> usize {
        self.engine.object_count()
    }

    /// Total guest bytecode instructions executed by this scheduler.
    pub fn executed_steps(&self) -> u64 {
        self.executed_steps
    }

    /// True if the most recent `run_with_session` stopped early on an opt-in
    /// clock-polling `Thread.yield()` spin loop.
    pub fn last_run_spin_yielded(&self) -> bool {
        self.last_run_spin_yielded
    }

    /// Transient deterministic execution counters for hot/slow path diagnostics.
    pub fn execution_stats(&self) -> ExecutionStats {
        self.execution_stats
    }

    /// Total mark-sweep garbage collections completed by this machine.
    pub fn gc_collections(&self) -> u64 {
        self.engine.gc_collections
    }

    /// Total heap objects reclaimed across all garbage collections.
    pub fn gc_reclaimed_objects(&self) -> u64 {
        self.engine.gc_reclaimed_objects
    }

    /// Borrows an int array from the shared scheduler heap.
    pub fn int_array(&self, handle: HostObjectHandle) -> Option<&[i32]> {
        self.engine.int_array(self.object_id(handle)?)
    }

    /// Borrows a signed byte array from the shared scheduler heap.
    pub fn byte_array(&self, handle: HostObjectHandle) -> Option<&[i8]> {
        self.engine.byte_array(self.object_id(handle)?)
    }

    pub fn char_array(&self, handle: HostObjectHandle) -> Option<&[u16]> {
        self.engine
            .char_array(self.engine.resolve_host_handle(handle)?)
    }

    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        self.engine.static_field(name, descriptor)
    }

    pub fn static_object_field(&self, name: &[u8], descriptor: &[u8]) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field(name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn static_object_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field_for_class(class_name, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn instance_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field(self.object_id(handle)?, name, descriptor)
    }

    pub fn instance_object_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.instance_field(handle, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn throwable_trace(&self, handle: HostObjectHandle) -> Option<&[ThrowableTraceFrame]> {
        self.engine.throwable_trace(self.object_id(handle)?)
    }

    pub fn throwable_message_string(&self, handle: HostObjectHandle) -> Option<String> {
        self.engine
            .throwable_message_string(self.object_id(handle)?)
    }

    pub fn exception_class_name(&self, handle: HostObjectHandle) -> Option<&'static str> {
        self.engine.exception_class_name(self.object_id(handle)?)
    }

    /// Return the logical owner of a complete object, or `None` when unowned.
    pub fn monitor_owner(&self, handle: HostObjectHandle) -> Option<u64> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        self.monitors.get(index)?.as_ref()?.owner_thread
    }

    /// Return an object's monitor recursion count; zero means currently unowned.
    pub fn monitor_reentry_count(&self, handle: HostObjectHandle) -> Option<u32> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or(0, |monitor| monitor.reentry_count),
        )
    }

    /// Return blocked entrants in their deterministic FIFO wake order.
    pub fn monitor_entry_order(&self, handle: HostObjectHandle) -> Option<Vec<u64>> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or_else(Vec::new, |monitor| {
                    monitor.entry_queue.iter().copied().collect()
                }),
        )
    }
}
