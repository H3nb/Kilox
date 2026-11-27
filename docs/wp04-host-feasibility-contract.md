# WP04 synthetic host-request feasibility contract

**Status:** W15 local synthetic host-request contract, extended by W18's
category-2 values, W19's fixed guest exception hierarchy, W20's monitor state,
and W21's version-7 class-bundle checkpoint identity. A bounded local
`MIDlet.platformRequest` host boundary is described below. It builds on the W13
execution subset and is not an accepted G3H gate result and does not
establish CLDC/MIDP acceptance, specification-use clearance, or production
host-resource recovery. The [WP03 checkpoint contract](wp03-checkpoint-contract.md)
records the historical v1 format; the [WP02 execution contract](wp02-execution-contract.md)
owns the preceding admission boundary.

## Purpose and boundary

Exercise one guest-to-host call that suspends with a VM-owned logical
continuation, can be checkpointed while pending, and resumes after a fresh
process restores it. A second synthetic request demonstrates explicit refusal
to checkpoint an active unrecoverable-resource policy. Neither request opens a
real resource or performs network, media, storage, UI, or other external
effects. These are project test bindings, not Java ME APIs or a general native
method facility.

Use one package-visible, static, native, unsynchronized declaration in the
original guest class per operation, with no `Code` attribute:

| Guest declaration | Project binding | Recovery policy |
| --- | --- | --- |
| `static native int hostEcho(int value)` | `hostEcho(I)I` requests the supplied integer and completes with that same integer | Pure, safe to reissue after restore |
| `static native int unsupportedResource(int value)` | `unsupportedResource(I)I` denotes a synthetic active resource request; the harness performs no resource effect | `Unsupported while active`; checkpoint must refuse |

For either hook, the only assigned method flags admitted are `ACC_STATIC`
and `ACC_NATIVE`: no visibility flag (package-visible), no `ACC_FINAL`,
`ACC_SYNCHRONIZED`, `ACC_ABSTRACT`, or `ACC_STRICT`; the declaration has no
`Code` attribute. The hook-specific flag rule does not change W13's admission
of ordinary guest helpers. Under JVMS Second Edition §4.6, conflicting
visibility flags or `ACC_ABSTRACT` combined with the required static/native
flags are structurally invalid and preparation reports
`PrepareErrorKind::InvalidMethodAccessFlags`. A legal native method with other
assigned flags is not malformed, but is outside the hook subset and reports
`PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset")`;
abstract plus native is an invalid combination and cannot bind. Bits
unassigned in this class-file edition must be ignored as §4.6 directs and do
not add hook behavior. A `Code` attribute on a native method is invalid under
§4.7.3: the bytes-based path rejects it in the structural reader, while a
malformed parsed model reports `PrepareErrorKind::InvalidNativeMethod`.
These are class-file admission diagnostics, not Java guest exception timing. The
operation binding is selected only for native declarations: ordinary bytecode
methods with the same names continue through ordinary guest execution.

Only these exact same-class static method declarations and reached
`invokestatic` references are admitted by this experiment. Other native or
external methods, Java ME services, general class loading, multiple pending
requests, multiple guest threads, and calls outside the W13 closure remain
unsupported. The guest class is already initialized under W13's explicit
precondition; this experiment adds no `<clinit>` or class-initialization
semantics. Legacy integer preparers retain their existing exclusions and do
not dispatch these hooks. A program without either synthetic declaration
remains runnable and checkpointable in the current v7 no-host path without
host identities. A host-capable program must be bound before reaching the
synthetic native call; without a binding, the call reports a host-policy
precondition failure before changing its PC or stack.

An ordinary `invokestatic` to an exact synthetic native declaration is chosen
over a private test opcode: it uses the existing guest call path and the
specification's declared native boundary, while the added suspension policy
stays explicit. A custom opcode would require a second decoding/execution
surface without improving the G3H evidence.

The JVMS Second Edition §6.5 `invokestatic` clause describes the static call
operand/descriptor and the native-method boundary, including arguments passed
to native code and a returned value pushed on the operand stack
([Oracle-hosted historical text](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)).
Class-file §4.6 defines method flags, while §4.7.3 prohibits a `Code` attribute
on native methods
([Oracle-hosted historical class-file text](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)).
It does not define asynchronous suspension, request IDs, callback freshness,
checkpoint policy, or replay. Those are project policy below; do not describe
them as Java or CLDC semantics. JSR 139 / MIDP implementation-access questions
remain outside this contract and unresolved.

## Pending call and event lifecycle

The `invokestatic` that reaches an admitted native declaration is one guest
instruction. Before changing the frame, the interpreter confirms a valid
host activation, descriptor, operand types, one available pending-request
slot, and an issuable request sequence. The step then consumes the integer
argument, advances the caller PC to the instruction after the call, pushes no
result, records a pending request, and changes the machine outcome from
`Running` to `AwaitingHost`. The guest frame remains the explicit
continuation; no Rust call stack, closure, future, pointer, or thread stands in
for it. With one VM thread and at most one request, this frame is the caller
awaiting an `int` result. The caller's remaining operand-stack prefix is
preserved exactly.

If the machine is unbound or the next request sequence is the exhausted
`u64::MAX` sentinel, the step instead returns a structured host precondition
stop (`ActivationRequired` takes precedence, then
`RequestSequenceExhausted`). It leaves the
outcome `Running` and leaves PC, stack, locals, pending request and sequence
unchanged; it does not throw a guest exception or become a terminal host
failure. After a missing binding is supplied, the same call can be stepped
again. Sequence exhaustion requires restoring an earlier nonexhausted state
or creating a new machine. `run(budget)` preserves its existing `Option<i32>`
result and immediately returns `None` for a host request, pending call, or host
precondition; it must not retry a nonprogressing call at the same PC or spend
the remaining budget in a loop. `step()` carries the structured reason. `None`
alone does not distinguish a host stop from other non-result outcomes.

