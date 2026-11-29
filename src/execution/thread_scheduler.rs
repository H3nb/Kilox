// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use java_thread::{ThreadCall, ThreadConstructor, ALIVE, NEW, TERMINATED};

impl SchedulerMachine {
    pub(super) fn step_object_monitor(
        &mut self,
        call: ObjectMonitorCall,
        pc: usize,
        owns_monitor: bool,
        now_nanos: Option<u64>,
    ) -> (Step, bool, Option<SchedulerBlock>) {
        let stack = &self
            .engine
            .frames
            .last()
            .expect("selected thread frame")
            .stack;
        let pop_count = 1 + call.parameters().len();
        let base = stack.len() - pop_count;
        let receiver = stack[base];
        let (millis, nanos) = match call {
            ObjectMonitorCall::WaitTimeout => {
                let Value::Long(m) = stack[base + 1] else {
                    unreachable!("verified wait(J) argument");
                };
                (m, 0)
            }
            ObjectMonitorCall::WaitTimeoutNanos => {
                let (Value::Long(m), Value::Int(n)) = (stack[base + 1], stack[base + 2]) else {
                    unreachable!("verified wait(JI) arguments");
                };
                (m, n)
            }
            _ => (0, 0),
        };
        let Value::Object(object_id) = receiver else {
            return (
                self.engine.throw_implicit_exception(
                    ClassId::NullPointerException,
                    pc,
                    owns_monitor,
                ),
                false,
                None,
            );
        };
        if matches!(
            call,
            ObjectMonitorCall::WaitTimeout | ObjectMonitorCall::WaitTimeoutNanos
        ) && (millis < 0 || !(0..=999_999).contains(&nanos))
        {
            return (
                self.engine.throw_implicit_exception(
                    ClassId::IllegalArgumentException,
                    pc,
                    owns_monitor,
                ),
                false,
                None,
            );
        }
        let thread_id = self.selected.expect("selected scheduler context");
        let Some(obj_index) = object_index(&self.engine.objects, object_id) else {
            return (Step::Failed(ExecutionError::InvalidHeapState), false, None);
        };
        let is_owner = self
            .monitors
            .get(obj_index)
            .and_then(Option::as_ref)
            .is_some_and(|m| m.owner_thread == Some(thread_id) && m.reentry_count > 0);
        if !is_owner {
            return (
                self.engine.throw_implicit_exception(
                    ClassId::IllegalMonitorStateException,
                    pc,
                    owns_monitor,
                ),
                false,
                None,
            );
        }

        let frame = self
            .engine
            .frames
            .last_mut()
            .expect("selected thread frame");
        frame.stack.truncate(base);
        frame.position += 1;

        match call {
            ObjectMonitorCall::Notify => {
                if let Some(target_idx) = self
                    .contexts
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, ctx)| match ctx.blocked {
                        Some(SchedulerBlock::ObjectWait {
                            object, sequence, ..
                        }) if object == object_id => Some((sequence, idx)),
                        _ => None,
                    })
                    .min_by_key(|&(seq, _)| seq)
                    .map(|(_, idx)| idx)
                {
                    if let Some(SchedulerBlock::ObjectWait {
                        object,
                        saved_reentry,
                        ..
                    }) = self.contexts[target_idx].blocked
                    {
                        self.contexts[target_idx].blocked =
                            Some(SchedulerBlock::ObjectWaitReacquire {
                                object,
                                saved_reentry,
                            });
                    }
                }
                (
                    Step::Advanced {
                        next_pc: self.engine.pc(),
                    },
                    false,
                    None,
                )
            }
            ObjectMonitorCall::NotifyAll => {
                for ctx in &mut self.contexts {
                    if let Some(SchedulerBlock::ObjectWait {
                        object,
                        saved_reentry,
                        ..
                    }) = ctx.blocked
                    {
                        if object == object_id {
                            ctx.blocked = Some(SchedulerBlock::ObjectWaitReacquire {
                                object,
                                saved_reentry,
                            });
                        }
                    }
                }
                (
                    Step::Advanced {
                        next_pc: self.engine.pc(),
                    },
                    false,
                    None,
                )
            }
            ObjectMonitorCall::Wait
            | ObjectMonitorCall::WaitTimeout
            | ObjectMonitorCall::WaitTimeoutNanos => {
                let effective_millis = if millis == 0 && nanos > 0 { 1 } else { millis };
                let deadline = if effective_millis > 0 {
                    let base_now = now_nanos.unwrap_or(0);
                    Some(
                        (effective_millis as u64)
                            .saturating_mul(1_000_000)
                            .saturating_add(base_now)
                            .min(MAX_VIRTUAL_NANOS),
                    )
                } else {
                    None
                };
                let sequence = self.next_timer_sequence;
                self.next_timer_sequence = sequence.saturating_add(1);
                let monitor = self.monitors[obj_index]
                    .as_mut()
                    .expect("checked owned monitor");
                let saved_reentry = monitor.reentry_count;
                monitor.owner_thread = None;
                monitor.reentry_count = 0;
                (
                    Step::Advanced {
                        next_pc: self.engine.pc(),
                    },
                    false,
                    Some(SchedulerBlock::ObjectWait {
                        object: object_id,
                        saved_reentry,
                        deadline,
                        sequence,
                    }),
                )
            }
        }
    }

    pub(super) fn step_java_thread(
        &mut self,
        call: ThreadCall,
        pc: usize,
        owns_monitor: bool,
        now_nanos: Option<u64>,
    ) -> (Step, bool, Option<SchedulerBlock>) {
        let operand = self
            .engine
            .frames
            .last()
            .expect("selected thread frame")
            .stack
            .last()
            .copied();
        let mut result = None;
        let mut pushed_value = None;
        let mut yielded = false;
        let mut explicit_block = None;
        let mut pop_count = 1usize;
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
                            None,
                        );
                    }
                    _ => unreachable!("verified Thread receiver"),
                };
                let Some(state) = self.engine.thread_state(receiver) else {
                    return (Step::Failed(ExecutionError::InvalidHeapState), false, None);
                };
                if state != NEW {
                    return (
                        self.engine.throw_implicit_exception(
                            ClassId::IllegalThreadStateException,
                            pc,
                            owns_monitor,
                        ),
                        false,
                        None,
                    );
                }
                if let Err(reason) = self.start_java_thread(receiver) {
                    return (Step::Failed(reason), false, None);
                }
            }
            ThreadCall::CurrentThread => {
                pop_count = 0;
                let thread_id = self.selected.expect("selected scheduler context");
                let Some(index) = self.context_index(thread_id) else {
                    return (Step::Failed(ExecutionError::InvalidHeapState), false, None);
                };
                match self.current_thread_object(index) {
                    Ok(id) => pushed_value = Some(Value::Object(id)),
                    Err(reason) => return (Step::Failed(reason), false, None),
                }
            }
            ThreadCall::ActiveCount => {
                pop_count = 0;
                let live = self
                    .contexts
                    .iter()
                    .filter(|ctx| ctx.terminal.is_none())
                    .count();
                pushed_value = Some(Value::Int(live as i32));
            }
            ThreadCall::Yield => {
                pop_count = 0;
                yielded = true;
            }
            ThreadCall::Join | ThreadCall::JoinTimeout => {
                let stack = &self
                    .engine
                    .frames
                    .last()
                    .expect("selected thread frame")
                    .stack;
                pop_count = if call == ThreadCall::JoinTimeout {
                    2
                } else {
                    1
                };
                let base = stack.len() - pop_count;
                let receiver = match stack[base] {
                    Value::Object(id) => id,
                    Value::Null => {
                        return (
                            self.engine.throw_implicit_exception(
                                ClassId::NullPointerException,
                                pc,
                                owns_monitor,
                            ),
                            false,
                            None,
                        );
                    }
                    _ => unreachable!("verified Thread receiver"),
                };
                let millis = if call == ThreadCall::JoinTimeout {
                    let Value::Long(m) = stack[base + 1] else {
                        unreachable!("verified Thread.join(J) argument");
                    };
                    if m < 0 {
                        return (
                            self.engine.throw_implicit_exception(
                                ClassId::IllegalArgumentException,
                                pc,
                                owns_monitor,
                            ),
                            false,
                            None,
                        );
                    }
                    m
                } else {
                    0
                };
                let Some(state) = self.engine.thread_state(receiver) else {
                    return (Step::Failed(ExecutionError::InvalidHeapState), false, None);
                };
                if state == ALIVE {
                    let deadline = if millis > 0 {
                        let base_now = now_nanos.unwrap_or(0);
                        Some(
                            (millis as u64)
                                .saturating_mul(1_000_000)
                                .saturating_add(base_now)
                                .min(MAX_VIRTUAL_NANOS),
                        )
                    } else {
                        None
                    };
                    let sequence = self.next_timer_sequence;
                    self.next_timer_sequence = sequence.saturating_add(1);
                    explicit_block = Some(SchedulerBlock::ThreadJoin {
                        thread: receiver,
                        deadline,
                        sequence,
                    });
                }
            }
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
                        None,
                    );
                }
                if millis == 0 {
                    yielded = true;
                } else {
                    let Some(now) = now_nanos else {
                        return (
                            Step::Failed(ExecutionError::SessionServiceUnavailable),
                            false,
                            None,
                        );
                    };
                    let deadline = (millis as u64)
                        .checked_mul(1_000_000)
                        .and_then(|nanos| now.checked_add(nanos))
                        .filter(|deadline| *deadline <= MAX_VIRTUAL_NANOS);
                    let sequence = self.next_timer_sequence;
                    let (Some(deadline), Some(next)) = (deadline, sequence.checked_add(1)) else {
                        return (
                            Step::Failed(ExecutionError::SessionServiceRejected),
                            false,
                            None,
                        );
                    };
                    self.next_timer_sequence = next;
                    result = Some(Step::TimerBlocked { deadline, sequence });
                }
            }
            ThreadCall::Interrupt => {
                pop_count = 1;
                if operand == Some(Value::Null) {
                    return (
                        self.engine.throw_implicit_exception(
                            ClassId::NullPointerException,
                            pc,
                            owns_monitor,
                        ),
                        false,
                        None,
                    );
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
        let new_len = frame.stack.len() - pop_count;
        frame.stack.truncate(new_len);
        if let Some(value) = pushed_value {
            frame.stack.push(value);
        }
        frame.position += 1;
        (
            result.unwrap_or_else(|| Step::Advanced {
                next_pc: self.engine.pc(),
            }),
            yielded,
            explicit_block,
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

    pub(super) fn wake_thread_joiners(&mut self, finished_thread: ObjectId) {
        let mut woke = false;
        for ctx in &mut self.contexts {
            if matches!(
                ctx.blocked,
                Some(SchedulerBlock::ThreadJoin { thread, .. }) if thread == finished_thread
            ) {
                ctx.blocked = None;
                self.ready.push_back(ctx.id);
                woke = true;
            }
        }
        if woke && self.selected.is_none() {
            self.select_next();
        }
    }

    pub(super) fn terminate_implicit_thread(&mut self, index: usize) {
        if let Some(id) = self.contexts[index].implicit_thread {
            self.engine
                .set_thread_state(id, TERMINATED)
                .expect("implicit Thread object remains valid");
            self.wake_thread_joiners(id);
        }
    }

    pub(super) fn retire_java_thread(&mut self, index: usize) {
        self.terminate_implicit_thread(index);
        if let Some(id) = self.contexts[index].guest_thread {
            self.engine
                .set_thread_state(id, TERMINATED)
                .expect("live Thread object");
            self.contexts.remove(index);
            self.wake_thread_joiners(id);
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
