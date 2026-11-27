// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use java_thread::{ThreadCall, ThreadConstructor, ALIVE, NEW, TERMINATED};

impl SchedulerMachine {
    pub(super) fn step_java_thread(
        &mut self,
        call: ThreadCall,
        pc: usize,
        owns_monitor: bool,
        now_nanos: Option<u64>,
    ) -> (Step, bool) {
        let operand = self
            .engine
            .frames
            .last()
            .expect("selected thread frame")
            .stack
            .last()
            .copied();
        let mut result = None;
        let mut current_thread_result = None;
        let mut yielded = false;
        match call {
            ThreadCall::Start => {
                let receiver = match operand {
                    Some(Value::Object(id)) => id,
                    Some(Value::Null) => {
                        return (
                            self.engine.throw_implicit_exception(
                                ClassId::NullPointerException,
                                pc,
                                owns_monitor,
                            ),
                            false,
                        );
                    }
                    _ => unreachable!("verified Thread receiver"),
                };
                let Some(state) = self.engine.thread_state(receiver) else {
                    return (Step::Failed(ExecutionError::InvalidHeapState), false);
                };
                if state != NEW {
                    return (
                        self.engine.throw_implicit_exception(
                            ClassId::IllegalThreadStateException,
                            pc,
                            owns_monitor,
                        ),
                        false,
                    );
                }
                if let Err(reason) = self.start_java_thread(receiver) {
                    return (Step::Failed(reason), false);
                }
            }
            ThreadCall::CurrentThread => {
                let thread_id = self.selected.expect("selected scheduler context");
                let Some(index) = self.context_index(thread_id) else {
                    return (Step::Failed(ExecutionError::InvalidHeapState), false);
                };
                match self.current_thread_object(index) {
                    Ok(id) => current_thread_result = Some(Value::Object(id)),
                    Err(reason) => return (Step::Failed(reason), false),
                }
            }
            ThreadCall::Yield => yielded = true,
            ThreadCall::Sleep => {
                let Some(Value::Long(millis)) = operand else {
                    unreachable!("verified Thread.sleep argument");
                };
                if millis < 0 {
                    return (
                        self.engine.throw_implicit_exception(
                            ClassId::IllegalArgumentException,
                            pc,
                            owns_monitor,
                        ),
                        false,
                    );
                }
                if millis == 0 {
                    yielded = true;
                } else {
                    let Some(now) = now_nanos else {
                        return (
                            Step::Failed(ExecutionError::SessionServiceUnavailable),
                            false,
                        );
                    };
                    let deadline = (millis as u64)
                        .checked_mul(1_000_000)
                        .and_then(|nanos| now.checked_add(nanos))
                        .filter(|deadline| *deadline <= MAX_VIRTUAL_NANOS);
                    let sequence = self.next_timer_sequence;
                    let (Some(deadline), Some(next)) = (deadline, sequence.checked_add(1)) else {
                        return (Step::Failed(ExecutionError::SessionServiceRejected), false);
                    };
                    self.next_timer_sequence = next;
                    result = Some(Step::TimerBlocked { deadline, sequence });
                }
            }
            ThreadCall::IsAlive | ThreadCall::GetPriority | ThreadCall::SetPriority => {
                unreachable!("Thread object operation uses the interpreter")
            }
        }
        let frame = self
            .engine
            .frames
            .last_mut()
            .expect("selected thread frame");
        if call == ThreadCall::CurrentThread {
            frame
                .stack
                .push(current_thread_result.expect("currentThread returns an object"));
        } else if call != ThreadCall::Yield {
            frame.stack.pop();
        }
        frame.position += 1;
        (
            result.unwrap_or_else(|| Step::Advanced {
                next_pc: self.engine.pc(),
            }),
            yielded,
        )
    }

    fn start_java_thread(&mut self, receiver: ObjectId) -> Result<(), ExecutionError> {
        if self.contexts.len() == MAX_THREADS {
            return Err(ExecutionError::SchedulerContextLimit);
        }
        let object =
            heap_object(&self.engine.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        let root = java_thread::run_method(&self.engine.program, object.class)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let mut context = self
            .prepare_activation(root, Some(Value::Object(receiver)), &[])
            .map_err(|error| match error {
                SchedulerActivationError::FrameLimit => ExecutionError::CallDepthExceeded,
                SchedulerActivationError::IdExhausted => {
                    ExecutionError::SchedulerContextIdExhausted
                }
                SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                _ => ExecutionError::UnsupportedClassOperation,
            })?;
        self.engine.set_thread_state(receiver, ALIVE)?;
        context.guest_thread = Some(receiver);
        let id = context.id;
        self.contexts.push(context);
        self.enqueue_activation(id);
        Ok(())
    }

    fn current_thread_object(&mut self, context_index: usize) -> Result<ObjectId, ExecutionError> {
        let context = &self.contexts[context_index];
        match (context.guest_thread, context.implicit_thread) {
            (Some(id), None) | (None, Some(id)) => return Ok(id),
            (Some(_), Some(_)) => return Err(ExecutionError::InvalidHeapState),
            (None, None) => {}
        }

        let id = self.engine.allocate_object(ClassId::Thread)?;
        java_thread::initialize(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            ThreadConstructor::Default,
            Value::Null,
            java_thread::NORM_PRIORITY,
        )?;
        heap_object_mut(&mut self.engine.objects, id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .construction_complete = true;
        self.engine.set_thread_state(id, ALIVE)?;
        self.contexts[context_index].implicit_thread = Some(id);
        Ok(id)
    }

    pub(super) fn terminate_implicit_thread(&mut self, index: usize) {
        if let Some(id) = self.contexts[index].implicit_thread {
            self.engine
                .set_thread_state(id, TERMINATED)
                .expect("implicit Thread object remains valid");
        }
    }

    pub(super) fn retire_java_thread(&mut self, index: usize) {
        self.terminate_implicit_thread(index);
        if let Some(id) = self.contexts[index].guest_thread {
            self.engine
                .set_thread_state(id, TERMINATED)
                .expect("live Thread object");
            self.contexts.remove(index);
        }
    }
}

pub(super) fn is_sleep_continuation(program: &IntProgram, frame: &IntFrame) -> bool {
    frame.position > 0
        && program.methods[frame.method].instructions[frame.position - 1].op
            == Op::JavaThread(ThreadCall::Sleep)
}

pub(super) fn uses_sleep(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| instruction.op == Op::JavaThread(ThreadCall::Sleep))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_rejects_a_live_thread_without_a_context_association() {
        let archive =
            PackageArchive::open(include_bytes!("../../tests/fixtures/cldc-thread-45_3.jar"))
                .unwrap();
        let program = IntProgram::prepare_session_bundle_from_archive(
            &archive,
            &[
                (b"ThreadProof", b"start", b"()I"),
                (b"ThreadProof", b"observe", b"()I"),
                (b"ThreadProof", b"restart", b"()I"),
            ],
            &[],
        )
        .unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        let index = (0..200)
            .find_map(|_| {
                machine.step();
                machine
                    .contexts
                    .iter()
                    .position(|context| context.guest_thread.is_some())
            })
            .expect("first guest Thread is started");
        let original = machine.checkpoint().unwrap();
        let association = machine.contexts[index].guest_thread.take();
        let identity = machine.engine.program.checkpoint_identity.as_ref().unwrap();
        let forged = encode_scheduler_checkpoint(&machine, identity).unwrap();
        machine.contexts[index].guest_thread = association;

        assert_eq!(
            machine.restore_checkpoint(&forged),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(machine.checkpoint().unwrap(), original);
    }
}
