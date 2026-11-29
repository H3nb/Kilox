# WP05 virtual concurrency contract and prerequisites

**Status:** W16 design contract with bounded unpublished W17–W22 local
execution/checkpoint experiments. W20 adds explicit object monitor execution;
W21 adds one closed class bundle and dynamic instance calls to the launch-plan
scheduler. W22 adds synchronized guest instance methods using the W20 monitor
records and checkpoint encoding. The current local runtime also binds
`Thread.currentThread()` to scheduler execution contexts. G4 acceptance, the
final CLDC crosswalk, and implementation-use rights remain open.

## Authority and scope

The target remains CLDC 1.1 and MIDP 1.0–2.1, with versioned profile
contracts; JSR 271 / MIDP 3 behavior is not inferred. CLDC 1.1.1
maintenance changes and CLDC amendments take precedence over inherited JVM
rules. The applicable final JSR 139 text and implementation-use rights remain
unresolved; this contract does not close N01 or issue #30. Public API pages are
useful interface evidence, not permission to implement, certify, or distribute
a compatible VM.

Primary reference points:

- Oracle-hosted [CLDC 1.1 `Thread` API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Thread.html):
  `Thread` extends `Object` and implements `Runnable`. Its API covers
  construction, priority, `start`/`run`, `yield`, `sleep`, `interrupt`, `join`,
  liveness, names, and current/active-thread queries. `start` begins `run` and
  rejects a second start; higher priorities are preferred, but the page sets
  no quantum or starvation bound. `sleep(long)` retains monitors and clears
  interrupt status when it throws. CLDC does not require interrupt to cancel
  or clean up pending I/O.
- Oracle-hosted CLDC 1.1 [`Runnable`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Runnable.html)
  and [`Object`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Object.html)
  APIs: `run()V`; monitor ownership for `notify`/`wait`; wait releases all
  claims on that object and reacquires them before returning or throwing;
  `notify` selects an arbitrary waiter without handing off the monitor.
  `Object` also exposes `equals`, `getClass`, `hashCode`, and `toString`; their
  class-identity and string requirements remain beyond the backend.
