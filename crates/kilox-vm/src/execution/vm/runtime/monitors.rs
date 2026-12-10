// SPDX-License-Identifier: GPL-3.0-only

use super::*;

pub(super) fn frame_monitor(
    program: &IntProgram,
    objects: &[ObjectRecord],
    frame: &IntFrame,
) -> Option<ObjectId> {
    let method = &program.methods[frame.method];
    if !uses_implicit_monitor(method) {
        return None;
    }
    if method.is_static {
        class_reflection::find_class_mirror(&program.class_environment, objects, method.owner)
    } else {
        frame.invocation_receiver
    }
}

pub(super) fn claim_count(
    program: &IntProgram,
    frames: &[IntFrame],
    object: &ObjectRecord,
) -> usize {
    let represented = class_reflection::represented_class(&program.class_environment, object);
    frames
        .iter()
        .filter(|frame| {
            let method = &program.methods[frame.method];
            let same_monitor = if method.is_static {
                represented == Some(method.owner)
            } else {
                frame.invocation_receiver == Some(object.id)
            };
            same_monitor && uses_implicit_monitor(method)
        })
        .count()
}

impl IntMachine {
    pub(super) fn enter_static_monitor(
        &mut self,
        frame: usize,
        owner: ClassId,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        let id = self.get_or_create_class_mirror(owner)?;
        Ok((!self.acquire_monitor(frame, id, context)?).then_some(id))
    }

    pub(super) fn synchronized_claim_count(&self, object: ObjectId) -> usize {
        heap_object(&self.objects, object)
            .map_or(0, |object| claim_count(&self.program, &self.frames, object))
    }

    pub(super) fn release_exited_monitors(
        &mut self,
        thread: u64,
        monitors: &mut [Option<MonitorRecord>],
    ) -> Result<(), ExecutionError> {
        // Validate the whole batch before releasing any claim. A handler's
        // frame and every active block remain owned by the guest.
        for &id in &self.exited_method_monitors {
            let monitor = object_index(&self.objects, id)
                .and_then(|index| monitors.get(index))
                .and_then(Option::as_ref)
                .ok_or(ExecutionError::InvalidMonitorState)?;
            let exited = self
                .exited_method_monitors
                .iter()
                .filter(|&&other| other == id)
                .count();
            if monitor.owner_thread != Some(thread)
                || (monitor.reentry_count as usize) < self.synchronized_claim_count(id) + exited
            {
                return Err(ExecutionError::InvalidMonitorState);
            }
        }
        for id in self.exited_method_monitors.drain(..) {
            let monitor = object_index(&self.objects, id)
                .and_then(|index| monitors.get_mut(index))
                .and_then(Option::as_mut)
                .ok_or(ExecutionError::InvalidMonitorState)?;
            monitor.reentry_count -= 1;
            if monitor.reentry_count == 0 {
                monitor.owner_thread = None;
            }
        }
        Ok(())
    }
}
