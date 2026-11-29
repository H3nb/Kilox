// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Timer and TimerTask preparation and VM-owned schedule state.

use super::*;

const TIMER: ClassId = ClassId::Timer;
const TASK: ClassId = ClassId::TimerTask;
const WORKER: &[u8] = b"<timer>";
const INVOKE_TASK: usize = 3;
const FINISH_TASK: usize = 4;
const CANCELLED_SLOT: usize = 0;
const ACTIVE_SLOT: usize = 1;

const NEW: i32 = 0;
const ONCE: i32 = 1;
const DELAY: i32 = 2;
const RATE: i32 = 3;
const INACTIVE: i32 = 4;
const NANOS_PER_MILLI: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Schedule,
    ScheduleDate,
    FixedDelay,
    FixedDelayDate,
    FixedRate,
    FixedRateDate,
    CancelTimer,
    CancelTask,
    ExecutionTime,
}

impl Call {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Schedule => (b"schedule", b"(Ljava/util/TimerTask;J)V"),
            Self::ScheduleDate => (b"schedule", b"(Ljava/util/TimerTask;Ljava/util/Date;)V"),
            Self::FixedDelay => (b"schedule", b"(Ljava/util/TimerTask;JJ)V"),
            Self::FixedDelayDate => (b"schedule", b"(Ljava/util/TimerTask;Ljava/util/Date;J)V"),
            Self::FixedRate => (b"scheduleAtFixedRate", b"(Ljava/util/TimerTask;JJ)V"),
            Self::FixedRateDate => (
                b"scheduleAtFixedRate",
                b"(Ljava/util/TimerTask;Ljava/util/Date;J)V",
            ),
            Self::CancelTimer => (b"cancel", b"()V"),
            Self::CancelTask => (b"cancel", b"()Z"),
            Self::ExecutionTime => (b"scheduledExecutionTime", b"()J"),
        }
    }

    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::CancelTask | Self::ExecutionTime => TASK,
            _ => TIMER,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Long, Reference};
        match self {
            Self::Schedule => &[Reference(TASK), Long],
            Self::ScheduleDate => &[Reference(TASK), Reference(ClassId::Object)],
            Self::FixedDelay | Self::FixedRate => &[Reference(TASK), Long, Long],
            Self::FixedDelayDate | Self::FixedRateDate => {
                &[Reference(TASK), Reference(ClassId::Object), Long]
            }
            _ => &[],
        }
    }

    pub(super) fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        use ValueType::{Long, Reference};
        let date = environment
            .id_for_name(b"java/util/Date")
            .unwrap_or(ClassId::Object);
        match self {
            Self::ScheduleDate => vec![Reference(TASK), Reference(date)],
            Self::FixedDelayDate | Self::FixedRateDate => {
                vec![Reference(TASK), Reference(date), Long]
            }
            _ => self.parameters().to_vec(),
        }
    }

    pub(super) fn is_date_schedule(self) -> bool {
        matches!(
            self,
            Self::ScheduleDate | Self::FixedDelayDate | Self::FixedRateDate
        )
    }

    pub(super) fn result(self) -> ReturnType {
        match self {
            Self::CancelTask => ReturnType::Int,
            Self::ExecutionTime => ReturnType::Long,
            _ => ReturnType::Void,
        }
    }

    fn schedule_mode(self) -> Option<i32> {
        match self {
            Self::Schedule | Self::ScheduleDate => Some(ONCE),
            Self::FixedDelay | Self::FixedDelayDate => Some(DELAY),
            Self::FixedRate | Self::FixedRateDate => Some(RATE),
            _ => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        self.schedule_mode().is_some()
            && matches!(
                class,
                ClassId::NullPointerException
                    | ClassId::IllegalArgumentException
                    | ClassId::IllegalStateException
            )
    }
}