A pending record contains an operation tag, argument, nonwrapping logical
request sequence, caller frame/method identity, call-site and continuation
PCs, and the `int` result contract. The VM validates that the saved call site
is the admitted `invokestatic`, that its descriptor matches, that the caller
PC is its continuation, and that the current stack is the call's post-argument,
pre-result state. A completion is accepted only at the explicit host/VM
boundary, never by re-entering the VM during an instruction.

The suspension step returns one `HostRequest` record to the embedding with its
current token, operation and argument. While the machine remains
`AwaitingHost`, stepping makes no progress and emits no second request. A
successful restore or rebind of a pending pure request emits one new record
for the new activation. With no event, the machine stays pending; W15 adds no
timeout clock or implicit cancellation.

| Event | Accepted transition |
| --- | --- |
| `Complete(token, int)` for the current pending call | Clear pending state, push exactly one `int` result on the saved caller stack, and return to `Running` at the saved continuation |
| `Fail(token, u16 host code)` or `Cancel(token)` for the current call | Clear pending state and enter a terminal host-failure or host-cancelled outcome; do not synthesize a Java exception or resume guest code |
| Wrong owner, activation, request sequence, duplicate, or late event | Reject without changing VM state or event-acceptance state |

For `hostEcho(I)I`, a completion value must equal the saved argument; a
mismatching value is rejected without consuming the request. This keeps the
reissued operation deterministic. The synthetic unsupported-resource binding
does not promise a deterministic result after completion because it is never
checkpointable while active.

Only one matching event can consume a request. After any accepted event, a
repeat is stale. This is an at-most-once VM delivery rule, not an exactly-once
external-effect guarantee. Cancellation/failure is a host outcome, not a
guest `Throwable`; no Java exception behavior is inferred. Terminal host
outcomes are not checkpointable. On machine stop/disposal, the host retires
the active activation before releasing the target; subsequent delivery is
rejected because the machine has no callback authority.
Tokens correlate lifecycle state and are not authentication secrets; the
embedding boundary remains responsible for which host may inject events.

The pure echo operation may be reissued once under a restored activation,
because repeating it has no external effect and returns the same value for
the saved argument. A pending `unsupportedResource` request is a valid runtime
state but `checkpoint` returns a structured `UnsupportedWhileActive` reason
and leaves the machine and pending request unchanged. It may complete or be
cancelled under the table above. The experiment does not pretend that the
synthetic request actually acquired or restored a device resource.

## Callback ownership, restore and cloning

Callback authority is transient host state, not snapshot state. An event token
contains `(owner identity, activation identity, logical request sequence)`;
the two host identities are fixed 16-byte opaque values and the logical
sequence is `u64`.
The host supplies opaque owner and activation identities through a
reservation operation that fails closed when it cannot provide a fresh value.
It must guarantee that identities are fresh and non-reused for as long as any
callback from them could still arrive.
The VM does not claim that a PID, process-local counter, serialized epoch, or
reused token provides this guarantee. If the embedding cannot supply fresh
identities, it cannot enable this host-request path. The A/B/C process test
workers use distinct preselected owner/activation values and assert that A and
B owners differ; this checks that pair and is not a global reservation
service. A product host still needs its own lifetime-appropriate identity
source. Logical request sequences
are preserved with VM state and never wrap; exhaustion rejects the call
before changing its PC, stack, or pending state. Owner/activation identities
and callback tokens are never serialized into checkpoint images. Each
independent machine gets a distinct owner identity; reactivation of that
machine, including after restore, gets a new activation identity. Logical
request numbering starts at 1; the
`u64::MAX` next-sequence value is an exhausted sentinel and is never issued.

Guest object references passed through the public callback API use the
separate, non-rooting `HostObjectHandle`, not the `ObjectId` stored in guest
state. Its process-local scope fences references to one VM timeline and is
renewed after a successful fork or restore; rejected restores leave existing
handles usable. This scope is not a host request owner or activation identity,
requires no provider reservation, and is not serialized. It changes no guest
object ID or checkpoint bytes.

Host binding has three states: `Unbound`, `Bound(owner, activation)`, and
`Retired`. Initial binding is allowed only from `Unbound`; trying to bind an
already bound or retired machine fails without changing it. A successful
restore is the only in-place rebind: after validation and fresh-identity
reservation, it atomically retires the old activation and installs the new
one. `retire_host` leaves a pending logical call available for inspection but
removes its callback authority; late delivery returns
`HostEventError::NoCallbackAuthority`, and a retired target cannot be rebound.
Stop/disposal retires the current activation and does not permit reuse.
The VM rejects an activation equal to the target's currently bound activation;
the host reservation provider is still responsible for detecting reuse across
other machines and processes. A fork from a bound machine is `Unbound` and
must receive a fresh owner and activation before a pending pure request can
be reissued.

Every host activation and every successful restore into a bound target gets a
fresh activation identity. Restoring a pending pure request
preserves its logical request and continuation but issues it under the new
activation. Old callbacks therefore fail the token check. A failed restore,
including inability to obtain a fresh activation, changes neither the target's
logical state nor its current owner/activation or event acceptance. Candidate
bytes and all continuation/resource checks are validated before commit; the
new activation becomes current only with a successful state commit.

For a bound target, an identity-provider refusal or a returned activation
equal to the target's current activation also rejects restore without changing
the target or its binding. The VM can catch equality with that target's current
activation; cross-machine and cross-process nonreuse remains the provider's
obligation.