- [JVMS Second Edition, Oracle-hosted `Threads and Locks`](https://docs.oracle.com/javase/specs/jvms/se6/html/Threads.doc.html),
  §§8.1–8.9 and 8.12–8.14, covers per-thread execution, shared variables,
  locks, synchronization actions, wait sets, and the base lock model. It says
  it was adapted with minimal changes from Java-language material; apply the
  relevant CLDC amendments and do not use it to invent absent CLDC APIs.
- [JVMS Second Edition instruction semantics](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc9.html)
  defines `monitorenter`/`monitorexit`. The [structure chapter](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html),
  §§3.11.8, 3.11.11, and 3.12, covers invocation/return, monitors, and VM
  support for class libraries. `Concepts.doc.html` §2.19 is only an overview.
  The current Rust API's detached-fork rule follows the [standard-library
  `Clone`/`Eq` expectation](https://doc.rust-lang.org/std/clone/trait.Clone.html#clone-and-partialeqeq):
  an equal value's clone is expected to remain equal, so `IntMachine` uses an
  explicit fork operation rather than `Clone`.
- [JVMS Second Edition class-file §4.5](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)
  defines the field `ACC_VOLATILE` flag needed by the proposed progress signal.
  Its execution meaning remains subject to the unresolved CLDC memory-model
  crosswalk.

The official CLDC 1.1 [API class index](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/allclasses-noframe.html)
lists `Thread` and `Runnable`, but not `ThreadGroup`; do not import the Java SE
`ThreadGroup` surface just because the JVMS thread/lock chapter discusses it.
Resolve any additional CLDC or MIDP runtime threading contract from its exact
versioned primary source before claiming support.

## State ownership and scheduling model

One VM owns the shared guest heap, class/static state, virtual clock, monitor
table, host-event boundary, and a bounded table of logical threads. The default
heap limit is 64 simultaneous object records. A MIDlet may opt into the
bounded 256-record profile or a 4096-record profile; each monitor table grows
to the selected record capacity. The 4096-record profile additionally caps
aggregate user-class instance fields at 262,144 slots. This counts field slots
in guest user objects, not arrays or VM-owned UI/resource bodies. Keep the
VM-wide 64-frame limit, add a 64-record logical-thread limit, and preserve the
feature-dependent checkpoint byte limits described in the
[WP03 contract](wp03-checkpoint-contract.md). A blocked context may have linked
indexes in more than one queue (for example, an
`Object.wait` wait-set entry and its timeout timer); each individual index is
bounded by the 64-thread limit. Existing method, code, local and operand-stack
limits remain in force. Frames remain subject to the aggregate VM-wide cap, so
each started live thread consumes at least one of the 64 frame slots. These are
project resource limits, not CLDC maxima; changing them requires compatibility
and restore review. The expanded MIDlet profile raises the live object-record
ceiling and monitor-slot capacity; per-operation, array payload, class, frame,
and thread limits remain in force. Exhaustion stops private launch setup before
execution; mapping Java API allocation or start exhaustion to guest-visible
errors remains a dependency. A thread owns its frame chain, locals, operand
stacks, interrupt status, priority, blocking cause, and terminal outcome.
Logical thread IDs are
VM-owned and monotonic within one execution timeline; do not wrap or reuse an ID
while its VM state is live. Restore replaces the timeline and its counter, so IDs from a
discarded future are no longer valid. Exhaustion is checked before creation
changes the VM. Thread frames cannot read another thread's locals. Guest
references in frames, statics, heap fields, monitor records, and thread-object
associations use the VM's durable object IDs; no Rust address or OS thread ID
is a guest identity. Execution uses one host-side
interpreter driver, not one OS thread per guest thread.

The single-root `IntMachine` has one frame chain, one machine outcome and one
`Option<PendingHostCall>`. A concurrent machine needs one frame chain and
outcome per logical thread, plus shared object/static storage. Keep the existing
interpreter, verifier and instruction meanings; scheduler selection chooses
which thread's next already-validated instruction the interpreter executes.
An instruction transition is atomic with respect to other guest threads. No
native helper may retain an invisible Rust stack across a scheduling boundary.

There are two materially different starting points: implement the Java
`Thread`/`Runnable` API immediately, or first prove the scheduler with a private
launch table. The API-first path depends on class hierarchy, virtual/interface
dispatch, Thread objects and guest error identities that the current engine
lacks. Choose the private launch table as the smaller backend prerequisite; it
must not impersonate `Thread.start()` or count as API support. One interpreter
driver keeps guest scheduling state visible to checkpoints and avoids hidden
OS-thread stacks.

The backend needs one multi-root preparation, not several single-root programs
merged or cloned after preparation. It accepts ordered `(class, name,
descriptor)` static `()I` entry tuples from the prepared closed bundle.
Duplicate qualified tuples are rejected; each tuple must resolve to exactly
one public static method with that descriptor, and every root is validated.
Same-named methods in distinct owners remain distinct roots.
If any root or reachable helper is missing, ambiguous, or unsupported,
preparation rejects the whole launch before execution. The preparer computes
and validates the union of the roots' supported class-bundle call closures.
It assigns one shared deterministic method table; each method has
one program method ID across all roots and helper calls. Launch order is
separate from the shared code table, while the complete ordered root tuple
list is bound into program and snapshot identity.

Each thread has one primary state: `New`, `Ready`, `Running` (the selected
context), `Blocked` with exactly one cause, or `Terminated` with a normal or
uncaught-exception outcome. The eventual CLDC `Thread` API maps to these states:
a `Thread` object may be New before start, and a started context may be ready,
running, blocked entering a monitor, waiting on an object's monitor, sleeping
until a deadline, joining a target, awaiting a modeled host request, or
terminated. CLDC 1.1 declares `Thread()` / `Thread(String)` and
`Thread(Runnable)` / `Thread(Runnable,String)`; `run()` dispatches to the target `Runnable` when
present, and otherwise the base implementation returns. A thread object starts
at most once. `Thread.start()` creates the runnable execution of that object's
dynamically selected `run()V`; directly invoking `run()` is an ordinary method
call. The local runtime binds `currentThread()` in scheduler-backed guest execution. It
returns the associated object in a started `Thread` context, and a stable
VM-owned `Thread` identity for a root or callback context on its first call.
The identity remains a GC root and checkpointed context association, reports
alive while that context is active, and becomes terminated with the context.
The `IntMachine` backend has no scheduler context and returns the explicit
`SchedulerContextRequired` execution failure. `activeCount`, name queries,
`join`, `toString`, and `interrupt` remain prerequisites beyond this slice.
The thread record retains the associated `Thread` object ID,
`Runnable` target/dispatch identity and started state; the current private
launch backend has no guest `Thread` object unless `currentThread()` is used.
An uncaught guest
exception terminates only its own context; it must not corrupt another thread's
frames or the VM's shared state. Application/runtime policy for reporting an
uncaught exception and deciding when a MIDlet session ends is a later WP06
dependency.

Keep runtime execution failures separate from guest exceptions. If a supported
instruction reaches a non-guest execution/resource failure, such as a bounded
frame or object limit, the driver stops globally with a structured
`ExecutionFailed { thread_id, pc, reason }` machine outcome. The failing
instruction is atomic: it changes no frame, PC, operand, heap or static state.
This is a machine failure, not a thread-termination transition; the selected
context remains at the failing PC. Other contexts and shared state remain
inspectable as they stood at failure, but no peer continues after it. Do not
turn the error into a guest `Throwable`, return a normal result, or retry the failing instruction. This terminal
execution-failure state is not checkpoint-eligible; a prior valid checkpoint
remains the recovery point.

CLDC `Object.wait` requires monitor ownership; a non-owner call reports
`IllegalMonitorStateException`, while a null receiver raises
`NullPointerException`. Negative timeout or out-of-range nanosecond
arguments report `IllegalArgumentException`; an interrupt while waiting throws
`InterruptedException` only after the monitor state is restored. `Thread.start`
on an already-started object reports `IllegalThreadStateException`, and
`Object.notify` and `notifyAll` also require ownership and report
`IllegalMonitorStateException`. `setPriority` validates the CLDC priority
range. Implement these as guest
exceptions with their required identities, never as host errors. The CLDC 1.1
API defines `NORM_PRIORITY` as the default-priority constant. New thread
objects inherit the creating thread's priority. CLDC 1.1 section 6.2 preserves
the included J2SE 1.3.1 API semantics, and section 5.1.2 excludes thread groups.
[CLDC 1.1 final specification](https://vsis-www.informatik.uni-hamburg.de/oldServer/teaching/ws-06.07/dbms/materialien/j2me/CLDCSpecification1.1.pdf)
[J2SE 1.3.1 Thread API](https://leopard-adc.pepas.com/documentation/Java/Reference/1.3.1/Java131API_J2SEAndAppleExtensions/api/java/lang/Thread.html)

Scheduling is project policy. The CLDC API says higher-priority threads are
preferred but gives no quantum or starvation bound. Every ready thread has a
CLDC priority. At a scheduling point choose the highest-priority ready thread,
using deterministic round-robin order among threads at that priority. A
priority change affects the next selection point. A selected thread runs at
most 32 guest instructions before rotation; calls and returns count as
instructions. A thread that blocks or terminates leaves the ready queue
immediately. This
gives a continuously runnable equal-priority thread a bounded opportunity to
run when the ready set is finite. A continuously runnable higher-priority
thread may starve a lower-priority one; no all-priority fairness or real-time
latency claim follows. The quantum is a versioned experiment constant, not a
guest option or an elapsed-time unit. `yield()` forces a scheduler point; if
another context is ready, select the highest-priority ready context other than
the yielding one for the next quantum. This project policy prevents `yield()`
from becoming a no-op. Confirm it against the final CLDC contract before API
admission.

Machine-wide instruction budgets count guest instructions across all threads.
Budget exhaustion leaves the selected thread, remaining quantum, queue order,
frames and PCs resumable. When no thread is runnable, the scheduler returns a
structured quiescent stop rather than spinning, with known timer and host-event
wake sources. It reports deadlock only if it can establish that no guest or
host event can make progress; mere absence of runnable threads is not proof.
Completion means every started context is terminal; one context's return is not
VM completion while another remains live.

The initial backend is sequentially consistent: each guest instruction reads
and writes the one shared VM-owned memory state in scheduler order. This is a
deliberate, stronger project execution policy for reproducible experiments,
not a claim that the JVM requires a unique interleaving or that every CLDC
memory-model detail is settled. Synchronization still must enforce mutual
exclusion and the memory effects required by the selected CLDC/JVMS contract.
Do not infer a Java concurrency memory model from a Rust mutex or from a green
single-thread test.

## Monitors, waiting, time and interruption

Each guest object has one logical monitor identified by its object ID. Monitor
state is `(owner_thread, reentry_count, entry_queue, wait_set)`. Acquisition by
an unowned monitor sets owner and count 1; re-entry by the owner increments
the count. `monitorexit` requires the owning thread, decrements the count, and
releases at zero. If another thread owns a monitor, `monitorenter` blocks at
that instruction: it has not completed, so its PC and reference operand remain
available for retry. A null receiver for a synchronized instance call also
raises `NullPointerException`. Implicit monitor acquisition for a synchronized
call is part of that call transition: if contended, the caller remains at the
invocation with its operands intact, without a checkpointable half-entered
callee. A null monitor operand raises `NullPointerException`; a non-owner exit
raises `IllegalMonitorStateException`.

W22 admits explicit `monitorenter`/`monitorexit` and synchronized guest
instance methods in scheduler bundle mode. Singleton reference preparation
still rejects explicit monitor opcodes. Synchronized-call acquisition uses the
same checked reentry count and entry queue as `monitorenter`; on contention the
caller retains its invocation PC and operands and no callee frame is created.
Reentry uses a checked `u32`; overflow and entry-queue exhaustion fail globally
as structured resource errors before changing the instruction, monitor
ownership, operand stack, PC, or peer state. These are project resource
policies, not guest exceptions. Releasing a monitor to zero wakes all queued
entrants in FIFO order and clears the queue. They return to Ready and retry
their saved explicit monitor entry or synchronized invocation; no owner is
reserved and no Java FIFO acquisition-fairness claim is made. If all live
contexts are blocked with no Ready context, `Quiescent` is distinct from
completion and is checkpointable.

`ACC_SYNCHRONIZED` methods acquire their instance monitor before the body and
release it on normal or abrupt method completion. Static synchronized methods
use the class object's monitor; this requires real `Class` identities.
Concurrent class initialization separately requires class-initialization lock
state; neither exists in the current experiment. Static synchronized methods
and concurrent class initialization are therefore excluded until those
prerequisites exist. Explicit `monitorenter`/`monitorexit` and instance
synchronized methods share the same monitor owner and reentry count. A
synchronized frame's implicit claim is derived from its immutable invocation
receiver and method flag. Normal return or exception unwinding releases that
claim; a handler within the method keeps it. Checkpoint validation derives
per-object implicit counts from live frames and requires the saved monitor
owner and count to cover them, so held frames and blocked callers recover
without adding serialized fields. An explicit `monitorexit` requires a count
above the live implicit claims for that object; it cannot consume a method
claim, and otherwise raises `IllegalMonitorStateException` without changing
ownership. The [JVMS Second Edition §§3.11.8 and 3.11.11](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html)
and [§7.14](https://docs.oracle.com/javase/specs/jvms/se6/html/Compiling.doc.html)
place method monitor entry and exit in invocation/return and completion
semantics. Its [§8.13](https://docs.oracle.com/javase/specs/jvms/se6/html/Threads.doc.html)
makes structured-lock enforcement optional. The explicit-exit guard here is a
project ownership-integrity policy, not a claim about CLDC verifier behavior.

`Object.wait()` is valid only for the owner. It stores the current reentry
count, releases all claims on that object and enters its wait set; it does not
release other monitors held by that thread. `notify()` moves one waiter chosen
by the implementation to the monitor-entry competition; `notifyAll()` moves
all waiters. A deterministic FIFO choice is the experiment policy for the
otherwise arbitrary `notify` choice. Neither operation transfers ownership.
Timeout and interrupt also move a waiter to monitor-entry competition. FIFO
queue order is the project policy for deterministic monitor-entry competition;
it does not create a monitor handoff or override scheduler priority. The thread
resumes only after reacquiring the monitor, with the prior reentry count
restored; an interrupt exception is delivered after reacquisition and clears
the interrupted status as specified by the API. `Thread.sleep(long)`
does not release monitors. `join()` waits for target termination and is
interruptible, but its exact monitor behavior must be cross-checked against the
applicable CLDC text; do not infer it from `Object.wait()` or release the
caller's unrelated monitors.

The VM owns a monotonic virtual clock measured in nanoseconds. Time advances
only from an explicit, ordered host time input; interpreter speed and wall-clock
reads inside guest execution do not define elapsed guest time. Reject negative,
overflowing or out-of-policy host deltas before changing clock state. Due timers
are delivered as scheduler transitions before the next guest instruction, in
deadline order and then by a nonwrapping registration sequence. Real-time hosting
may translate monotonic host deltas into these inputs; replay supplies the
recorded deltas. Convert `sleep(long)` milliseconds and `wait(long,int)` with
checked arithmetic; the latter uses the API's millisecond-plus-nanosecond
interval. `wait(0)` and `wait(0,0)` are indefinite. Choose a fixed maximum time
horizon and its overflow policy before admitting timed APIs. Use bounded
deadlines and a deterministic timer tie order. Timer-registration sequence
exhaustion refuses the wait before PC, operands, monitor ownership or timer
state change. Clock input, value, timer order and the next timer-registration
sequence are snapshot state. CLDC APIs describe elapsed real-time waits, so
virtual-time tests alone do not establish real-time behavior. `sleep(long)`,
`wait(long)` and `wait(long,int)` use category-2 `long` arguments in the
typed operand model.

The VM records interrupt status per logical thread. The CLDC 1.1 API exposes
`interrupt()` and interruption through `sleep`, `wait` and `join`; its listed
surface does not expose the later `isInterrupted()`/`interrupted()` queries.
Pending I/O need not be cancelled by `interrupt`. A request retired because its
thread terminates or its VM timeline is replaced cannot accept a late callback;
retirement does not claim to cancel external I/O. An OS signal does not mutate
guest interrupt status implicitly; any host-originated interrupt must be an
explicit, ordered host input. The precise CLDC behavior for
interrupting monitor-entry waits, class initialization, and an outstanding
native host request must be checked against the applicable final text before
those cases are admitted. No exception or cancellation behavior may be
approximated by a successful native stub.

JVMS Second Edition §8.13 permits, but does not require, enforcement of its
structured-locking rules. The first monitor implementation should use the
base ownership/reentrancy checks and not add a second verifier rule for
structured locking; guest `monitorexit` ownership is still checked. This choice
must be revisited if the exact CLDC verifier/preverification contract imposes
a stronger rule. Guest exception handlers must run the guest's monitor cleanup
code; only the implicit monitor of an `ACC_SYNCHRONIZED` method is released by
method completion itself. The reviewed historical JVMS clauses do not establish
a general explicit-monitor disposition at thread termination. W20 makes an explicit
bounded project choice: if a root return or genuinely uncaught guest exception
would end a context while it owns an explicit monitor, the VM fails globally
with `UnsupportedMonitorTermination` before committing that instruction or
changing frames, heap, statics, monitors, or peer state. A caught exception can
run guest cleanup, and an inner helper can return while its caller still holds
the monitor. This refusal does not resolve the normative terminal disposition.

## Guest MIDP timers

The package scheduler binds the MIDP 2.1 `Timer` and `TimerTask`
constructors, relative one-shot and fixed-delay `schedule` overloads,
relative `scheduleAtFixedRate`, both `cancel` methods, and
`TimerTask.scheduledExecutionTime`. Each timer runs tasks sequentially
in its own recoverable scheduler context. An active task can suspend on
`Thread.sleep` while a different timer continues. Fixed-delay recurrence
uses the actual dispatch time. Fixed-rate recurrence uses the planned
schedule and can catch up after a late wake. Cancellation leaves an
ongoing execution intact and prevents future work covered by the call.
An uncaught task exception ends that worker and clears its pending work.

Due times, task ownership, registration order, and the active task live
in VM-owned state. The virtual clock starts at zero and receives host
deltas. Scheduled time is expressed in virtual milliseconds. Restore
checks task state, ownership, worker frames, and pending deadlines before
installing the checkpoint. Pending tasks and the active worker keep
their guest references live through collection. The worker starts on
schedulable work and retires when its queue empties. Open idle timers'
non-daemon liveness semantics and the `Date` scheduling overloads remain
open.

The original MIDP 2.1 fixture saves a sleeping fixed-delay task and its
queued peers. Another process restores the session and produces the same
final checkpoint after fixed-rate catch-up and cancellation.
[MIDP 2.1 Timer and TimerTask API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/util/package-summary.html)

## Host requests and callback authority

W15 currently admits one machine-wide request and one `AwaitingHost` machine
outcome. That representation cannot let other threads run while a caller is
blocked, nor can it distinguish several suspended callers. Before native host
calls are reachable from multiple guest threads, make the logical pending
continuation per thread and allow a bounded set of outstanding requests. Each
record identifies its owning logical thread, operation, arguments, caller,
call-site PC and continuation; its arguments are consumed and its result slot
is absent until completion. A nonwrapping VM-wide request sequence makes
each record unique under the existing `(owner, activation, sequence)` callback
token; delivery maps the sequence to exactly one blocked thread and makes only
that thread runnable. Host events are injected between VM transitions, never
by reentrant concurrent mutation. An event must match all three token fields;
wrong-owner, stale-activation, wrong-sequence and duplicate events change no
thread, queue, outcome or event-acceptance state.

Missing binding or exhausted sequence is a host-boundary refusal before the
call changes its PC, operands or thread state. The call remains selected at its
invocation and the VM pauses with a structured `step()` reason; `run()` keeps
its existing `None` stop result and returns immediately instead of retrying the
same call. It is not a guest exception or a blocked request. A caller may
rebind after a missing-binding refusal if the host contract permits; exhausted
sequence is never wrapped or reused and requires stopping that VM instance.

Restore preserves logical pending pure calls but excludes host callback
identities, reserves a fresh activation only after all state validates, and
reissues each request under that activation. Reissue must be a non-failing
enqueue or an all-or-nothing batch; if the host cannot guarantee that, restore
is refused before commit. The host supplies an owner identity for each
independent machine and a fresh activation on every bind or restore; it must
guarantee uniqueness across process lifetimes. The VM can reject collisions
with its current binding but cannot prove global freshness from a counter or
process ID. Old and duplicate events remain
stale. Any active `unsupportedResource` still vetoes a checkpoint unless a
separately specified resource policy resolves it. Restore onto a target with
such an active operation is refused before replacement; it cannot silently
discard that operation. `IntMachine::fork_detached` continues to be the explicit
logical fork: preserve per-thread logical state,
drop bound callback authority, require a fresh owner/activation binding before
delivery or request reissue, keep `Retired` closed, and retain full equality.
The machine does not implement Rust `Clone`; Rust's documented `Clone`/`Eq`
expectation is that an equal value's clone remains equal, which cannot
represent dropping host authority.

The first scheduler-backend increment below rejects host-hook methods from its
multi-entry closure. This avoids giving the existing singleton callback false
multi-thread semantics. The per-thread host model is a prerequisite for the
later concurrent host/service integration, not a test-only success return.

The local session backend now exercises two or more outstanding pure Echo
calls with separate suspended contexts. It uses the existing callback
identity provider and accepts results only through the current activation.
The original singleton retains its existing restore and cancellation rules.

## Safepoints and checkpoint contract

The global safepoint is between completed guest instructions and scheduler or
host-event transitions. No Rust/native call is suspended. The backend image
identity binds exact guest class bytes, preparation mode and the ordered launch
entry set. Once general loading exists, identity must also cover every loaded
class definition and the bootstrap-library/runtime semantics. A threaded image
uses a new format and runtime-semantics version; W15 v2 bytes are rejected
rather than guessed or reinterpreted. Include every admitted state in the
image; bump the schema/semantics version when its representation or
interpretation changes.

W18 advanced the scheduler image from version 3 to version 4 because `long`
became a category-2 value in fields, locals, operand stacks, and helper
continuations. W19 advanced the active image to version 5 for fixed exception
class tags and validated exception traces. W20 advanced active core and
scheduler images to version 6 for `IllegalMonitorStateException` metadata and
explicit monitor ownership, reentry, entry order, and blocked causes. W21
advances core and scheduler images to version 7 for exact closed-bundle
identity, qualified roots, dynamic object classes, and instance invocation
receivers. Long value tag 4 and its signed big-endian `i64` encoding and
monitor records retain their meanings. W22 adds synchronized instance method
ownership without changing these encodings: implicit claim counts are derived
from frame flags and receivers, then checked against the existing monitor
records. Versions 1–6 are rejected without migration.

A complete threaded image preserves shared statics and heap IDs, including
VM-owned special object state such as the bounded Throwable null-message value
and logical creation trace; every thread record's ID, priority, interrupt
status, `Thread`/`Runnable` associations and lifecycle outcome. For each live
execution context, preserve frames, locals, stacks, current PC,
call-site/return continuation, blocked cause, wait reentry count and deferred
wake result. A `New` or `Terminated` context has no execution frames; retain
each terminated context's ID and outcome while peers remain live, even after
its frames are removed;
ready-queue order and selected-thread quantum; monitor owners, recursion
counts, entry queues and wait sets; virtual clock, deadlines, timer order and
the next timer-registration sequence; the next thread ID and host-request
sequence; and all logical pending host operations. Restore these counters with
their timeline; fresh callback activations prevent old events from colliding
with reused request sequence values after restore.
Host owner/activation identities, OS thread IDs, native stacks and external
handles are never serialized.

Decode into bounded candidate state, then validate before commit. Check limits,
unique thread IDs and a saved next-ID greater than all IDs in the image;
validate the frame/PC/call chain and verifier facts for each live
`Running`/`Ready`/`Blocked` context, and exactly one primary state per record.
`Running` matches the selected slot; `Ready` appears once in the ready queue.
`New` and `Terminated` contexts have no execution frames and appear in no
runnable or blocked index. Validate a `New` context's unstarted state and a
`Terminated` context's outcome; an uncaught-exception outcome must reference a
valid guest `Throwable`. At a quiescent safepoint with no runnable context, the
selected slot is empty; while guest execution is runnable, exactly one context
is `Running` and selected. Every queue and timer index has unique, live thread
IDs and no orphan registrations.

A blocked thread has exactly one logical cause, with all indexes required by
that cause. Monitor entry has one entry-queue membership. `Object.wait` has one
wait-set membership and, when timed, one timer registration as well; notify,
timeout or interruption removes the wait-set and timer indexes atomically and
transfers the thread to monitor-entry competition. A sleeping thread has one
timer only, a joiner resolves to its target's termination wait, and a host wait
resolves to one pending request. Preserve the wait's saved reentry count and
deferred completion result while the thread waits to reacquire the monitor.
Reject missing, duplicate or incompatible memberships rather than collapsing
them into one generic queue slot. Monitor owners and waiters must exist,
recursion counts must be coherent, and each blocked reason must agree with its
associated indexes. Object and class references must resolve and agree with the
prepared layouts. Due timers are delivered as ordinary scheduler transitions
before a requested capture; serialization itself does not advance time or deliver
events. Special-object metadata such as Throwable creation traces must resolve
to program method/PC identities and any logical thread references the format
actually records, never host stacks. Callback sequences must be
unique, monotonic and attached to one awaiting thread; the saved next-request
sequence exceeds every pending request sequence. No in-progress or
uninitialized allocation, active constructor, unsupported resource,
half-applied event or host native stack may disappear from the image.

Images over 1 MiB are rejected before writing or decoding; checkpoint failure
does not change the running VM. Any invalid or incompatible image leaves the
target's full logical state,
binding, callback acceptance and event queue unchanged. For a valid restore,
reserve fresh callback authority only after validation, then atomically commit
the VM state and reissue supported pending requests. If reservation fails, the
old machine remains usable under its old activation. Time and ordered input
events needed for deterministic continuation are state or an explicit replay
log, never inferred from the new process's wall clock.

## Dependency order and first increment

| Dependency | Needed before | Current limitation / scope rule |
| --- | --- | --- |
| Exact CLDC 1.1 / 1.1.1 and MIDP threading crosswalk plus reviewed use terms | Any compatibility or implementation-rights claim | The API pages and inherited JVMS clauses do not settle final JSR amendments or rights. |
| Per-thread call stacks, outcomes, shared VM state, inspection and budgeted scheduler | Any concurrent guest execution | W17 supplies a private multi-root backend before Java Thread APIs; it proves only that scheduler subset. |
| Generic admission and ordered access for supported volatile fields | Busy-wait visibility in the first fixture | Scheduler preparation admits `ACC_VOLATILE` generically for supported field types. The global instruction order supplies this slice's access order; no broader memory-model claim follows. |
| `Thread` objects, scheduling integration, and exact `Thread.start()` / `run()V` behavior | Real CLDC `Thread` support | The [local guest Thread slice](#local-guest-thread-slice) builds on W21 virtual and interface dispatch. Dynamic class loading and full CLDC linkage timing remain open. |
| Thread/Object exception identities beyond the fixed monitor errors (`IllegalThreadStateException`, `InterruptedException`, remaining null/runtime failures) | Observable API errors from start, wait, interrupt or monitor operations | Duplicate start throws `IllegalThreadStateException`. The runtime admits the `InterruptedException` type. Interruption and the corresponding exception delivery remain open. |
| Static synchronized methods, `Class` objects and initialization locks for static synchronization | `Object.wait`/notify, joins and concurrent class initialization | W22 admits guest instance synchronized methods with the shared object monitor and reentry count; static synchronization remains excluded because class mirrors are not implemented. Class initialization is a completed precondition. |
| Timer input, deadlines and wake ordering | `sleep(long)`, timed `wait` and real-time mapping | `Thread.sleep(long)` converts milliseconds to checked virtual deadlines and uses the recoverable session timer queue. Timed `wait` and real-time hosting remain open. |
| Per-thread host pending records and activation-safe multi-request delivery | Any host/native call reachable by multiple guest threads | W15 stores one pending request. First backend rejects host hooks in its multi-entry program. |
| Versioned whole-scheduler snapshots and atomic restore | G4 checkpoint claims | W21 adds a bounded v7 closed-bundle, dynamic-class, monitor/blocked-state codec; time, wait-set, Thread and host multi-request state remain outside it. |

The original scheduler-backend feasibility slice uses a private launch plan
that selects two to 64 unique
static `()I` entry tuples from one multi-root-prepared closed class bundle. One
atomic launch transition creates every logical context and root frame before
guest execution. At the first checkpointable state, the first ordered entry is
`Running` and selected with a full 32-instruction quantum; the others are
`Ready` in launch order. No intermediate state with runnable work but no
selected thread is checkpointable. Each context has the same project baseline
priority, a stable logical ID and an independent terminal result; all share the
prepared bundle's heap, statics and method table. The complete launch plan is
part of program and snapshot identity. It is a harness/backend contract, not a
Java-defined constructor or fake `Thread.start()` implementation.

The host may reactivate a completed prepared root in its existing launch
slot. Each reactivation receives a fresh nonwrapping ID and replaces the
slot's previous terminal outcome. The root runs with a fresh frame on the
same heap and static store. If another context is running, the new activation
joins the ready queue at the tail. Otherwise it becomes selected with a full
quantum. Active roots and activation requests that exceed the frame or ID
limits leave the scheduler unchanged.

### Host callback activation

The host can also activate an already-prepared public or protected instance
method with an admitted descriptor, listed below, on a completed object from
the current heap. The receiver's class selects the prepared implementation.
The new root frame retains that receiver and the typed arguments. A
successful void return has its own step and terminal outcome. Subsequent
static reactivation uses the slot's original launch method. This is a host
call mechanism for the closed prepared bundle.

When opening a headless session, the host may specify up to 64 unique
callback entries by concrete receiver class, name and descriptor. The
selected public or protected, concrete, unsynchronized method may be
inherited. It and its reachable code undergo the same preparation as the
static roots. This extends the prepared method table without launching any callback. Activation
still uses the actual receiver and the prepared table, including methods
reached from the static roots.

Protected callbacks use the same root eligibility checks for activation and
restore. Guest calls to protected methods remain outside the executable
subset and fail preparation, including when public virtual/interface
resolution would select a protected implementation. The declaration path
admits protected abstract methods on abstract classes, while callbacks still
require a concrete implementation. This host mechanism is a prerequisite for
the [MIDP lifecycle hook signatures](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html).

`activate_typed_callback` and `spawn_typed_callback` take a
`CallbackArgument` that selects exactly `()V`, `(I)V`, `(Z)V`, `(II)V` or
`(Ljavax/microedition/lcdui/Graphics;)V`. `IntPair` preserves the order of its
two integer arguments. `Graphics` requires an existing completed Graphics
object in the target VM; it does not create or reset drawing state. Argument
count, reference membership and assignability are checked before creating a
frame, consuming an activation ID or changing the ready queue. Invalid
arguments report the host error `InvalidArgument`. Arbitrary reference
callback descriptors remain unsupported. Boolean arguments enter the frame
as integer 0 or 1, following
[JVMS Second Edition §3.3.4](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html).
The existing `Option<i32>` entry points retain their no-argument/integer
selection. Boolean parameters use integer verifier and runtime slots in
closed bundles. Boolean fields and boolean return types remain unsupported.

Every public scalar or typed activation, callback spawn, and ready-input
dispatch also requires an opaque `HostObjectHandle` for its receiver; a
Graphics argument uses the same handle type. Handles are non-rooting and
combine the unchanged guest logical ID with a process-unique VM-timeline
scope. A handle from another VM, a successful restore, or a successful fork
is rejected even if its logical ID matches a current object. Fresh root,
object-field, or frame-local inspection can issue handles for the current
timeline. Uncaught scheduler events also carry a scoped handle, so the caller
can inspect the exception even when lifecycle cleanup has replaced the root.
An unsuccessful restore leaves existing handles valid. The scope is never
serialized, so no guest reference tags or checkpoint bytes change. Internal
lifecycle and Canvas code uses a crate-private owned-object path; public
callers cannot activate a receiver or supply Graphics by raw `ObjectId`.

The pair and Graphics shapes are prerequisites for the MIDP 2.0
[Displayable.sizeChanged](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html)
and [Canvas.paint](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)
signatures. Current host callbacks use the offscreen image Graphics described
in the [graphics contract](graphics-lcdui-contract.md#bounded-guest-imagegraphics-binding).
These general activation APIs do not create a screen paint lease. Automatic
Canvas callbacks use the separate controller below and cannot be activated
through these APIs to bypass its event lane.
Restored callbacks use the same exact descriptor and inherited implementation
checks. Their arguments occupy existing int/reference local slots, so no new
wire layout is introduced: image Graphics keep the existing LCDUI profile,
and integer-only callbacks retain the existing timer/dynamic-context profiles.

The headless session can instead launch a single concrete guest class through
its public no-argument constructor. The scheduler reserves the first heap
object and runs the constructor and its superclass calls under the normal
instruction budget. The host obtains that receiver after construction returns
and can activate prepared callbacks in the same slot. Constructor launch runs
once per session. Checkpointing starts after successful construction, and a
restore recovers the launch receiver from the first heap object.

A constructor may initialize its direct superclass through a protected
no-argument constructor. The receiver must be its uninitialized `this`,
and construction remains incomplete until the outermost constructor returns.
The host launch entry stays public. Direct allocations through a protected
constructor remain outside the experiment.

Scheduler image format 7 saves the current root method, activation ID, ready
order, and frames, including a callback's live receiver. Terminal tag 3
represents a void return. Restore checks that a live callback frame selects
the prepared implementation for its receiver. A session with explicit
callbacks uses runtime token 10 and binds the exact list of entries sorted
by receiver class, name and descriptor. Token 11 identifies a constructor
launch and always carries the callback list, which may be empty. Restore
requires the launch class to match both the prepared constructor and the
first completed heap object. Token 9 applies to static launch plans without
explicit callbacks. Tokens 7 and 8 remain readable for their original static
roots. Token 7 also requires the original fixed launch IDs. The singleton
core image keeps its existing token.

The session timer probe registers positive delays against the existing
virtual clock. The call instruction prepares the zero return value and
advances the frame before blocking its context. At the start of a session
step, due timers join the tail of the ready queue in deadline order, with
ties resolved by registration sequence. The selected context keeps its
remaining quantum. An idle scheduler reports quiescence until the host
advances time and drives another step. Due timers can still be pending
in an image taken after a clock advance and before a step.

Scheduler runtime token 12 identifies bundles with reachable timer calls.
It includes the callback list and the next u64 timer sequence after the
next activation ID. A blocked timer context uses block tag 2 followed by
a u64 deadline and u64 sequence. Restore checks unique active sequences
below the next sequence and validates the frame immediately after a timer
call, with its prepared zero result. The outer session image supplies the
clock. Session restore also checks that any future timer is within the
maximum positive delay of that clock. The CLDC `Thread` and `Object`
timer APIs remain separate.

Scheduler runtime token 13 identifies a bundle with a reachable session
Echo call. It stores the timer sequence followed by the next u64 request
sequence. Block tag 3 carries the u64 request sequence, i32 argument, and
u16 caller method, call-site PC, and continuation PC. The token implies
the pure Echo operation. Each record belongs to its context. Restore
checks the call-site instruction and the verifier facts for the frame
with its consumed argument and absent result. Binding identities stay
outside the checkpoint. Failed restore preserves the previous binding and
requests.

New images for those bundles use runtime token 14. They retain token 13's
pending-call layout and add terminal tags 4 for host cancellation and 5
for host failure, followed by a u16 failure code. Token 13 remains readable.
Termination requires a pending request and discards only that context's
continuation. A context holding a monitor or carrying unfinished
construction can still accept ordinary completion, while termination is
refused. Session-owned resources follow their own lifetime rules.

The host may also start a prepared callback in an independent context.
This appends a fresh activation to the ready queue without replacing a
fixed launch slot. The context uses the existing guest receiver and heap.
Up to 64 contexts can coexist, including fixed and terminal contexts.
The host can retire a finished independent context after inspecting its
outcome. Retiring it frees capacity and leaves its ID spent. Both operations
return `Paused` during a pause. The host can retry them after resuming.

Runtime token 15 is used while any independent context is retained. Its
context list starts with the fixed launch slots and continues with the
independent contexts in increasing activation ID order. It uses the same
timer, request, and terminal records as token 14. Restore validates each
independent root as a prepared callback and checks the receiver in any
live frame. After the last independent context is retired, the earlier
bundle-specific token can encode the remaining state and next activation ID.

The optional MIDlet bootstrap mode uses preparation mode 3 and runtime token
16. It binds the constructor launch and the three selected MIDlet hooks;
other session modes retain preparation mode 2 and their existing tokens.
Token 16 retains the callback, timer-sequence, request-sequence and terminal
records of token 15, but permits both fixed-only and expanded context sets.
Its runtime identity remains 16 after independent callbacks are retired.
Bundles with the optional MIDletStateChangeException bootstrap use token 17
with the same wire fields. The class uses bootstrap tag 8, admitted only
when present in the prepared environment. Restore rejects a runtime-17 image
relabelled as 16 or 15. Existing bundles without this class retain token 16
and restore their earlier images.
Bundles with reachable prepared notification instructions use runtime token
18. This adds no scheduler wire fields or bootstrap method IDs; ordinary
bundles retain their existing token 16 or 17 and method identities.
Restore rejects crossing between the MIDlet and ordinary bootstrap modes,
including a checksummed runtime or preparation-mode downgrade, before
changing the target. These hooks do not establish AMS lifecycle management.

### Local MIDlet lifecycle controller

`session::MidletRuntime` owns one MIDlet session and orders host lifecycle
requests through its fixed scheduler slot. It initially drives construction;
successful return establishes Paused. Start is admitted only from Paused and
sets Active immediately before the hook activation. Pause is admitted only
from Active and changes the state to Paused on normal return. Destroy is
admitted from Paused or Active and reaches Destroyed on normal return. A
pending request must finish before another lifecycle request is accepted.
This serialization is a bounded host policy, not a Java thread guarantee.

An uncaught RuntimeException, including a guest subclass, from start or pause
sets Destroyed and schedules `destroyApp(true)` as a new budgeted activation.
Cleanup consumes a later caller budget. A RuntimeException from destroy is
ignored and still ends Destroyed. Constructor exceptions discard the MIDlet
without a cleanup activation. VM execution failures remain host faults.
MIDletStateChangeException, including a guest subclass, returns a failed
start to Paused. From conditional destroy it preserves the prior Paused or
Active state; an unconditional destroy ignores that exception and ends
Destroyed. The original AMS flag controls the result even if guest code
changes its boolean parameter local. An uncaught checked exception outside
these supported cases produces an explicit controller fault. A complete
suite AMS remains outside this subset.

The controller's v1 `J2MMID` envelope stores the lifecycle state and pending
operation with an exact session image, a bounded length and CRC-32. The
pending destroy flag records the original AMS request, independently of a
mutable guest parameter local. Restore stages a new session from the same
JAR and selected class, restores its state, and validates the lifecycle
metadata against the fixed slot's exact signature, selected implementation,
launch receiver and terminal outcome before replacing the target. Extra
MIDlet instances, extra contexts and inconsistent state/operation pairs are
rejected. Existing session/core wire formats retain their versions. A faulted
controller or incomplete construction cannot be checkpointed. A valid image
can recover a faulted target. Target host pause and speed controls survive
restore, with fractional pacing credit reset.

After destroy terminates with MIDletStateChangeException, a v2 envelope adds
the prior lifecycle state and original unconditional flag. The validator
checks that conditional refusal preserves that recorded state and
unconditional completion is Destroyed. The prior state may already be
Destroyed for forced RuntimeException cleanup; that path is always
unconditional. A new successful hook activation clears the completed-request
record. Bundles without notification instructions retain v1/v2 snapshots.
Both versions restore atomically, and
v1 cannot represent a completed destroy refusal without its request metadata.

Guest notifications update the same lifecycle state during the calling
instruction. `notifyPaused` changes Active to Paused; it has no effect before
the first start or after destruction. `resumeRequest` records host-visible
interest without activating a callback. An accepted host start consumes
that interest. `notifyDestroyed` enters Destroyed, clears resume interest,
and prevents a subsequent hook return or supported guest exception from
reactivating the MIDlet or scheduling another destroy hook. Unrecognized
checked exceptions still report a controller fault while retaining Destroyed.

The current hook continues within caller budgets after a notification. This
is a bounded host completion policy, not thread termination or a general AMS
shutdown contract. On successful construction, a constructor's resume request
survives; constructor `notifyPaused` is ignored and constructor self-destruction
remains Destroyed. During destroy(false), a self-pause takes effect before a
subsequent refusal, so the resulting current state is Paused. Unconditional
destroy still completes Destroyed. Emulator pause remains independent.

Notification programs require the v3 lifecycle envelope. It carries the
notified state, resume-interest bit and optional completed-destroy intent,
followed by the session length and image. Restore rejects reserved bits,
notifications absent from the prepared program, contradictory state/outcome
records, a legacy envelope that would drop notification state, and runtime
18 relabelled as 16 or 17. The same candidate-first restore preserves target
host controls. No native pointer, callback queue or duplicate lifecycle store
is serialized. These checks validate current-state consistency; they do not
authenticate or reconstruct an entire execution history.

The read-only session accessor supports inspection without exposing raw
callback activation that could bypass the lifecycle controller. Emulator
pause never calls `pauseApp` or changes the MIDlet state. The controller
forwards explicit instruction budgets and scaled virtual-time drives.

The behavior basis is the MIDP 2.0
[MIDlet method contracts](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
and [package lifecycle state table](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/package-summary.html).
This is unpublished local execution evidence; issue #30 remains open.

The slice uses the fixed 32-instruction round-robin quantum, shared-state
instruction order, per-context frames/outcomes, thread inspection, bounded
execution and versioned process checkpoint/restore, including explicit held
and contended monitors, including guest instance synchronized methods. It rejects
Object wait/notify, static synchronized methods, Java
Thread/Runnable API references, arbitrary native hooks, class initialization, and
unsupported value/exception forms. Constructor execution is supported, but
active constructor frames and incomplete allocations remain checkpoint-ineligible.
It does not implement
`Thread`, `Runnable`, priorities other than the fixed test
priority, start-once behavior, wait/wakeup, sleep, interrupt, or MIDP lifecycle
APIs beyond the documented single-MIDlet subset. It does not pass G4.

Use an original source fixture with at least two entries made runnable
together. Its ordered launch list starts the busy-waiting entry first; it waits
on a volatile static flag until its peer publishes progress and a result value.
The single global instruction order implements these volatile reads/writes;
no broader Java memory-model claim follows. Inspection must show the peer publishing while
the first context remains live in the loop, then both finish under the
equal-priority budget with inspectable per-context results and frame traces.
Add a third entry that exits by uncaught guest exception while a peer continues
to protect outcome isolation. In a separate bounded launch, exercise object-
limit `ExecutionFailed`: assert its thread ID, PC and reason, no failed-step
mutation, unchanged peer/shared state, and checkpoint refusal; do not expect a
guest `OutOfMemoryError`. Stop at a selected global scheduler boundary with
multiple contexts live and a nontrivial ready-queue order. At that stop,
require the selected thread to have 1–31 instructions remaining in its quantum,
and retain any entry that has already returned or terminated by uncaught guest
exception alongside the live contexts. Producer A writes, flushes and closes
the image, then continues to record its post-stop trace and outcomes and exits
successfully. A supervisor with no VM waits for that exit before it starts
fresh process B to restore and continue. Compare the single global ordered
continuation trace of `(thread ID, method ID, PC)` steps, as well as per-thread
traces, shared fields, and terminal outcomes. In fresh process C, restore a
valid-checksum image captured after the publisher has stored the flag and
result but before the waiting context consumes that result, with the saved
result field changed; continuation must observe that saved value,
proving the decoder uses image state rather than restarting the launch plan.
Include checksum/truncation plus correctly checksummed
invalid PC, duplicate/missing run-queue membership, wrong launch identity,
dangling guest reference and thread/frame-limit cases; each failed restore
must preserve the running target and allow it to continue. This evidence is
only for the launch-plan scheduler backend and core-state subset. It does not
prove CLDC Thread API behavior, monitor semantics, time/interrupt behavior,
full G4, G5, G3 acceptance or rights.

## Unresolved before API or gate claims

- Reconcile CLDC 1.1 and 1.1.1 final rules for thread creation and initial
  priority, sleep argument/zero behavior, join monitor behavior, interruption,
  verification, class initialization and explicit-monitor ownership at uncaught
  termination. The
  JVMS Second Edition thread/lock material is a base, not a substitute for
  unavailable or amended CLDC text.
- Verify the target's exact `Thread`/`Runnable` and `Object` API surface, error
  behavior, and required runtime lifecycle. The public docs establish the
  listed signatures but not a redistributed implementation or TCK right.
- Define how virtual monotonic input maps to CLDC elapsed real time in a real
  host and how the MIDlet runtime controls initial and terminal threads.
- Resolve the per-thread host-request contract before a thread can block on a
  native/service operation. No scheduler-only result can establish G5.
- Close the applicable JSR implementation-use review before public conformance
  claims or distribution. This document is not a legal determination.

## Local guest Thread slice

`Thread()` and `Thread(Runnable)` create VM-owned objects. `Thread.start()`
queues one independent context with the receiver's selected `run()` as its
root. The base `run()` calls the constructor-supplied target synchronously
through ordinary `Runnable.run()` dispatch. `isAlive()` reports the started,
live state. On termination, the scheduler retires the context and the object
retains its start history. A second `start()` throws
`IllegalThreadStateException`. [CLDC 1.1 Thread API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Thread.html)

With reachable `getPriority()` or `setPriority(int)`, each Thread object
stores its priority. Construction copies the creator's priority, with
`NORM_PRIORITY` for launch and callback contexts until an implicit current
Thread identity is created. Subsequent Thread construction inherits that
identity's priority. The setter admits the CLDC range of 1–10, including
changes before start and while sleeping, and throws
`IllegalArgumentException` on an out-of-range write. The scheduler picks the
highest-priority ready context using its started or implicit Thread identity,
with queue order breaking ties. A priority change takes effect at the next
selection. Explicit `yield()` lets another ready context run, including a
lower-priority one.

Positive `sleep(long)` uses the virtual clock and preserves monitor ownership.
The local policy treats zero milliseconds as a yield and rejects delays beyond
the virtual clock horizon before registering a timer. Named constructors,
`join()`, interruption, and host elapsed-time mapping remain open.

The scheduler image keeps actual started-Thread associations distinct from
implicit context identities. It reuses the association discriminator with a
separate tag for implicit identities, accepted only when the prepared program
uses `currentThread()`. Restore checks identity uniqueness, object class and
state against each context's live or terminal outcome. Priorities use the
existing typed object encoding with the layout derived from the exact prepared
program. Restore validates each stored priority before committing. An original
fixture checks repeated root identity, collection while the identity is held
only by the scheduler, identity equality in a started `Thread`, inherited
priority, lifecycle termination, and a fresh-process restore while the root
and worker are sleeping. This remains unpublished local execution evidence.

## Local Canvas event lane

MIDlet bundles can now run the bounded [Canvas/display controller](graphics-lcdui-contract.md#bounded-canvasdisplay-controller).
Exact inherited protected callbacks are prepared automatically from concrete
Canvas classes, with only normative empty platform defaults. The controller
starts them as independent scheduler contexts and retires completed UI
contexts; it retains one active UI completion/lease record across timer or
host-request suspension. Other scheduler contexts do not acquire that lease.
Generic callback activation is rejected for these Canvas event signatures,
before consuming an activation ID or changing a queue.

Default startup remains background, even when a MIDlet constructor selects
a Canvas. The lifecycle controller marks UI startup with its first accepted
start request; dimensions remain queryable during user construction after
super initialization. A raw headless MIDlet session needs an explicit
set_foreground grant. Host foreground override, emulator pause and rate are
separate controls: a host denial persists across guest setCurrent requests
and target restore; foreground changes are applied at a UI callback boundary.
The target override is not serialized as a guest/native identity. Initial
Paused versus started state is retained in the UI image and validated against
the lifecycle hook/state. Later lifecycle pause is not an implicit foreground
revocation. System-screen occlusion and a full device AMS remain unimplemented.

Press/release input comes from the existing timeline. Hidden due input is
discarded; emulator pause retains pending input and does not advance timers.
When input and repaint are both pending, a completed input activation gives
paint the next turn, and a completed paint gives input the next turn. The
already saved active callback kind supplies this policy across restore; no
extra timing source or generic scheduling framework is introduced. Requests
made during paint remain dirty for a later activation. Visibility transitions
take priority at the next available UI boundary.

Screen Graphics checks the current executing context and issued paint lease
on every operation. A suspended paint retains its lease; a terminated context
cannot execute under it, and later contexts never renew retained Graphics IDs.
Unsupported exits remain explicit host failures rather than invented Java
exceptions or continuation stubs. `Canvas.serviceRepaints()` adds a bounded
waiter to the same UI lane. When called from an active event callback, the
servicing paint runs reentrantly and the callback, event lane and parent
Graphics lease remain suspended until that paint returns. Nested service
calls retain each parent activation as VM-owned state. Repaint requests made
after a servicing paint starts remain dirty for a later paint. Waiters,
batches, parent activations and their Canvas/Graphics references are encoded
in the scheduler checkpoint profile, validated before restore mutation, and
included in collection roots. A fresh process restores two nested service
paints and the later pending repaint. This is local controller evidence; it
does not establish full MIDP behavior or device conformance.

The collector reclaims unreachable paint records without recycling logical
IDs; the fixed 64-live-object bound still applies. Collection roots every
context and owned/queued monitor and preserves aligned monitor storage; see
the [execution contract](wp02-execution-contract.md#explicit-heap-identities). Owning [wire-10/session-v5 documentation](wp04-host-feasibility-contract.md#canvas-screen-and-ui-checkpoint-capability)
defines complete staged restore validation. This is a headless LCDUI slice,
not a passed G4/G5 gate, complete MIDP runtime or rights clearance.