const TIMER_CALLS: [Call; 7] = [
    Call::Schedule,
    Call::ScheduleDate,
    Call::FixedDelay,
    Call::FixedDelayDate,
    Call::FixedRate,
    Call::FixedRateDate,
    Call::CancelTimer,
];
const TASK_CALLS: [Call; 2] = [Call::CancelTask, Call::ExecutionTime];

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, TIMER | TASK)
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    for (id, name, calls, extras, flags) in [
        (
            TIMER,
            b"java/util/Timer".as_slice(),
            TIMER_CALLS.as_slice(),
            None,
            1,
        ),
        (
            TASK,
            b"java/util/TimerTask".as_slice(),
            TASK_CALLS.as_slice(),
            Some((b"run".as_slice(), b"()V".as_slice(), 0x0401)),
            0x0401,
        ),
    ] {
        let ctor_flags = if id == TASK { 4 } else { 1 };
        let signatures = std::iter::once((b"<init>".as_slice(), b"()V".as_slice(), ctor_flags))
            .chain(calls.iter().map(|call| {
                let (name, descriptor) = call.signature();
                (name, descriptor, 1)
            }))
            .chain(extras);
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: flags,
            superclass: Some(ClassId::Object),
            interfaces: if id == TASK {
                vec![ClassId::Runnable]
            } else {
                Vec::new()
            },
            is_interface: false,
            is_abstract: id == TASK,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: signatures
                .map(|(name, descriptor, access_flags)| MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags,
                    program_method: None,
                })
                .collect(),
        });
    }
}

pub(super) fn enable_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    use ValueType::{Int, Long, Reference};
    let timer_fields: &[(&[u8], &[u8], ValueType)] = &[
        (b"cancelled", b"I", Int),
        (b"active", b"Ljava/util/TimerTask;", Reference(TASK)),
    ];
    let task_fields: &[(&[u8], &[u8], ValueType)] = &[
        (b"state", b"I", Int),
        (b"timer", b"Ljava/util/Timer;", Reference(TIMER)),
        (b"due", b"J", Long),
        (b"period", b"J", Long),
        (b"registration", b"J", Long),
        (b"lastExecution", b"J", Long),
    ];
    let layouts = [(TIMER, timer_fields), (TASK, task_fields)];
    if fields.len()
        + layouts
            .iter()
            .map(|(_, layout)| layout.len())
            .sum::<usize>()
        > environment.bundle_limits().fields
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    for (owner, layout) in layouts {
        let start = fields.len();
        fields
            .try_reserve(layout.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        fields.extend(
            layout
                .iter()
                .enumerate()
                .map(|(slot, &(name, descriptor, value_type))| FieldProgram {
                    owner,
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    value_type,
                    constant_value: None,
                    access_flags: 2,
                    is_static: false,
                    slot,
                }),
        );
        let info = environment.class_mut(owner).expect("timer type");
        info.instance_layout = (start..fields.len()).collect();
        info.instance_field_count = layout.len();
    }
    rebuild_instance_layouts(environment, fields)
}

pub(super) fn has_layout(environment: &ClassEnvironment, class: ClassId) -> bool {
    environment
        .class(class)
        .is_some_and(|class| !class.instance_layout.is_empty())
}

pub(super) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|entry| {
            matches!(entry, Constant::Class { name_index } if matches!(
                class.utf8_bytes(*name_index),
                Some(b"java/util/Timer" | b"java/util/TimerTask")
            ))
        })
    })
}