`IntMachine` deliberately does not implement Rust `Clone`. It also implements
`Eq`, and callback authority participates in equality. Rust's documented
`Clone`/`PartialEq`/`Eq` law requires `x.clone() == x` for an `Eq` type; dropping
bound authority during trait cloning would violate that law ([Rust `Clone` and
`PartialEq`/`Eq`](https://doc.rust-lang.org/std/clone/trait.Clone.html#clone-and-partialeqeq)).
Immutable `IntProgram` definitions remain `Clone`.

The explicit `IntMachine::fork_detached` operation copies guest frames, heap,
statics, and any pending logical continuation. It drops a bound source's live
callback authority while leaving the source unchanged; the result is unbound
and unequal to its bound source. A fork from an unbound machine remains equal
to the source, while a fork from a retired machine remains retired. An unbound
fork cannot issue or accept host events until the embedding binds fresh
owner/activation identities. Binding a fork with a pending pure call reissues
that logical request with a new token. A fork carrying `unsupportedResource`
remains unavailable: it cannot rebind or checkpoint that active operation and
can only be inspected or discarded. The explicit operation never copies or
shares the original callback token. W14's no-host execution and core-state
eligibility remain available to unbound machines under the current v7 wire
format.

## Checkpoint identity and eligibility

W15 evolves W14's explicit format to version 2 and increments its
runtime-semantics identity. The format-version and runtime-semantics header
fields are both `u16` and equal 2. Version 1 images are rejected; there is no
migration or schema guessing. W14's non-host execution and state semantics
remain, but old bytes are not silently treated as version 2. The program
identity continues to bind exact class bytes, preparation mode, entry name and
descriptor, plus the runtime-semantics version. The version also covers the
synthetic method binding and its request/restore policy. The existing
parsed-model preparation path remains snapshot-unbound as specified by W14.
Keeping a v1 decoder would add a compatibility path for this still-local
experimental format; it is not selected. Any future migration requirement
needs its own reviewed contract.

Version 2 retains W14's magic, fixed header/checksum coverage, 1 MiB image cap,
and existing 64-element runtime bounds; the checksum covers the new payload
fields as well. It adds outcome tag 1, `AwaitingHost`, alongside W14's tag 0,
`Running`.
The v2 payload retains W14's preparation/entry/class identity and static,
heap, and frame record order. Immediately after the outcome tag it stores
`next_request_sequence:u64` (at least 1; `u64::MAX` means exhausted and is
never issued). Tag 0 carries no request record. Tag 1 carries exactly one
record: `operation_tag:u8` (1 = `hostEcho(I)I`), `request_sequence:u64`,
`argument:i32`, and `call_site_pc:u16`. The pending caller is the top saved
frame; that frame's saved PC is the continuation after the call, its method
identity locates the call-site bytecode, and the fixed `(I)I` descriptor
defines the absent `int` result. The pending sequence is below the sentinel
and `next_request_sequence == request_sequence + 1`. Neither outcome encodes
owner/activation tokens, host callbacks, or host queues.
Snapshot eligibility is the bounded execution subset with outcome `Running`
and no pending request, or `AwaitingHost` with exactly one `hostEcho(I)I`
request. W18 adds long values; W19 adds completed Object and exception records
with validated traces. Active constructors and incomplete allocations remain
ineligible. Active unsupported-resource requests, host-terminal outcomes,
multiple requests, unknown operation tags and states outside this extended
subset are refused. Recomputed checksums do not excuse invalid code identity,
request kind, arguments, frame/PC, stack prefix or result descriptor.

### Value, object and scheduler codec (v7 baseline)

W18 introduced format/runtime-semantics version 4 with value tag 4 storing one
signed `i64` in big-endian order. W19 set both active headers to version 5;
W20 set them to version 6 for monitor metadata and explicit monitor state.
W21 sets both current headers to version 7, retaining the 1 MiB bound,
checksum coverage, host request record, and staged validate-before-commit
behavior. The preparation identity now contains its mode, ordered qualified
roots `(class, name, descriptor)`, and every exact class file in canonical
internal-name order. Dynamic class tags use `u16`: tags 1 through 6 identify
Object, Throwable, Exception, RuntimeException, NullPointerException, and
IllegalMonitorStateException; tags `0x0100` through `0x013f` identify bundle
classes in that canonical order. Versions 1–6 are rejected without migration.

Each v7 object record contains `id:u16`, `class_tag:u16`,
`construction_complete:u8`, `field_count:u16`, the tagged values in the
actual-class declaring-owner layout, then `trace_tag:u8`. Trace tag 0 has no
payload; tag 1 carries `frame_count:u16` and that many `method_id:u16, pc:u16`
pairs in caller-to-creator order. Eligible objects are complete. Throwable
subclasses retain their dynamic class, inherited and hidden fields, and a
validated creation trace. Non-Throwable objects have no trace. The execution
boundary and validation rules are owned by [WP02](wp02-execution-contract.md).
Both core and scheduler modes use this object codec; their surrounding state
remains distinct.

In scheduler mode, the object table is followed by `monitor_count:u16` and
that many records: `object_id:u16`, `owner_thread:u64`, `reentry_count:u32`,
`entry_count:u16`, then the queued thread IDs as `u64`. Only owned monitors
with positive counts are encoded; unowned monitors have no record. Each
context additionally carries `blocked_tag:u8` after its terminal-outcome
payload: tag 0 has no payload, and tag 1 carries the pending monitor's object
ID as `u16`. Its frame table follows. Queue and blocked-cause validation is
part of the restore transaction, not an inferred replay of guest history.

The synthetic native method signatures remain exactly `(I)I`. An `int`
pending result is absent while suspended, and a valid caller stack prefix may
now include a `long`. The original `HostRequest.longPrefix()I` fixture leaves
`5L` below `hostEcho(7)` at the pending call, checkpoints that state, restores
under a fresh host identity, and returns 12. This protects pending-result
prefix width and binding renewal; it does not add a long-valued native hook.

Restore builds and validates a candidate before commit. The target must be
`Running` and have no pending host request. In particular, applying a valid
pending-`hostEcho` image to a target with an active `unsupportedResource`
request returns a target-busy failure before commit; the refusal preserves
its pending request and token, so the matching completion or cancel event
remains acceptable. It also refuses a target with an active pure request
rather than silently retiring it. This explicit refusal avoids silently
discarding any pending operation. No external effect exists in this
experiment for restore or cancellation to undo.

Restore checks target eligibility first: a target that is not `Running` or
still has a pending request returns `BusyTarget` before parsing the image or
comparing selected-entry/program identity. Thus a pending
`unsupportedResource(I)I` target reports busy even when the supplied valid
image selects another entry. The request and current binding remain intact.

For an eligible target, restore verifies the exact prepared program identity
and current/suspended frame verifier facts, then checks that an image's pending
request frame and continuation match the admitted native call and that its
post-argument stack prefix is valid. It also validates the saved next logical
request sequence. Only after all checks and fresh activation acquisition
succeed may it replace target state and retire the prior activation. A bound
target keeps its owner and receives a fresh activation; a detached/new target
restoring a pending request must receive both a fresh owner and activation
before commit. A detached target restored without a pending request remains
detached. No host operation is dispatched during decoding or validation. For
a pending pure request, successful restore returns/reissues a host request
under the new token; a later matching completion supplies the absent result.

## Bounded proof and failure cases

The host-free supervisor starts producer process A, waits for A's successful
OS exit, then launches an independently created restorer process B. Neither
machine lives in the supervisor. A uses a guest expression such as
`5 + hostEcho(7)`, so the caller has an operand-stack prefix below the
consumed argument. A stops on that native call, checkpoints while
`hostEcho(I)I` is pending, injects the controlled result `7`, records the
post-call guest instruction trace and final result `12`, then exits. B prepares
the same bytes and entry, restores the image with fresh host identities,
receives the reissued request, injects the same result, and compares the guest
continuation trace and final result with A. The trace excludes
transient request tokens. Assert that A and B reserved different owner IDs.
The test also sends A's old token to B and
requires rejection without mutation, accepts B's token once, and rejects a
duplicate. The A token differs in owner and activation, so also test a token
with A's owner but B's activation and request sequence; this owner-only
mismatch must be rejected without mutation before the genuine B token is
accepted. A test-only token constructor suffices; no public token-forging API
is added.

For a valid-state use witness, copy the image, change only the pending
`hostEcho` argument from 7 to 8, recompute the checksum, and restore it in a
fresh process C. The reissued operation must carry 8, complete with 8, and the
guest continuation must return 13. This is a well-typed alternate pending
state, not a corruption case; it demonstrates that restore consumes the
serialized request record rather than reconstructing the fixture's original
call input.

An activation-rotation case must use the same target and owner: checkpoint a
pending request with logical sequence 1, complete it, then, before stepping
the continuation, restore that image into the now-`Running` target. The
restored pending request again has logical sequence 1, but has a new activation
identity. The old completion must be rejected and the newly issued token
accepted. This makes epoch rotation observable; cross-process owner mismatch
alone would not prove it. Separately, try a malformed image against an
eligible `Running`, request-free target and verify failure leaves its full
logical state and active identity unchanged.

For request-sequence isolation, run two identical `hostEcho(7)` calls in one
activation, such as `hostEcho(7) + hostEcho(7)`. After request 1 completes and
request 2 is pending, inject request 1's token with result 7. Owner and
activation match, but sequence differs; rejection must preserve request 2,
after which its own token completes the guest result 14.

For identity-reservation atomicity, use two bound, request-free `Running`
targets positioned immediately before their first host call, and the same
valid pending-`hostEcho` image. On the first target, make the provider refuse a
fresh activation; on the second, make it return that target's current
activation. Each restore must fail with the full logical state and binding
unchanged. Then issue the guest request on each target and accept a completion
under its original activation. This separately proves provider failure and
local activation-collision handling do not retire the live binding.

Fork a machine while a pure request is pending as a separate ownership case:
the fork retains the waiting caller but has no callback authority. Sending
the original token to the fork must not accept it; after the fork is bound
with fresh identities, its newly issued token works, while the original token
still works only for the original machine.

Position each machine immediately before the native call for the call-time
failure cases. An unbound precondition and an exhausted
`next_request_sequence` must each make `step` and `run(budget)` stop at the
same PC with the same structured reason and no state change; binding repairs
the first, while an earlier-state restore or new machine is required for the
second. One active `unsupportedResource(I)I` checkpoint refusal must report its
specific policy reason and preserve complete machine/request state; after a
controlled completion or cancellation, the machine follows the stated
transition, without any actual resource effect. Also apply the valid
pending-`hostEcho` image to that active target and require the target-busy
failure and subsequent acceptance of the original matching event.
Representative malformed, wrong-version/program,
invalid call-site/continuation, stale/duplicate,
request-sequence exhaustion, and failed-restore cases must reject without
partial mutation. For a malformed image against an otherwise eligible target,
verify its prior logical state and active identity remain unchanged. A
mismatching `hostEcho` result must likewise be rejected while retaining the
request so the correct result can still complete it. For successful restore,
verify callbacks from the old activation no longer work. A process-local fork
or host-JVM run is not evidence of G3H process recovery.

This proves only one synthetic resumable native boundary and one explicit
unsupported-active policy in the bounded single-thread experiment. It does
not prove CLDC native-library compatibility, arbitrary host effects, media or
network recovery, concurrent requests, scheduler semantics, exactly-once
external work, general checkpoint coverage, or G3H acceptance. The local
process test and fixture provenance are recorded in the [fixture notes](../tests/fixtures/README.md)
and [manifest](../tests/fixtures/manifest.json). Reviewed observations and
measurement limits are in the [host evidence](wp04-host-evidence.md); project
readiness and gate evidence remain in the status and validation documents.

## Synchronous session-owned services

The experimental headless session recognizes the exact public static native
declarations below on `org/j2mevm/probe/SessionServices`,
`org/j2mevm/probe/PackageStreams`, and `org/j2mevm/probe/SessionClock`
with no Code attribute.
Preparation lowers each reachable invocation to a typed, single-instruction
session call. The raw core and scheduler preparers retain their prior
admission rules. The package and qualified roots bind the prepared calls
through their exact class bytes.

| Declaration | Effect |
| --- | --- |
| `setPixel(III)I` | Replaces one in-bounds ARGB pixel and returns zero |
| `putRecordInt(II)I` | Writes a four-byte big-endian integer at a positive ID in the session's `guest-int` namespace and returns zero |
| `getRecordInt(I)I` | Reads a four-byte record from that namespace as a signed integer |
| `PackageStreams.readByte(I)I` | Returns the next unsigned byte of an open stream, or -1 at end of entry |
| `PackageStreams.close(I)I` | Closes the specified open stream and returns zero |
| `SessionClock.delayNanos(I)I` | Returns zero immediately for a zero delay. For a positive delay, resumes the current context with zero at the virtual deadline |

The host opens streams by exact entry name and passes their positive integer
IDs to guest code. The session supports 16 open streams with a combined
4 MiB expanded byte budget. Each cursor advances independently. Closing
releases the stream's byte budget. IDs increase within a timeline and are
never recycled there. An embedding host must discard cached stream IDs
when it replaces the current timeline with a checkpoint.

The handler borrows the session's raster, records, and streams for one
scheduler step. A positive delay uses the session timeline and suspends
only the calling context. A negative delay or a deadline beyond the signed
64-bit nanosecond horizon rejects the call.
On success, the VM replaces the arguments with the returned integer and
advances the caller PC. A rejected service leaves those operands, the PC,
and session data intact and reports a scheduler failure. The service path
uses in-memory state. Its effects become part of the existing
session checkpoint, while the record slot requires an explicit host save.
The session probe namespace has its own contract. CLDC native library
binding, guest resource lookup by name, MIDP LCDUI and RMS, and concurrent
pending requests to external hosts remain separate.

## Concurrent pure host requests

The headless session also admits the exact public static native
`org/j2mevm/probe/SessionHost.echo(I)I` declaration. The caller's argument
is consumed at the invocation. Its context retains the continuation and
has no result until the embedding delivers the saved integer under the
request's token. Other runnable contexts can continue. Missing or retired
authority and sequence exhaustion stop at the call before consuming its
argument. The embedding can inspect outstanding requests in slot order.

Completion validates the token and result before making only that caller
runnable. Session restore validates the whole candidate before reserving
fresh authority. A bound target must rotate its activation, and an unbound
target needs a provider if the candidate contains requests. The embedding
pulls reissued requests after success. A pure pending call can be displaced
by restore because its operation has no external effect.

The embedding can cancel a pending call or report a u16 host failure code.
Either event consumes the matching token, clears that context's frames,
and retains a distinct terminal outcome. Other contexts and shared session
state remain available. A paused session, an owned monitor, or unfinished
construction rejects the event before mutation. The embedding can still
deliver an ordinary completion once the session is resumed. These events
do not synthesize a guest exception or claim to cancel external effects.

## Primitive-array checkpoint extension

Array-only programs emit wire version 8, with runtime token 8 for IntMachine
or 19 for SchedulerMachine. The later arraycopy, LCDUI and arithmetic
capabilities determine the combined profiles. The array feature is
derived from prepared instructions, method/field types and handler types,
not from the bootstrap metadata's presence. Without arrays or LCDUI bodies,
wire version 7 and the 1 MiB core-image limit remain applicable to the base
profile. Array-profile images have an 8 MiB core-image limit. MIDlet
scheduler images allow up to 16 MiB, including up to 4 MiB of exact class
bytes. Other bundle modes retain their 512 KiB class-byte bound. The
session envelope admits the larger core image while the core reader
enforces the applicable bound.

The Large MIDlet profile permits 8 MiB of aggregate decoded image pixels.
The allocator, GC allocation preflight and checkpoint restore use the same
profile cap. The per-image limit remains 4 MiB, and other heap profiles cap
aggregate image pixels at 4 MiB. The overall checkpoint length bound still
applies to the combined image, class, audio and other state.

The expanded MIDlet class table uses reserved scheduler record tags
`0x1040..=0x17ff` for application class indexes starting at 64 and tags
`0x2100..=0x2fff` for typed-array indexes starting at 256. Earlier
indexes retain their original tags. Decode resolves each index against the
prepared class environment and bounds each field payload by its layout.

Class tags 1–8 and user tags remain unchanged. Tags 9/10 denote int[]/byte[];
11/12/13 denote IndexOutOfBoundsException, ArrayIndexOutOfBoundsException and
NegativeArraySizeException. The added exception records use ordinary instance
encoding. An array record has the existing id/class/complete prefix, a u32
length, then big-endian i32 elements or raw byte bits, followed by the zero
trace tag. Arrays must be complete and have no throwable trace. Their class
selects the exact body; they cannot carry instance fields. Wire-7 readers
reject all five new class tags.

Decode checks per-array length, checked payload arithmetic and the aggregate
4 MiB array budget before allocating each body. The candidate graph must
retain typed references, unique IDs and exact bodies. IDs follow the selected
wire profile's dense or explicit-ID rules. Restore validates
the whole candidate before replacing live state, preserving aliases and the
next object identity. The array token is orthogonal to preparation mode:
generic scheduler and MIDlet programs keep their distinct mode identities.
Token 19 retains callback, timer and host-request records and admits either
fixed slots alone or additional independently activated callbacks. It remains
19 when those contexts exist; it never falls back to dynamic-callback token 15.
MIDlet wrapper versions continue to describe their own lifecycle metadata.


### Arraycopy capability in wire 8

When neither LCDUI nor arithmetic capability applies, prepared arraycopy
instructions or ArrayStoreException types/handlers select runtime token 9 for
IntMachine or 20 for SchedulerMachine. Earlier array
programs keep 8/19. The wire remains version 8 with the same heap/body layout
and limits. New class tag 14 denotes ArrayStoreException and uses ordinary
instance/throwable encoding; the decoder admits it only with the new runtime
capability, never under 8/19 or wire 7. Prepared behavior, rather than always
present bootstrap metadata, selects that capability, including when a higher
combined runtime token applies. Restore rejects a
checksummed runtime downgrade before changing the target.

Runtime 20 retains the same timer, host and callback fields as 19 and remains
orthogonal to preparation modes 2/3 and MIDlet wrapper versions. Independent
contexts keep token 20; they do not select dynamic-callback token 15. The
creation trace for an implicit arraycopy fault ends at the original guest
invokestatic PC. Original separate-process continuations covered before/after
copy, caught ArrayStoreException state, wide invocation frames, an independent
callback and a notifying MIDlet, without serializing a host continuation.

### Char-array capability

Prepared `[C` types, `newarray` atype 5, `caload` or `castore` select core
runtime 15 and scheduler runtime 26. They supersede lower capability tokens
while retaining the feature-selected wire format and size limits. Programs
without char arrays retain their previous profiles. Class tag 24 identifies
char[]; its array body stores length:u32 followed by big-endian u16 units and
a zero trace tag. Decode charges two bytes per element to the existing checked
array budget before allocating the body. Char arrays require the prepared
char capability independently of bootstrap metadata; int[]/byte[] admission
does not admit a char[] record.

After collection or non-dense ID history, char programs use wire 11 and keep
runtime 15/26. Other explicit-ID programs retain 14/25. The reference width
is selected by wire format independently of the primitive payload width.
The same staged graph/type/budget validation applies to core and scheduler
restore. This does not admit scalar C method/field descriptors, other new
primitive arrays or String APIs.


## String capability

Reachable String literal/call/constructor operations or guest String type
references select core runtime 16 and scheduler runtime 27, superseding char
15/26 and lower capabilities. Wrappers are installed only when called; unused
bootstrap metadata cannot enable the feature or shift String-free method IDs.
The wire is 8 for String-only/array programs, 9 with LCDUI images and 10 with
UI; sparse/allocation-history heaps use 11 and preserve runtime 16/27.
The String-only core-image bound is 8 MiB; LCDUI/UI retain 12/16 MiB. Separate
4 MiB array/image budgets and the 1 MiB String UTF-16-byte budget compose
within those bounds. Old String-free profiles and bytes remain unchanged.

Guest method admission remains capped at 64. Both checkpoint validators allow
the six bootstrap methods, the existing UI allowance, and at most four extra
String constructor wrappers when String capability is prepared. These generated
wrappers are deduplicated by descriptor and do not consume the guest method
budget. A valid non-UI program can therefore have 74 prepared methods; programs
without String retain their previous total-method cap.

Class tag 25 identifies String. Its body is interned:u8 (only 0/1), length:u32,
then exactly length big-endian u16 units, followed by the existing zero trace
tag. Reference width follows the selected wire independently. Decode requires
prepared String capability and completed construction, and charges checked
length*2 to the aggregate String budget before reading/allocating payload.
Candidate graph validation requires exact class/body pairing, no String
Throwable trace, valid IDs/references and unique contents among interned
records. Noninterned equal Strings remain distinct valid objects. Membership
lives only in these heap records; no host pool, pointer or scope is serialized.

Restore validates the entire candidate before replacing live state or renewing
host authority. Canonical roots, aliases, copied units, sparse IDs and the next-ID
counter survive both core and constructor-launched session recovery in different
processes. Scheduler 27 remains fixed for independent callbacks; dynamic context
count cannot downgrade it. Runtime downgrade, malformed flags/lengths and
canonical duplicates are rejected before mutation. Caught constructor failures
are reclaimed by the shared safe-boundary collector once unreachable; active
construction and reachable incomplete records remain unsupported for snapshots.

## LCDUI image heap codec

Prepared LCDUI operations or Image/Graphics/IllegalArgumentException/
IllegalStateException types select wire 9, core runtime 10 or scheduler
runtime 21, unless the arithmetic capability below selects runtime 11/22.
Metadata presence alone does not enable it. Earlier programs
retain their wire 7/8 and runtime profiles. The LCDUI capability raises the
core-image cap to 12 MiB, allowing separate 4 MiB array and 4 MiB image
payloads plus bounded metadata. Older core limits remain 1 MiB or 8 MiB.
The session envelope accepts the larger core but its decoder still delegates
profile-specific validation to the core.

Tags 15/16 denote Image/Graphics and 17/18 denote the added runtime exceptions.
Older profiles reject these records. Arraycopy tag 14 remains separately
gated by prepared arraycopy/ArrayStoreException use, including in wire 9.
Image records use the common id/class/complete prefix, then width:u32,
height:u32, mutable:u8, pixel_count:u32 and big-endian ARGB:u32 words, followed
by zero trace tag. Pixel count must match validated dimensions; aggregate
pixel bytes are checked before allocation. Mutable pixels must be opaque.

Graphics records use the same prefix, then target:u16, target width/height:u32,
ARGB color:u32, translation x/y:i32, physical clip x/y:i32 and width/height:u32,
followed by zero trace tag. The high bit of the Graphics width word denotes
dotted stroke for both image and screen targets. Earlier checkpoints have
this bit clear and restore a solid stroke. After separating the flag, width
is subject to the usual dimension and pixel-budget checks. For an image target
the candidate graph must contain the mutable Image with matching dimensions.
Clip and translation must
satisfy the backend reconstruction rules, and the MIDP color must be opaque.
These cached dimensions constrain the association; the Image alone owns
pixels. No host resource identity or native continuation is encoded.

Runtime 21 remains independent of generic/MIDlet preparation modes and keeps
its feature token with extra callback contexts even when no primitive array
is prepared. Lifecycle wrapper selection still follows its own metadata.
Implicit native faults retain the original guest invocation PC; restore
checks each fault against the admitted API operation's exception contract.

## Arithmetic fault checkpoint capability

Prepared int/long divide/remainder operations or ArithmeticException types
select core runtime 11 and scheduler runtime 22. Always-present bootstrap
metadata does not select the capability. Class tag 19 is ArithmeticException;
its empty instance body and creation trace use the existing record layout.
Earlier profiles reject that tag before reading its body. Encoding and graph
validation also require the prepared capability.

Wire versions remain 7/8/9 according to the existing array/image bodies, with
their unchanged 1/8/12 MiB limits. Runtime 11/22 supersedes the lower runtime
token when features are combined; array, arraycopy and LCDUI record admission
remain separately gated. Programs without arithmetic faults retain their old
profiles. Runtime 22 is retained with independent callback contexts even if
there are no prepared arrays or LCDUI types. Preparation mode and MIDlet
wrapper selection continue to follow their own metadata.

An implicit arithmetic creation trace must end at the actual division or
remainder opcode in the prepared method. Other instruction kinds are rejected
as origins. Target replacement still occurs only after complete header,
identity, graph, frame and context validation; no host exception stack or
native continuation is saved.

## Reference-check checkpoint capability

Prepared `checkcast`/`instanceof` instructions or ClassCastException types
select core runtime 13 and scheduler runtime 24. Class tag 23 represents
ClassCastException, using the existing empty instance/creation-trace layout.
Encoding, decode and graph validation require this prepared capability;
bootstrap metadata alone does not enable it. An implicit cast fault's trace
must end at a `checkcast` instruction, rather than an arbitrary reference
operation or `instanceof`.

This capability supersedes lower runtime tokens while retaining the existing
wire and size profile: 7/8/9 with 1/8/12 MiB, or wire 10 with 16 MiB for UI.
Array, arraycopy, arithmetic and LCDUI record gates remain independent. Type-check targets participate in those
feature checks, including targets named only by an instruction. Runtime 24
also admits validated independent callback contexts without changing its
token. Programs without reference checks or ClassCastException types retain
their previous profiles. Full candidate validation still precedes target
replacement or host-identity reservation; no host type or pointer is saved.

## Canvas screen and UI checkpoint capability

Prepared UI classes/callbacks select wire 10 and scheduler runtime 23, with
core semantic reservation 12. Reference-check capability supersedes these
semantic tokens with core 13 and scheduler 24 while retaining wire 10 and
its size limit. UI is admitted through MIDlet sessions, not a
new standalone core launch mode. The core image cap is 16 MiB: arrays and
offscreen images keep their separate 4 MiB payload budgets, and the canonical
opaque screen has the existing 1,048,576-pixel bound. Earlier programs retain
wire 7/8/9, semantic profiles and byte layouts. Arithmetic, arraycopy, array
and LCDUI record gates remain independent when composed with UI.

Class tags 20/21/22 identify Display/Displayable/Canvas. Only Display is a
concrete platform heap body; its common id/class/complete prefix is followed
by owner MIDlet:u16 and zero trace tag. User Canvas instances retain the
ordinary user field-vector layout. The graph requires exactly one metadata
record for every completed user Canvas and at most one Display with its typed
MIDlet owner. Abstract platform Displayable/Canvas instances remain invalid.

In wire 10, Graphics bodies prefix their old state with target_kind:u8:
0 followed by Image:u16, or 1 followed by Canvas:u16 and paint_context:u64.
The following dimensions, opaque color, translation and physical clip retain
the established encoding and backend invariants. Image target checks are
unchanged. Screen state must match the canonical screen dimensions. Each
paint context issues one Graphics identity; expired identities retain their
spent context ID and are never renewed by another paint. A live lease must
match the active paint, its Canvas, its Graphics object and the executing
context. Initial dirty bounds do not restrict later legal setClip expansion.

After the object records and before monitor records, the UI block contains:

- Screen width, height and pixel count as u32, then big-endian ARGB:u32 words.
- Optional Display/current IDs as u16, with zero meaning absent; pending tag
  0 means no request, 1 background request, and 2 carries a Canvas:u16.
- Committed foreground and application foreground-interest bytes, then
  Canvas-count:u16. Each Canvas has id:u16, sized/shown bytes and optional
  dirty rectangle (presence:u8, x/y:i32, width/height:u32).
- Active tag:u8; when present, context:u64, Canvas:u16, callback-kind:u8
  (size/show/paint/press/release/hide = 0..5) and optional Graphics:u16.
- A canonical 0/1 startup latch, set by the lifecycle controller's first
  accepted start request and retained independently of later lifecycle pause.

The completion record can remain until the next controller boundary; a
terminal context has no executing frame and cannot use its paint lease.
Restore validates dimensions/counts/opacity, unique Canvas and paint IDs,
current/pending types, visibility/phase consistency, exact prepared callbacks,
active context/receiver/Graphics links, drawing state and scheduler bounds
before any target mutation or host identity reservation. General callback
activation cannot bypass the Canvas event lane. Constructor-in-progress
images retain the earlier explicit unsupported-state boundary.

UI sessions use outer J2MSES version 5. Its raster width/height fields are
both zero and no duplicate raster follows the core image. Timeline data is
followed by streams-present:u8 (0/1), optional used-stream state, records and
the usual CRC. Legacy envelopes keep their original private probe raster
layout. UI screens are read-only through the public host surface accessor;
surface_mut returns None, while legacy sessions return Some.

The explicit host foreground override is an external control, like emulator
pause/rate; restore preserves the target override rather than serializing an
OS-window grant. Only the lifecycle controller enables automatic AMS admission from the saved
startup latch. Raw scheduler/headless targets deny foreground by default,
including after restoring a started image; an explicit host grant is required. Application setCurrent can express interest but cannot revoke
a target host denial. Lifecycle restore also checks the startup latch against
the selected hook/state. Rendering output, filter history, GPU handles and
host callback authority are not guest screen identities in this block.

Original producer/restorer processes continue first paint, clipped repaint
and foreground-show suspensions to exact final lifecycle/session images and
pixels. In-process host-request recovery proves fresh host authority while
retaining the active paint lease, and correctly checksummed hostile UI graphs
are rejected before reserving that authority. This does not establish device
AMS behavior, complete game-save state, 3D rendering or MIDP conformance.

## Explicit heap identities and collection

When record IDs or allocation history cannot be represented by the original
dense sequence, checkpoints use wire 11, core runtime 14 or scheduler runtime
25 for programs without newer prepared capabilities; char arrays use 15/26
and String uses 16/27.
Dense heaps with the original next-ID state keep their prior profile and byte
layout. Prepared feature/body validation and the existing 1/8/12/16 MiB
size limits remain independent of the new identity representation; wire 11
does not admit APIs or object kinds absent from the prepared program.

The explicit-ID profile widens every object reference and record/monitor key
to a big-endian u64. Immediately after object_count:u16 it stores
next_object_id:u64. Heap records carry their actual logical ID, ordered
strictly increasingly; monitor keys resolve that ID to the aligned record.
All references, including UI selections, Graphics targets, invocation receivers
and uncaught outcomes, use the same width. Existing field/body/frame encodings
otherwise retain their meaning. No host pointer, handle scope or resource
identity is serialized.

Decode rejects zero, duplicate or descending record IDs, dangling references,
a zero counter, and any record ID greater than or equal to that counter.
The exhausted counter u64::MAX is representable; a subsequent allocation
fails explicitly. Validation completes before replacing state or refreshing
host authority/scope. Restore of old dense profiles reconstructs the next ID
as object_count + 1; explicit images preserve it even after all prior records
were collected. Counter values and IDs above u16 are exercised directly.

Collection itself is not a partially executed instruction or a serialized
pending operation. A snapshot at a supported instruction boundary after
collection contains the compacted graph and counter. Constructor-in-progress
checkpoint rejection remains unchanged. Separate producer/restorer processes
continue post-collection callback timers and active paints to identical final
session/lifecycle bytes and pixels. These proofs cover VM-owned state, not
external effects or a complete game save. The collection/root contract is in
the [execution contract](wp02-execution-contract.md#explicit-heap-identities).


### Memory-only byte-output capability

Prepared guest OutputStream/ByteArrayOutputStream uses core runtime semantics
18 and scheduler semantics 29. It composes with existing array/UI formats and
the sparse explicit-ID format; programs without this capability retain their
previous profiles. The two ordinary protected fields count within the existing
64-field total budget. A shared admitted-method list bounds and deduplicates
the ten possible platform wrappers, and the same allowance is used by core and
scheduler checkpoint validation.

No stream payload tag or native identity is serialized: ordinary instance
fields, byte arrays and stepped default-method frames contain all state.
Types/references/layouts are validated before restore mutation; mutable
buf/count are not required to describe a valid prefix at every instruction
boundary. Known synthetic IO frames and their exact fault origins participate
in linked throwable traces. Active construction remains UnsupportedState;
caught trusted constructor failures reuse full-root orphan cleanup. See
[execution behavior and limits](wp02-execution-contract.md#memory-only-guest-byte-output).

### MIDP platform requests

The guest binding implements the MIDP 2.0 JSR 118 public
`MIDlet.platformRequest(String)` contract: the call completes without waiting
for the requested action, returns true when the MIDlet suite must exit first,
and returns false when the request can be handled while it remains active.
For after-exit requests, only the last request is handled. An empty string
cancels pending requests and returns false; an unsupported request throws the
public `ConnectionNotFoundException`. The MIDP 2.1 maintenance changelog did
not add the proposed extra request types, so this binding uses the published
MIDP 2.0 signature and behavior. These are guest API semantics, not claims of
device compatibility.

The host installs a side-effect-free classifier for the URL's original UTF-16
units. It must return promptly and classify only capabilities the host can
offer. For each supported concurrent request, the VM synchronously calls the
adapter's nonblocking ingress hook before returning from that guest
instruction. The hook hands the request to host-owned permission handling; it
must not start the requested action. The host can retain and resolve each
concurrent request independently after explicit user acknowledgment. The VM
does not queue concurrent requests. An empty URL clears the deferred
after-exit request and tells the adapter to cancel unaccepted concurrent
prompts. After-exit requests remain in one latest-request slot; the embedding
can acknowledge the exact sequence only after lifecycle destruction and
cleanup have completed. The VM never opens a URL, launches an application,
dials, browses, or installs content.
Unsupported URL syntax or a capability the adapter cannot offer is reported
through `ConnectionNotFoundException`; the host classifier owns protocol and
scheme support. The implementation bounds a guest URL at 4096 UTF-16 units;
this limit is project policy.

Programs that reach this binding use outer J2MSES version 8, while their
scheduler image format remains unchanged. The envelope stores the sequence
counter and latest deferred after-exit request. The concurrent ingress adapter
and its pending prompts are transient host state: restore never invokes the
classifier, resubmits a concurrent request, or acknowledges/dispatches the
deferred request. Restore discards any old adapter-owned concurrent prompts
through its cancellation hook. The embedding must obtain fresh explicit
permission before any restored after-exit action. A separate-process fixture
checks no automatic resubmission on restore, stale/early after-exit acknowledgment rejection,
explicit handling after destruction, and no replay after an acknowledged
checkpoint is restored. Its host adapter records deterministic test actions
only. The API behavior reference is the public
[MIDP 2.0 MIDlet API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
and [ConnectionNotFoundException API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/io/ConnectionNotFoundException.html);
the [MIDP 2.1 maintenance change log](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)
records that proposed additions to request types were rejected. The
specification-document terms and any implementation-use grant remain
unresolved.
