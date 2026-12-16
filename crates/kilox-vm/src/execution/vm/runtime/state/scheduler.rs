// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::PendingHostCall;

pub struct SchedulerInstructionContext<'a, 'services> {
    pub thread_id: u64,
    pub current_thread: Option<ObjectId>,
    pub contexts: &'a [SchedulerContext],
    /// True only for claims that remain explicit after subtracting active
    /// synchronized-method frames for this context.
    pub owns_monitor: bool,
    pub monitors: &'a mut [Option<MonitorRecord>],
    pub active_monitors: &'a mut Vec<usize>,
    pub next_timer_sequence: &'a mut u64,
    pub session_services: Option<&'services mut dyn SessionServiceHandler>,
}

impl<'context, 'services> SchedulerInstructionContext<'context, 'services> {
    pub fn reborrowed_session_services<'borrow>(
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

#[derive(Debug, Clone)]
pub struct SchedulerContext {
    pub id: u64,
    pub root_method: usize,
    pub guest_thread: Option<ObjectId>,
    pub implicit_thread: Option<ObjectId>,
    pub frames: Vec<IntFrame>,
    pub thread_stack: ThreadStack,
    pub blocked: Option<SchedulerBlock>,
    pub terminal: Option<SchedulerTerminalOutcome>,
    pub pending_sync_entry: bool,
}

impl PartialEq for SchedulerContext {
    fn eq(&self, other: &Self) -> bool {
        let live_len = live_stack_len(&self.frames);
        self.id == other.id
            && self.root_method == other.root_method
            && self.guest_thread == other.guest_thread
            && self.implicit_thread == other.implicit_thread
            && self.frames == other.frames
            && self.thread_stack.active_eq(&other.thread_stack, live_len)
            && self.blocked == other.blocked
            && self.terminal == other.terminal
            && self.pending_sync_entry == other.pending_sync_entry
    }
}

impl Eq for SchedulerContext {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerBlock {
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

/// Transient, deterministic execution counters for diagnosing VM hot/slow path balance.
/// Not serialized into snapshots; reset to defaults on snapshot restore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExecutionStats {
    pub hot_burst_entries: u64,
    pub hot_burst_steps: u64,
    pub slow_steps: u64,
    pub yield_count: u64,
    pub spin_yield_early_stops: u64,
    pub paint_steps: u64,
}

/// Deterministic equal-priority scheduler for a single shared program and heap.
#[derive(Debug)]
pub struct SchedulerMachine {
    pub engine: IntMachine,
    pub contexts: Vec<SchedulerContext>,
    pub monitors: Vec<Option<MonitorRecord>>,
    pub active_monitors: Vec<usize>,
    pub has_class_init_waiters: bool,
    pub ready: VecDeque<u64>,
    pub selected: Option<u64>,
    pub quantum: u8,
    pub remaining_quantum: u8,
    pub priority_skips: BTreeMap<u64, u16>,
    pub next_thread_id: u64,
    pub next_timer_sequence: u64,
    pub failure: Option<SchedulerFailure>,
    pub executed_steps: u64,
    /// Transient host pacing hint set when `run_with_session` stopped early on
    /// a detected `currentTimeMillis()` + `Thread.yield()` clock spin.
    pub last_run_spin_yielded: bool,
    /// Transient, deterministic execution counters (not serialized in snapshots).
    pub execution_stats: ExecutionStats,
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
            && self.foreground_override() == other.foreground_override()
            && self.failure == other.failure
    }
}

impl Eq for SchedulerMachine {}