pub(super) fn enqueue(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = &queue
        .environment
        .class(owner)
        .expect("registered timer type")
        .methods[index];
    if let Some(method) = declaration.program_method {
        return Ok(method);
    }
    let method = if declaration.name == b"<init>" {
        let mut constructor = bootstrap_super_constructor(owner, 1);
        constructor.access_flags = declaration.access_flags;
        constructor
    } else {
        let calls = if owner == TIMER {
            TIMER_CALLS.as_slice()
        } else {
            TASK_CALLS.as_slice()
        };
        let call = calls
            .iter()
            .copied()
            .find(|call| {
                call.signature()
                    == (
                        declaration.name.as_slice(),
                        declaration.descriptor.as_slice(),
                    )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if call.schedule_mode().is_some() {
            prepare_worker(queue, pc)?;
        }
        let params = call.parameters_in(queue.environment);
        let mut local = 1;
        let mut ops = vec![Op::LoadReference(0)];
        for parameter in &params {
            ops.push(match parameter {
                ValueType::Reference(_) => Op::LoadReference(local),
                ValueType::Long => Op::LoadLong(local),
                _ => unreachable!("timer parameter type"),
            });
            local += parameter.local_slots();
        }
        ops.push(Op::TimerCall(call));
        ops.push(match call.result() {
            ReturnType::Int => Op::ReturnInt,
            ReturnType::Long => Op::ReturnLong,
            ReturnType::Void => Op::ReturnVoid,
            _ => unreachable!("timer result type"),
        });
        let (name, descriptor) = call.signature();
        method(owner, name, descriptor, &params, call.result(), ops)
    };
    let method_id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("registered timer type")
        .methods[index]
        .program_method = Some(method_id);
    Ok(method_id)
}

fn prepare_worker(queue: &mut BundleMethodQueue<'_, '_>, pc: usize) -> Result<(), PrepareError> {
    if queue.methods.iter().flatten().any(is_worker) {
        return Ok(());
    }
    let receivers: Vec<_> = queue
        .environment
        .users
        .iter()
        .filter(|class| !class.is_abstract && queue.environment.is_assignable(class.id, TASK))
        .map(|class| class.id)
        .collect();
    let mut targets = Vec::new();
    for class in receivers {
        let Some((owner, index)) =
            select_class_implementation(queue.environment, class, b"run", b"()V")
        else {
            continue;
        };
        let declaration = &queue
            .environment
            .class(owner)
            .expect("run declaring class")
            .methods[index];
        if declaration.access_flags & 0x0401 == 1 {
            let target = enqueue_bundle_method(owner, index, queue, pc)?;
            targets.push((class, target));
        }
    }
    if targets.is_empty() {
        return Ok(());
    }
    let site = queue.call_sites.len();
    queue.call_sites.push(CallSiteProgram {
        owner: TASK,
        kind: CallKind::Virtual,
        name: b"run".to_vec(),
        descriptor: b"()V".to_vec(),
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        targets,
    });
    queue.methods.push(Some(method(
        TIMER,
        WORKER,
        b"()V",
        &[],
        ReturnType::Void,
        vec![
            Op::TimerPoll,
            Op::Duplicate,
            Op::NullBranch(true, 6),
            Op::CallInstance(site),
            Op::TimerFinish,
            Op::Goto(0),
            Op::Pop,
            Op::ReturnVoid,
        ],
    )));
    Ok(())
}

fn method(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    parameters: &[ValueType],
    return_type: ReturnType,
    ops: Vec<Op>,
) -> MethodProgram {
    let max_locals = 1 + parameters.iter().map(|ty| ty.local_slots()).sum::<usize>();
    MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: max_locals.max(2),
        max_locals,
        parameters: parameters.to_vec(),
        return_type,
        owner,
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(super) fn is_worker(method: &MethodProgram) -> bool {
    method.owner == TIMER && method.name == WORKER
}

fn worker_site(program: &IntProgram) -> Option<(usize, &CallSiteProgram)> {
    let method = program.methods.iter().position(is_worker)?;
    let Op::CallInstance(site) = program.methods[method].instructions[INVOKE_TASK].op else {
        unreachable!("Timer worker virtual dispatch");
    };
    Some((method, &program.call_sites[site]))
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    is_class(method.owner) && !method.constructor
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.methods.iter().any(resumable_frame)
}

#[derive(Clone, Copy)]
struct Task {
    state: i32,
    timer: Value,
    due: i64,
    period: i64,
    sequence: i64,
    last: i64,
}

impl Task {
    fn read(fields: &[Value]) -> Option<Self> {
        let [Value::Int(state), timer, Value::Long(due), Value::Long(period), Value::Long(sequence), Value::Long(last), ..] =
            fields
        else {
            return None;
        };
        Some(Self {
            state: *state,
            timer: *timer,
            due: *due,
            period: *period,
            sequence: *sequence,
            last: *last,
        })
    }

    fn write(self, fields: &mut [Value]) {
        fields[..6].copy_from_slice(&[
            Value::Int(self.state),
            self.timer,
            Value::Long(self.due),
            Value::Long(self.period),
            Value::Long(self.sequence),
            Value::Long(self.last),
        ]);
    }

    fn pending(self) -> bool {
        matches!(self.state, ONCE | DELAY | RATE)
    }

    fn stop(&mut self) {
        self.state = INACTIVE;
        self.due = 0;
        self.period = 0;
        self.sequence = 0;
    }

    fn deadline(self) -> Option<u64> {
        u64::try_from(self.due)
            .ok()?
            .checked_mul(NANOS_PER_MILLI)
            .filter(|time| *time <= MAX_VIRTUAL_NANOS)
    }
}

fn task_state(object: &ObjectRecord, environment: &ClassEnvironment) -> Option<Task> {
    if (object.construction_complete || matches!(object.class, ClassId::User(_)))
        && environment.is_class_assignable(object.class, TASK)
    {
        Task::read(object.instance_fields()?)
    } else {
        None
    }
}

fn next_task(
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
    timer: ObjectId,
) -> Option<(ObjectId, Task)> {
    objects
        .iter()
        .filter_map(|object| {
            let task = task_state(object, environment)?;
            (task.pending() && task.timer == Value::Object(timer)).then_some((object.id, task))
        })
        .min_by_key(|(_, task)| (task.due, task.sequence))
}

pub(super) fn pending_tasks<'a>(
    program: &'a IntProgram,
    objects: &'a [ObjectRecord],
) -> impl Iterator<Item = ObjectId> + 'a {
    objects.iter().filter_map(|object| {
        task_state(object, &program.class_environment)
            .filter(|task| task.pending())
            .map(|_| object.id)
    })
}

impl SchedulerMachine {
    fn timer_fields(&self, id: ObjectId) -> &[Value] {
        heap_object(&self.engine.objects, id)
            .and_then(ObjectRecord::instance_fields)
            .expect("validated Timer fields")
    }

    fn timer_fields_mut(&mut self, id: ObjectId) -> &mut [Value] {
        heap_object_mut(&mut self.engine.objects, id)
            .and_then(ObjectRecord::instance_fields_mut)
            .expect("validated Timer fields")
    }

    fn task(&self, id: ObjectId) -> Task {
        let object = heap_object(&self.engine.objects, id).expect("validated TimerTask");
        task_state(object, &self.engine.program.class_environment).expect("initialized TimerTask")
    }

    fn next_task(&self, timer: ObjectId) -> Option<(ObjectId, Task)> {
        next_task(
            &self.engine.objects,
            &self.engine.program.class_environment,
            timer,
        )
    }

    fn worker_index(&self, timer: ObjectId) -> Option<usize> {
        self.contexts.iter().position(|context| {
            if !is_worker(&self.engine.program.methods[context.root_method]) {
                return false;
            }
            let frames = if Some(context.id) == self.selected && context.frames.is_empty() {
                &self.engine.frames
            } else {
                &context.frames
            };
            frames.first().and_then(|frame| frame.invocation_receiver) == Some(timer)
        })
    }

    fn refresh_worker(&mut self, timer: ObjectId) {
        let Some(index) = self.worker_index(timer) else {
            return;
        };
        let context = &self.contexts[index];
        if context.frames.len() != 1
            || context.frames[0].position != 0
            || !matches!(context.blocked, Some(SchedulerBlock::Timer { .. }))
        {
            return;
        }
        let wait = self.next_task(timer).and_then(|(_, task)| {
            Some(SchedulerBlock::Timer {
                deadline: task.deadline()?,
                sequence: task.sequence as u64,
            })
        });
        let context = &mut self.contexts[index];
        context.blocked = wait;
        if wait.is_none() {
            self.ready.push_back(context.id);
        }
    }

    fn schedule_task(
        &mut self,
        timer: ObjectId,
        id: ObjectId,
        mode: i32,
        due: i64,
        period: i64,
        now: u64,
    ) -> Result<(), StringFault> {
        let mut task = self.task(id);
        if self.timer_fields(timer)[CANCELLED_SLOT] != Value::Int(0) || task.state != NEW {
            return Err(StringFault::Guest(ClassId::IllegalStateException));
        }
        let sequence = i64::try_from(self.next_timer_sequence)
            .map_err(|_| ExecutionError::SessionServiceRejected)?;
        task.state = mode;
        task.timer = Value::Object(timer);
        task.due = due;
        task.period = period;
        task.sequence = sequence;
        let (method, site) =
            worker_site(&self.engine.program).ok_or(ExecutionError::UnsupportedClassOperation)?;
        let class = heap_object(&self.engine.objects, id)
            .expect("task receiver")
            .class;
        if !site.targets.iter().any(|&(target, _)| target == class) {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let context = if task.deadline().is_some() && self.worker_index(timer).is_none() {
            if self.contexts.len() == MAX_THREADS {
                return Err(ExecutionError::SchedulerContextLimit.into());
            }
            let mut activation = self
                .prepare_activation(method, Some(Value::Object(timer)), &[])
                .map_err(|error| match error {
                    SchedulerActivationError::FrameLimit => ExecutionError::CallDepthExceeded,
                    SchedulerActivationError::IdExhausted => {
                        ExecutionError::SchedulerContextIdExhausted
                    }
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                })?;
            activation.blocked =
                task.deadline()
                    .filter(|deadline| *deadline > now)
                    .map(|deadline| SchedulerBlock::Timer {
                        deadline,
                        sequence: task.sequence as u64,
                    });
            Some(activation)
        } else {
            None
        };
        task.write(self.timer_fields_mut(id));
        self.next_timer_sequence += 1;
        if let Some(context) = context {
            let id = context.id;
            let waiting = context.blocked.is_some();
            self.contexts.push(context);
            if waiting {
                self.next_thread_id += 1;
            } else {
                self.enqueue_activation(id);
            }
        } else {
            self.refresh_worker(timer);
        }
        Ok(())
    }

    fn cancel_timer(&mut self, timer: ObjectId) {
        let fields = self.timer_fields_mut(timer);
        fields[CANCELLED_SLOT] = Value::Int(1);
        let active = fields[ACTIVE_SLOT];
        let environment = &self.engine.program.class_environment;
        for object in &mut self.engine.objects {
            let Some(mut task) = task_state(object, environment) else {
                continue;
            };
            if task.timer == Value::Object(timer) {
                task.stop();
                if active != Value::Object(object.id) {
                    task.timer = Value::Null;
                }
                task.write(
                    object
                        .instance_fields_mut()
                        .expect("validated TimerTask layout"),
                );
            }
        }
        self.refresh_worker(timer);
    }

    fn cancel_task(&mut self, id: ObjectId) -> Value {
        let mut task = self.task(id);
        let pending = task.pending();
        task.stop();
        if let Value::Object(timer) = task.timer {
            if self.timer_fields(timer)[ACTIVE_SLOT] != Value::Object(id) {
                task.timer = Value::Null;
            }
            task.write(self.timer_fields_mut(id));
            self.refresh_worker(timer);
        } else {
            task.write(self.timer_fields_mut(id));
        }
        Value::Int(i32::from(pending))
    }

    fn timer_call(
        &mut self,
        call: Call,
        args: [Value; 4],
        now: Option<u64>,
    ) -> Result<Option<Value>, StringFault> {
        let Value::Object(receiver) = args[0] else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let result = match call {
            Call::CancelTimer => {
                self.cancel_timer(receiver);
                None
            }
            Call::CancelTask => Some(self.cancel_task(receiver)),
            Call::ExecutionTime => Some(Value::Long(self.task(receiver).last)),
            _ => {
                let task = match args[1] {
                    Value::Object(id) => id,
                    Value::Null => return Err(StringFault::Guest(ClassId::NullPointerException)),
                    _ => unreachable!("TimerTask argument"),
                };
                let delay = if call.is_date_schedule() {
                    let date_id = match args[2] {
                        Value::Object(id) => id,
                        Value::Null => {
                            return Err(StringFault::Guest(ClassId::NullPointerException))
                        }
                        _ => unreachable!("Timer Date argument"),
                    };
                    let date_ms = match heap_object(&self.engine.objects, date_id)
                        .and_then(ObjectRecord::instance_fields)
                        .and_then(|fields| fields.first())
                    {
                        Some(Value::Long(ms)) => *ms,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                    if date_ms < 0 {
                        return Err(StringFault::Guest(ClassId::IllegalArgumentException));
                    }
                    let now_ms = (now.unwrap_or(0) / NANOS_PER_MILLI) as i64;
                    (date_ms - now_ms).max(0)
                } else {
                    let Value::Long(delay) = args[2] else {
                        unreachable!("Timer delay");
                    };
                    delay
                };
                let mode = call.schedule_mode().expect("scheduling operation");
                let period = if mode == ONCE {
                    0
                } else {
                    let Value::Long(period) = args[3] else {
                        unreachable!("Timer period");
                    };
                    if period <= 0 {
                        return Err(StringFault::Guest(ClassId::IllegalArgumentException));
                    }
                    period
                };
                let now = now.ok_or(ExecutionError::SessionServiceUnavailable)?;
                let due = ((now / NANOS_PER_MILLI) as i64)
                    .checked_add(delay)
                    .filter(|_| delay >= 0)
                    .ok_or(StringFault::Guest(ClassId::IllegalArgumentException))?;
                self.schedule_task(receiver, task, mode, due, period, now)?;
                None
            }
        };
        Ok(result)
    }

    pub(super) fn step_timer(
        &mut self,
        op: Op,
        pc: usize,
        owns_monitor: bool,
        now: Option<u64>,
    ) -> Step {
        let frame = self.engine.frames.last().expect("timer frame");
        let receiver = frame.invocation_receiver.expect("timer receiver");
        let (pop, result) = match op {
            Op::TimerCall(call) => {
                let count = call.parameters().len() + 1;
                let mut args = [Value::Null; 4];
                args[..count].copy_from_slice(&frame.stack[frame.stack.len() - count..]);
                (count, self.timer_call(call, args, now))
            }
            Op::TimerPoll => {
                let Some(now) = now else {
                    return Step::Failed(ExecutionError::SessionServiceUnavailable);
                };
                let value = if let Some((id, mut task)) = self.next_task(receiver) {
                    let now_millis = (now / NANOS_PER_MILLI) as i64;
                    if task.due > now_millis {
                        if let Some(deadline) = task.deadline() {
                            return Step::TimerBlocked {
                                deadline,
                                sequence: task.sequence as u64,
                            };
                        }
                        Value::Null
                    } else {
                        let start = if task.state == DELAY {
                            now_millis
                        } else {
                            task.due
                        };
                        task.last = start;
                        if task.state == ONCE {
                            task.stop();
                        } else {
                            task.due = start.saturating_add(task.period);
                        }
                        task.write(self.timer_fields_mut(id));
                        self.timer_fields_mut(receiver)[ACTIVE_SLOT] = Value::Object(id);
                        Value::Object(id)
                    }
                } else {
                    Value::Null
                };
                (0, Ok(Some(value)))
            }
            Op::TimerFinish => {
                self.finish_timer_task(receiver);
                (0, Ok(None))
            }
            _ => unreachable!("timer instruction"),
        };
        match result {
            Ok(value) => {
                let frame = self.engine.frames.last_mut().expect("timer frame");
                frame.stack.truncate(frame.stack.len() - pop);
                frame.stack.extend(value);
                frame.position += 1;
                Step::Advanced {
                    next_pc: self.engine.pc(),
                }
            }
            Err(StringFault::Guest(class)) => {
                self.engine
                    .throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => Step::Failed(reason),
        }
    }

    pub(super) fn rearm_timer_worker(&mut self, timer: ObjectId) -> bool {
        // Another guest context may schedule a task between the idle poll and return.
        if !self
            .next_task(timer)
            .is_some_and(|(_, task)| task.deadline().is_some())
        {
            return false;
        }
        self.engine.frames[0].position = 0;
        true
    }

    fn finish_timer_task(&mut self, timer: ObjectId) {
        if let Value::Object(id) = self.timer_fields(timer)[ACTIVE_SLOT] {
            let mut task = self.task(id);
            if !task.pending() {
                task.timer = Value::Null;
                task.write(self.timer_fields_mut(id));
            }
            self.timer_fields_mut(timer)[ACTIVE_SLOT] = Value::Null;
        }
    }

    pub(super) fn retire_timer_worker(&mut self, index: usize, timer: ObjectId, failed: bool) {
        if failed {
            self.cancel_timer(timer);
            self.finish_timer_task(timer);
        }
        self.terminate_implicit_thread(index);
        self.contexts.remove(index);
    }
}

pub(super) fn worker_receiver(
    program: &IntProgram,
    context: &SchedulerContext,
) -> Option<ObjectId> {
    if is_worker(program.methods.get(context.root_method)?) {
        context.frames.first()?.invocation_receiver
    } else {
        None
    }
}

pub(super) fn is_poll(program: &IntProgram, frame: &IntFrame) -> bool {
    let method = &program.methods[frame.method];
    is_worker(method) && frame.position == 0
}

pub(super) fn validate(
    program: &IntProgram,
    objects: &[ObjectRecord],
    contexts: &[SchedulerContext],
    next_sequence: u64,
) -> Result<(), CheckpointError> {
    let environment = &program.class_environment;
    if !has_layout(environment, TIMER) {
        return Ok(());
    }
    let invalid = CheckpointError::InvalidObjectGraph;
    let mut workers = BTreeMap::new();
    for context in contexts {
        if !is_worker(program.methods.get(context.root_method).ok_or(invalid)?) {
            continue;
        }
        let timer = worker_receiver(program, context).ok_or(invalid)?;
        let fields = heap_object(objects, timer)
            .filter(|object| environment.is_class_assignable(object.class, TIMER))
            .and_then(ObjectRecord::instance_fields)
            .ok_or(invalid)?;
        let frame = &context.frames[0];
        let active = fields[ACTIVE_SLOT];
        let phase_ok = match frame.position {
            1 | 2 => frame.stack.first() == Some(&active),
            INVOKE_TASK => active != Value::Null && frame.stack.last() == Some(&active),
            FINISH_TASK => {
                active != Value::Null
                    && context.frames.get(1).is_none_or(|frame| {
                        frame.invocation_receiver.map(Value::Object) == Some(active)
                    })
            }
            _ => active == Value::Null,
        };
        if workers.insert(timer.0, active).is_some()
            || !phase_ok
            || frame.locals.first() != Some(&Some(Value::Object(timer)))
        {
            return Err(invalid);
        }
        if let Some(SchedulerBlock::Timer { deadline, sequence }) = context.blocked {
            if is_poll(program, frame)
                && !next_task(objects, environment, timer).is_some_and(|(_, task)| {
                    task.deadline() == Some(deadline) && task.sequence as u64 == sequence
                })
            {
                return Err(invalid);
            }
        }
    }
    let site = worker_site(program).map(|(_, site)| site);
    let mut sequences = BTreeMap::new();
    for object in objects {
        if environment.is_class_assignable(object.class, TIMER) {
            let Some([Value::Int(0 | 1), active, ..]) = object.instance_fields() else {
                return Err(invalid);
            };
            if *active != Value::Null && workers.get(&object.id.0) != Some(active) {
                return Err(invalid);
            }
            if let Value::Object(id) = *active {
                if !heap_object(objects, id)
                    .and_then(|task| task_state(task, environment))
                    .is_some_and(|task| task.timer == Value::Object(object.id))
                {
                    return Err(invalid);
                }
            }
        }
        if let Some(task) = task_state(object, environment) {
            if task.last < 0 || task.due < 0 || task.period < 0 || task.sequence < 0 {
                return Err(invalid);
            }
            let active = if let Value::Object(timer) = task.timer {
                let timer_object = heap_object(objects, timer)
                    .filter(|object| environment.is_class_assignable(object.class, TIMER))
                    .ok_or(invalid)?;
                let fields = timer_object.instance_fields().ok_or(invalid)?;
                if task.pending()
                    && (fields[CANCELLED_SLOT] != Value::Int(0)
                        || task.deadline().is_some() && !workers.contains_key(&timer.0))
                {
                    return Err(invalid);
                }
                fields[ACTIVE_SLOT] == Value::Object(object.id)
            } else if task.timer == Value::Null {
                false
            } else {
                return Err(invalid);
            };
            if (task.pending() || active)
                && !site.is_some_and(|site| {
                    site.targets.iter().any(|&(class, _)| class == object.class)
                })
            {
                return Err(invalid);
            }
            let valid = match task.state {
                NEW => {
                    task.timer == Value::Null
                        && task.last == 0
                        && task.due == 0
                        && task.period == 0
                        && task.sequence == 0
                }
                ONCE | DELAY | RATE => {
                    task.timer != Value::Null
                        && (task.state == ONCE) == (task.period == 0)
                        && task.sequence > 0
                        && (task.sequence as u64) < next_sequence
                        && sequences.insert(task.sequence, ()).is_none()
                }
                INACTIVE => {
                    (task.timer == Value::Null || active)
                        && task.due == 0
                        && task.period == 0
                        && task.sequence == 0
                }
                _ => false,
            };
            if !valid {
                return Err(invalid);
            }
        }
    }
    Ok(())
}
