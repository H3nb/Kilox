// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::PendingHostCall;

pub(in crate::execution) struct SchedulerInstructionContext<'a, 'services> {
    pub(in crate::execution) thread_id: u64,
    pub(in crate::execution) current_thread: Option<ObjectId>,
    pub(in crate::execution) contexts: &'a [SchedulerContext],
    /// True only for claims that remain explicit after subtracting active
    /// synchronized-method frames for this context.
    pub(in crate::execution) owns_monitor: bool,
    pub(in crate::execution) monitors: &'a mut [Option<MonitorRecord>],
    pub(in crate::execution) active_monitors: &'a mut Vec<usize>,
    pub(in crate::execution) next_timer_sequence: &'a mut u64,
    pub(in crate::execution) session_services: Option<&'services mut dyn SessionServiceHandler>,
}

impl<'context, 'services> SchedulerInstructionContext<'context, 'services> {
    pub(in crate::execution) fn reborrowed_session_services<'borrow>(
        &'borrow mut self,
    ) -> Option<&'borrow mut (dyn SessionServiceHandler + 'borrow)>
    where
        'services: 'borrow,
    {
        match self.session_services.as_mut() {
            Some(services) => Some(&mut **services),
            None => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerTerminalOutcome {
    Returned(i32),
    ReturnedVoid,
    Uncaught(ObjectId),
    HostTerminated(HostTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerThreadState {
    Ready,
    Running,
    /// Waiting in this object's entry queue; the context will retry monitorenter.
    BlockedOnMonitor(ObjectId),
    /// Waiting for a Canvas serviceRepaints call to complete.
    WaitingForRepaints(ObjectId),
    WaitingForClassInitialization(u16),
    WaitingForTimer {
        deadline: u64,
    },
    WaitingForHost,
    Terminated(SchedulerTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerFailure {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: ExecutionError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerHostPrecondition {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: HostPreconditionFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerStep {
    /// Global collection leaves guest PCs, virtual time and the selected quantum unchanged.
    GarbageCollected {
        objects: usize,
    },
    Advanced {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Returned {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        value: i32,
    },
    ReturnedVoid {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Uncaught {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: HostObjectHandle,
    },
    /// Contended monitorenter blocked this context without consuming its operand or PC.
    MonitorBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: ObjectId,
    },
    ClassInitializationBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        class_index: u16,
    },
    TimerBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        deadline: u64,
    },
    HostRequested {
        thread_id: u64,
        request: HostRequest,
    },
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
    ExecutionFailed(SchedulerFailure),
    AlreadyFailed(SchedulerFailure),
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerRunStop {
    BudgetExhausted,
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
    ExecutionFailed(SchedulerFailure),
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerActivationError {
    InvalidRoot,
    InvalidReceiver,
    UnpreparedCallback,
    InvalidArgument,
    RootStillActive,
    ExecutionFailed,
    FrameLimit,
    IdExhausted,
    AllocationFailed,
    Paused,
    ContextLimit,
    InvalidContext,
    ContextStillActive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct SchedulerContext {
    pub(in crate::execution) id: u64,
    pub(in crate::execution) root_method: usize,
    pub(in crate::execution) guest_thread: Option<ObjectId>,
    pub(in crate::execution) implicit_thread: Option<ObjectId>,
    pub(in crate::execution) frames: Vec<IntFrame>,
    pub(in crate::execution) blocked: Option<SchedulerBlock>,
    pub(in crate::execution) terminal: Option<SchedulerTerminalOutcome>,
    pub(in crate::execution) pending_sync_entry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum SchedulerBlock {
    Monitor(ObjectId),
    ObjectWait {
        object: ObjectId,
        saved_reentry: u32,
        deadline: Option<u64>,
        sequence: u64,
    },
    ObjectWaitReacquire {
        object: ObjectId,
        saved_reentry: u32,
    },
    ThreadJoin {
        thread: ObjectId,
        deadline: Option<u64>,
        sequence: u64,
    },
    ServiceRepaints(ObjectId),
    ClassInitialization(u16),
    Timer {
        deadline: u64,
        sequence: u64,
    },
    Host(PendingHostCall),
}

/// Deterministic equal-priority scheduler for a single shared program and heap.
#[derive(Debug)]
pub struct SchedulerMachine {
    pub(in crate::execution) engine: IntMachine,
    pub(in crate::execution) contexts: Vec<SchedulerContext>,
    pub(in crate::execution) monitors: Vec<Option<MonitorRecord>>,
    pub(in crate::execution) active_monitors: Vec<usize>,
    pub(in crate::execution) has_class_init_waiters: bool,
    pub(in crate::execution) ready: VecDeque<u64>,
    pub(in crate::execution) selected: Option<u64>,
    pub(in crate::execution) quantum: u8,
    pub(in crate::execution) remaining_quantum: u8,
    pub(in crate::execution) priority_skips: BTreeMap<u64, u16>,
    pub(in crate::execution) next_thread_id: u64,
    pub(in crate::execution) next_timer_sequence: u64,
    pub(in crate::execution) ui_foreground_override: Option<bool>,
    pub(in crate::execution) failure: Option<SchedulerFailure>,
    pub(in crate::execution) executed_steps: u64,
}

impl PartialEq for SchedulerMachine {
    fn eq(&self, other: &Self) -> bool {
        self.engine == other.engine
            && self.contexts == other.contexts
            && self.monitors == other.monitors
            && self.ready == other.ready
            && self.selected == other.selected
            && self.remaining_quantum == other.remaining_quantum
            && self.next_thread_id == other.next_thread_id
            && self.next_timer_sequence == other.next_timer_sequence
            && self.ui_foreground_override == other.ui_foreground_override
            && self.failure == other.failure
    }
}

impl Eq for SchedulerMachine {}
