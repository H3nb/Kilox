# Technical architecture — proposal v1

**Status:** Proposed behavioral contracts plus implementation hypotheses, not a completed implementation. Outbound license and clean-room policy are decided in [ADR-0002](adr/0002-gplv3-only-and-clean-room.md). [ADR-0004](adr/0004-staged-delivery-and-recoverable-state.md) proposes the staged delivery baseline. Sections 9–13 clarify required outcomes without freezing data structures. Revisit implementation hypotheses after experiments; change a contract explicitly when evidence requires it.

## 1. The question we must answer

Can a purpose-built Rust VM execute relevant Java ME bytecode while owning **all recoverable VM state**, such that a checkpoint can restore into an entirely new VM instance (ideally another process) and produce equivalent subsequent VM-visible behavior? A reliable *game* save state requires extra control over host effects and resources.

## 2. Boundary of responsibility

```text
+------------------------- optional hosts --------------------------+
| Desktop test harness / future Android host adapter (not yet made) |
| UI, graphics, sound, input, wall clock, file/network, device APIs   |
+-------------------------------+-----------------------------------+
                                | explicit calls + event protocol
+-------------------------------v-----------------------------------+
| CLDC / MIDP runtime libraries (future, independently implemented)  |
+-------------------------------+-----------------------------------+
| Rust VM core                                                       |
| class loading & validation | interpreter | linking/initialization  |
| typed frames & operand stack | logical object identities + heap    |
| virtual threads, monitors & scheduler | exceptions | checkpoints    |
+-------------------------------------------------------------------+
```

A host adapter must not mutate VM internals through arbitrary shared pointers. The VM should use explicit events and host service calls. Section 10 defines the proposed pending-operation lifecycle; its representation and feasibility still require G3H evidence. Logical graphics/audio/storage state belongs to the recoverable runtime where supported; native devices and handles belong to the host. The diagram locates execution services, not permission to hide guest-visible state in the host.

### Package bytes

`archive::PackageArchive` indexes a caller-owned, single-volume classic ZIP
from memory. It supports stored and raw DEFLATE entries, including streamed
data descriptors. It validates local/central metadata, descriptor values and
contiguous local record ranges before indexing case-sensitive UTF-8 names.
Reading a named file verifies the exact expanded length and CRC-32. The host
limits are 16 MiB input, 16 MiB per expanded entry, 64 MiB total declared
expansion, 4,096 entries and 1,024 bytes per name.

The accepted layout follows [PKWARE APPNOTE 6.3.10](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT)
§§4.3.7–4.3.9, 4.3.12, 4.3.16, and 4.4.4–4.4.5. Package policy excludes ZIP64,
encryption, multi-volume archives, path normalization and filesystem extraction.
APPNOTE §4.4.4 leaves bits 1 and 2 undefined for stored entries. The reader
tolerates those compression options as package policy; payload interpretation
still follows the method field. Local and central flags must match exactly,
and unsupported flags, including encryption, remain rejected.
For legacy packages with stored data, the reader accepts up to three trailing
zero bytes in a local extra field when they align the data to four bytes.
This package policy permits padding after complete extra records. Central
extra records still follow APPNOTE §4.5.1 without that allowance.

The package reader can return the main attributes from the canonical
`META-INF/MANIFEST.MF` entry. It caps the expanded entry at 256 KiB,
checks the entire entry's length and CRC, and reads up to the first blank
line. It accepts CRLF, LF and CR line endings, unfolds continuations before
decoding UTF-8, and rejects duplicate names case-insensitively. The reader
exposes values as metadata. Class admission, JAD reconciliation, suite
selection, and signature verification remain separate.

The public `PackageArchive::manifest_main()` keeps rejecting a final header or
continuation without its required line terminator, matching the Oracle
[JAR manifest grammar](https://docs.oracle.com/javase/8/docs/technotes/guides/jar/jar.html).
MIDlet suite identity matching uses a crate-private path that also accepts one
syntactically complete final header or continuation ending at EOF. This is a
narrow compatibility policy for untrusted suite packages: it uses the same
256 KiB, expanded-length and CRC checks and leaves every other parser rule
unchanged. Generic archive reads keep the strict parser behavior.

The local `descriptor::ApplicationDescriptor` experiment reads borrowed UTF-8
JAD attributes under a 256 KiB input and 4,096-attribute bound. Names retain
their exact case. The reader trims space and tab around values, ignores
empty lines, and requires LF or CRLF after each attribute. Duplicate names,
invalid name characters, control characters and invalid UTF-8 fail parsing.
The [JSR 118 package contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/package-summary.html)
provides the descriptor syntax. `open_matching_archive` requires nonempty
values for its five mandatory attributes, checks the declared byte length
against caller-supplied JAR bytes, opens the bounded archive and compares
name, version and vendor with its CRC-checked manifest. The method returns
the indexed archive.

`MidletRuntime::new_from_package` launches one numbered entry from local JAR
bytes and an optional UTF-8 JAD. It follows the JSR 118 MIDP 2.0 package
sections on the manifest, application descriptor and MIDlet attributes.
Identity must match for a supplied JAD. Its other attributes override manifest
defaults for this untrusted runtime. The first missing ordinal ends the list.
The selected entry needs a display name and a dotted ASCII class name. The
existing bundle preparer checks the selected class and its public no-argument
constructor. The bounded launcher accepts CLDC-1.1 with one profile
declaration, either MIDP-2.0 or MIDP-2.1. For MIDP-2.1 it also checks
the effective runtime environment. `MIDP.CLDC` is the sole accepted value and
the default when the attribute is absent, as defined by
[JSR 118 MR2, accepted change 22](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf).
Profile declarations select package admission rules. Supported guest
behavior remains defined by the execution and library contracts.

The host supplies the bytes directly. The URL stays metadata, and icon
resolution, installation, signature validation and concurrent MIDlets in a
shared suite remain open. The bounded `MIDlet.getAppProperty(String)` binding
uses exact-case descriptor names first, then ASCII case-insensitive manifest
names. This follows the MIDP 2.0 API and untrusted-suite precedence contract;
the [MIDlet API contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
defines null and override behavior, and the
[JSR 118 packaging rules](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/package-summary.html)
define exact descriptor-name matching. The JSR 118 MR2 change log does not
revise this API. The merged property set is immutable for the session. When
prepared guest code calls this method, the existing session checkpoint
identity also includes a deterministic fingerprint of descriptor attributes,
so restoring with a different JAD is rejected without changing the checkpoint
layout. Otherwise the existing JAR identity is retained. Recovery callers
must construct a fresh-process target with the same JAD; in-process restore
reuses the runtime's retained property map.

## 3. Early target and exclusions

- Target **CLDC 1.1 semantics** initially; investigate 1.1.1 before freezing affected core behavior. Deliver MIDP 1.0–2.1 compatibility before full MIDP 3.0. CLDC 1.0 behavior still requires a separate contract. See [profile evolution](profile-evolution.md) for sources, gaps and deadlines.
- Prove class-file parsing and a **small, explicit opcode subset** first. Do **not** assert support for all Java SE class-file versions. Select accepted versions from CLDC requirements and real fixtures, then reject unsupported versions transparently.
- Verify class-file structure, instructions, constant-pool indexes, code boundaries, and stack/local types before execution. CLDC has its own verification/preverification model; supporting Java SE bytecode validation alone is insufficient.
- Start single-threaded to prove restore, then expand to virtual threads and monitor semantics. Do not market single-thread success as full CLDC threading support.
- No JNI, reflection beyond target API, native JIT, full Java SE library, or manufacturer-specific JSR at this phase.

## 4. Execution state (proposed ownership)

The VM must own, or explicitly reconstruct, the following (enumeration incomplete until proven):

| State | Examples / invariants |
| --- | --- |
| Loaded classes | Class identities, resolved constant-pool entries, initialization status, static fields, code/fixture hashes |
| Threads | Stable virtual IDs, run/block/wait status, current PC, invocation frames, local variables, operand stacks, exception state |
| Heap | Stable logical object IDs, types, arrays/fields, identity/hash invariants, GC roots, allocation bookkeeping |
| Synchronization | Monitor owner, reentrancy count, waiting/entry queues, wakeup deadlines |
| VM services | Virtual time, deterministic PRNG state when owned by VM, queued input/events, permission/context metadata |
| Host boundary | Pending operations represented by resumable descriptors **only where possible**; external resources need explicit rebind/recreate policy |

**Important:** A Rust address, reference, heap index that may be reused, OS thread ID, audio handle, GPU texture ID, file descriptor, socket, or wall-clock reading is **not** a durable snapshot identity.

### Object reference hypothesis

Use stable logical handles rather than serialized raw pointers. Consider an ID plus generation to detect stale handles, but benchmark overhead and correctness first. Object identity and `==` must remain stable over GC and restore. The exact heap and collector design is **not yet selected**.

### Offscreen pixels

`surface::Surface` owns up to 1,048,576 row-major ARGB words. It fills clipped
rectangles and copies pixels between surfaces or within one surface. An
overlapping copy reads the original source values. The stored dimensions
and exact row-major words are sufficient to reconstruct a surface without
host resources. LCDUI drawing state, image identity, aggregate session limits,
and presentation belong to the future runtime integration. The experimental
headless session captures the surface alongside the scheduler.

### Interpreter hypothesis

Explicit VM-owned frames with PCs, typed locals/operand stacks, and Java exception propagation make checkpointing more tractable than borrowing the host's native call stack. Rust integer operations must reproduce Java semantics (overflow, signed shifts, divide-by-zero, conversions); double-slot long/double, float behavior, and type safety need targeted validation.

### Scheduler hypothesis

Use VM-managed virtual threads with **bounded instruction-budget preemption / safepoints**, not a purely voluntary yield mechanism: tight loops can otherwise starve other threads. This is an *investigation*, not a claim of matching every JVM scheduling detail. Monitors, memory visibility, `wait`/`notify`, sleeps, interrupts and class initialization locks need explicit conformance tests. Snapshot can occur only at a globally consistent VM-owned safepoint with host callbacks quiesced or representable.

## 5. Snapshot and restore contract

There are **two distinct milestones**:

- **Core snapshot:** restore bytecode-visible state wholly owned by VM. This proves PC/frames/heap/classes/virtual threads can continue from a new instance.
- **Game snapshot:** core snapshot **plus** MIDP/JSR runtime, media/renderer state, device input, timers and persistent/external resource reconciliation. This is **not guaranteed** by core snapshot success.

The local W14 [checkpoint contract](wp03-checkpoint-contract.md) chooses a
narrow core-state wire format; its [evidence](wp03-checkpoint-evidence.md)
does not establish recovery of the full runtime below. A proposed future
complete-runtime envelope is:

```text
magic | format_version | VM_semantics_version | fixture/runtime hashes
      | configuration/permissions | virtual clock/event epoch
      | classes/statics | heap+object identities | threads/frames/monitors
      | VM service state | host-rebind manifest | integrity check
```

- **No direct binary dump of Rust structs.** Use an explicit versioned encoding with clear endian, bounds and schema rules.
- Validate snapshot integrity and compatibility **before** mutating active VM state; restoration should be atomic or leave prior state untouched.
- Restores must reject incompatible code/runtime versions and malformed references rather than guess.
- No active unmanaged host I/O may silently survive; define what is replayed, recreated, cancelled, or declared unsnapshotable.
- Time and input nondeterminism must be virtualized or recorded to make continuation comparable. Rewind adds rolling checkpoints or event replay; memory/latency tradeoffs must be measured later.
- Security: Treat JARs and snapshots as untrusted. Enforce length, nesting, allocation, instruction and resource limits; fuzz parsers once present.

### Experimental headless session image

`HeadlessSession` owns the scheduler, one offscreen surface, isolated records,
an input timeline, and open package streams. It borrows one immutable JAR
for resource reads. The session image binds the exact package through SHA-256 and stores
the bounded scheduler image with the other session state. Repackaging
changes the session identity.

The image uses big-endian integers. After the eight-byte `J2MSES\0\0` magic
and u16 format version come 32 digest bytes, a u32 scheduler image length,
and u32 width and height. The scheduler image and row-major u32 pixels follow.
Version 3 places the timeline after the pixels and before the records. It
stores the u64 clock value, a u16 input count, and each queued input's u64
timestamp, u8 press/release tag (1 or 2), and i32 key code. The record section
starts with a u16 count, followed by records ordered by namespace bytes and
numeric ID. Each record has a u8 namespace length, UTF-8 namespace, u32 ID,
u32 payload length, and payload.

Version 4 inserts the stream table between the timeline and records. It
stores the next u32 stream ID and a u16 count. Each entry has a u32 ID,
u32 position, u16 name length, and that many UTF-8 name bytes. The entries
are ordered by ID. Restore rereads and verifies each named ZIP entry and
checks that the position is within the expanded payload. Stream contents
come from the exact JAR, so the image carries no payload copies or native
handles. A session that has never issued a stream ID writes version 3.

Version 2 restores its record section and starts with an empty timeline at
time zero. Version 1 also starts with an empty record collection. Versions
1 through 3 restore with no open streams and the next ID set to one. A final
u32 CRC-32 covers all preceding bytes. The size limit is 1 MiB of core data,
4 MiB of pixels, 280,834 bytes for records, 1,674 bytes for the timeline,
16,550 bytes for stream metadata, and 58 envelope bytes.

Each namespace has 1–64 UTF-8 bytes and excludes NUL. IDs are nonzero and
assigned by the host caller. A session may contain at most 256 records,
256 KiB of total payloads, and 64 KiB per record. Empty payloads are valid.
Restore verifies identity and stages the surface, records, timeline, and streams
before the scheduler validates its own candidate. After scheduler restore
succeeds, the staged state replaces the prior values by infallible moves.
A failed restore preserves the session. External persistence uses the
separate record-slot operations below.

## 6. Proposed interface (behavioral, not committed API)

A future embedding API should support separate operations akin to `load`, `step(instruction_budget)`, `inject_event`, `checkpoint`, `restore`, and `inspect_status`, returning structured errors and host requests. **These are conceptual operations, not Rust functions currently available.** The host contract, ABI and concurrency model remain open.

## 7. Open decisions — resolve with experiments

1. Which CLDC-permitted class-file versions and verifier semantics do real target JARs require?
2. Can frames and monitors be checkpointed at instruction/safepoint granularity without unacceptable performance loss?
3. How should native CLDC methods / asynchronous host calls suspend and resume? What makes a resource unsnapshotable?
4. What is the minimum deterministic virtual clock, scheduling and I/O recording model?
5. How much memory and time do full vs incremental snapshots consume on realistic games?
6. Which host capabilities are needed before MIDP testing, and how do we map failures to user-visible messages?
7. How do we resolve implementation-use terms of JSR 139 / JSR 118, TCK/branding requirements and GPLv3 obligations for any future integration?

## 8. Specification references and provenance

- CLDC 1.1 (JSR 139): https://www.jcp.org/aboutJava/communityprocess/final/jsr139/
- CLDC 1.1 API: https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/overview-summary.html
- MIDP 2.0 lifecycle (JSR 118): https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/package-summary.html
- General JVM format/bytecodes (used with CLDC caveats): https://docs.oracle.com/javase/specs/jvms/se8/html/

See [specification-map.md](specification-map.md) for the precise version hierarchy and [licensing-and-provenance.md](licensing-and-provenance.md) for implementation-access caveats. The modern JVMS site is **informative** until reconciled against the historical JVMS edition referenced by JSR 139. Do not copy reference implementation sources, libraries, TCKs or proprietary game assets into the repository.

## 9. Canonical state, safepoints and cache ownership

These project contracts enable recovery; they do not add requirements to the
Java specification or prove a particular implementation efficient.

| Owner | State required for continuation | Reconstructable / external material |
| --- | --- | --- |
| VM | Frames/PCs, locals/stacks, heap identities, statics, initialization and exception state, scheduler/monitor state | Decoded-instruction and resolution caches may be rebuilt if behavior is preserved |
| Java ME runtime | MIDlet lifecycle, event queues, mutable image contents/drawing state, supported media timeline, session-managed RMS | Immutable assets may be reloaded only with verified content identity |
| Host adapter | Delivery/cancellation tracking and actual device resources | Windows, GPU/audio handles, file descriptors and connections are never portable snapshot identities |
| Debugger/control layer | Explicit commands and inspection points | UI views are not guest state; pending commands must not leak into a restored timeline |

Use one authoritative owner for each logical state item. A cache may be omitted
from snapshots only if recreating it cannot change required guest-visible
behavior. A mutable image cannot be replaced by its original asset unless all
subsequent modifications are also reconstructed. Media seeking/decoder state
and completion callbacks require resource-specific proof; exact audio output
is not automatically preserved by remembering a playback timestamp.

Define the commit boundary of an instruction/runtime operation before allowing
pause or checkpoint there. At a safepoint, PCs, stacks, roots, exceptions and
pending operations describe one coherent execution state. Checkpoint latency
must account for long native helpers; helpers must finish within a declared
bound or expose a resumable logical operation. Do not serialize a Rust closure,
future, native stack or borrowed pointer as the sole pending continuation.

Failed restore must leave the prior active VM and its managed storage intact.
Validate a candidate state and stage resource reconstruction before publishing
it as active. If staging fails, release candidate resources; do not execute
guest-visible effects during validation. Coordinate storage and runtime commit
so failures cannot expose a half-restored session. These properties need tests,
not an assumption that swapping a heap alone is atomic.

### Package PCM playback

MIDP audio accepts RIFF/WAVE PCM with mono or stereo unsigned 8-bit
or signed 16-bit samples. `Manager.createPlayer(InputStream, String)`
reads the guest stream through ordinary virtual calls, including short
reads from guest subclasses. The stream path consumes the source before
returning an unrealized `Player`. It preserves that stream for `close()`.
The project-defined `resource:/` locator reads from the current suite JAR.
The capability queries report the supported WAV type and resource protocol.

The VM owns decoded interleaved samples, the lifecycle phase, the offset,
the clock anchor, the remaining passes, volume and mute. Playback advances
from explicit nanosecond clock input and reports media time in microseconds.
A finite player advertises its completion deadline to the session driver.
The stream input limit is 1 MiB and decoded clips share a 4 MiB sample
budget. These are project limits. MIDI, encoded audio and tone generation
remain open.

PCM Players accept listener registration by guest object identity. Null
listeners and duplicate registrations have no effect. Removal affects
future events. Each queued delivery keeps the listener registered when
the event was posted. Registering or removing a listener on a closed
Player raises IllegalStateException.

The scheduler delivers `playerUpdate` asynchronously in per-Player FIFO
order. STARTED, STOPPED and END_OF_MEDIA carry boxed Long positions in
microseconds. Each loop boundary produces END_OF_MEDIA followed by
STARTED when playback continues. VOLUME_CHANGED carries the Player's
VolumeControl and CLOSED carries null. Event names have the same canonical
String identities as the API constants. The Player retains at most eight
listeners and 128 outstanding deliveries. A clock jump or registration
that exceeds a bound fails explicitly.

The existing Player checkpoint record has a tagged extension for listener
registrations, pending deliveries and the active callback context. The
collector retains queued receivers and the source Player. Restore checks
listener types, queue bounds and active context ownership before
installing state. A packaged test restores a sleeping listener with a
loop boundary queued behind it, then compares the final checkpoint.
Device availability and asynchronous device-error events remain open.
[MIDP PlayerListener](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/media/PlayerListener.html)

`HeadlessSession::playing_audio` exposes active PCM voices and their
current frame offsets. The host can render a bounded chunk through
`write_interleaved`, which applies gain and loop count. The host owns its
device and any queued output. After restore, it discards its old queued
audio and reacquires PCM from the new timeline.

An original MIDP 2.1 fixture recovers first from a suspended stream read
and then from playback during its second pass, in a different process.
The test verifies sample values, output gain, the offset and identical final
checkpoint bytes. [MIDP Player contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/media/Player.html),
[MIDP Manager contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/media/Manager.html),
[IBM and Microsoft RIFF/WAVE format](https://www.mmsp.ece.mcgill.ca/Documents/AudioFormats/WAVE/Docs/riffmci.pdf)

## 10. Host requests and effect policy

The local W15 [host contract](wp04-host-feasibility-contract.md) and
[evidence](wp04-host-evidence.md) cover only synthetic echo and unsupported-active
policies with v2 recovery. They do not establish production host services or
the full runtime lifecycle described below.

Conceptual lifecycle: guest issues a request; its thread either obtains a
synchronous result or blocks with an explicit logical continuation; the host
returns a completion event; the VM accepts it at a defined scheduling point.
Request identity, operation type, necessary arguments and continuation must be
represented without host pointers. Guest exceptions and host failures remain
distinguishable. Host code must not re-enter and mutate the VM arbitrarily.

Use a session/timeline epoch plus request identity (or an equivalent proven
mechanism) to prevent old callbacks from being accepted after restore, rewind
or stop. An epoch must not be restored in a way that admits callbacks from the
discarded timeline. Within an active timeline, a completion can be consumed at
most once. This is a local delivery property, **not** an exactly-once guarantee
for an external server transaction.

Each resource/operation declares its recovery policy before support is claimed:

| Policy | Example / obligation |
| --- | --- |
| VM/runtime-owned | Include logical state, such as a pending timer or managed storage version |
| Reconstructable | Recreate a renderer resource from retained data; validate identities and report failure |
| Recorded result | Replay previously captured input/I/O completion without repeating the original effect |
| Unsupported while active | Reject checkpoint with a specific reason for an unrecoverable operation/resource |

For each supported policy, define disposal, cancellation, late completion and
failure behavior. Operation arguments are not sufficient evidence that a
request may safely be reissued. Network sends, purchases or external file
writes are not undone by rewinding local memory. Checkpoint refusal must be
reported; do not silently omit a resource or hang indefinitely waiting for it.

The experimental MIDP HTTP GET bridge uses a synchronous host adapter. A
checkpoint cannot be taken from inside the adapter call. Once it returns, the
status, bounded response body, and stream cursor are guest-owned checkpoint
state; restoring a checkpoint with that committed response does not send again.
Restoring an earlier checkpoint after a process failure between the external
request and the next checkpoint can repeat the GET. This is at-least-once
delivery across that failure window, not an exactly-once server transaction.

## 11. Time, replay and persistent storage

The initial deterministic envelope is a fixed semantics/build version, guest
and runtime content identities, device/API profile, configuration, initial
state and ordered input/completion stream. Define any host-dependent numeric,
rendering or decoder behavior outside that envelope explicitly. Portable
snapshot bytes alone do not establish cross-platform deterministic execution.

Execution budget, guest-observed time and display pacing are distinct concepts.
Define how timers advance and simultaneous events are ordered, including when
all guest threads are blocked. Real-time operation may sample the host through
this boundary; replay consumes recorded virtual-time/event decisions. Do not
let interpreter/JIT speed silently define guest elapsed time. A budgeted
scheduler still needs CLDC priority, monitor and memory-visibility semantics;
deterministic scheduling alone is not proof of conformance.

The headless session timer and input clock advances by an explicit
host-supplied nanosecond delta. Its horizon is `i64::MAX` nanoseconds. The host can enqueue
up to 128 raw key transitions at the current time or later. Polling removes
one due transition in timestamp order, preserving enqueue order for ties.
Already-due input stays queued until the host consumes it. Manual steps and
budgeted runs leave the clock and input queue alone. This explicit
boundary supports recorded input and host-side replay. The host can inspect a
due input and dispatch it to a completed prepared root. Dispatch consumes the
input only after the scheduler accepts the activation. The activated root
runs on the existing heap and static store. The host can also select a
prepared public or protected instance callback on a completed object from
that heap.
For key input, the host supplies press and release method names and the
dispatcher supplies the signed key code as the callback's integer argument.
Guest LCDUI registration remains separate.

Typed host callback activation distinguishes `()V`, `(I)V` and `(Z)V`
overloads. A boolean argument becomes integer 0 or 1 in the guest frame.
The existing no-argument and integer activation APIs retain their descriptor
selection.

`HeadlessSession::pause` stops execution, timer and input clock advances,
input delivery, callback activation, and host response delivery. The embedding calls it
between `step`, `run`, or `drive` invocations. Input can still be queued.
This execution control is independent of the MIDlet `pauseApp()` lifecycle
hook. Pausing must preserve the current instruction and pending guest work;
resuming continues them without charging the time spent paused.
The host resumes explicitly and retries any blocked response. `drive`
accepts elapsed nanoseconds and a baseline instruction
budget supplied by the embedding. It scales both by the configured 1–1600%
rate and retains each fractional remainder. It respects the 65,536-step
execution cap. A paused drive leaves the timer and input clock unchanged
and runs no instructions. Pause and speed are host controls. Restore keeps
those controls and resets their fractional pacing credit.
The host inspects the timeline through `timeline()` and uses session
methods to advance time, queue input, or take one due event.

CLDC `System.currentTimeMillis()` reads a separate signed Unix millisecond
clock. Sessions that prepare this call take an initial host wall-clock sample.
The embedding can replace it through `set_wall_clock_millis`. Each `drive`
advances this clock by the supplied unscaled elapsed time, including while
paused. `advance_time` advances both clocks when running. Manual `step` and
`run` reuse the latest sample. Embeddings can explicitly supply wall-clock
adjustments and elapsed time outside drive calls.

Session checkpoint version 7 stores the wall clock and its fractional
millisecond with the timer and input clock. Restore loads the saved sample
without adding elapsed time between processes. Older formats remain readable
for programs that do not require the wall clock. Clock-limit errors preserve
both clocks and pacing credit.
[CLDC 1.1 System](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html#currentTimeMillis())

Rewind first uses measured full checkpoints and, if selected, recorded events.
Incremental snapshots/copy-on-write are deferred; admitting them requires a
complete mutation-tracking contract for all affected state. Restore the nearest
usable checkpoint and replay to the target without duplicating external side
effects. New input after rewind creates a new timeline; discard incompatible
future events and reject old completions. Bound history and explain eviction.

RMS persistence must survive ordinary application restart, while rewind must
keep guest memory and managed storage mutually consistent.

### Session records and host persistence

The session backend now has named, case-sensitive stores with byte records,
including empty stores, a per-store next-ID high-water mark and version. Its
guest-oriented operations cover store create/list/delete and record add/get/
set/delete. Limits are 256 stores and 256 total records per session, 256 KiB
of payloads total, and 64 KiB per record. The host backend accepts store names
of 1–32 Unicode scalar values; that bound is not a verified mapping of Java
UTF-16 name semantics. Explicit RMS stores appear in the backend store list.
Legacy low-level `put`/`remove` namespaces stay hidden until promoted by
`create_store` or a guest-oriented record operation, and removing the last
probe record still removes its implicit namespace. Those low-level calls do
not implement guest `RecordStore` commit or version behavior.

The session record section accepts the original flat record-only encoding and
a marked encoding that preserves empty stores, next IDs and versions. An old
record-only section migrates deterministically: each nonempty store starts at
version 1 and its next ID is one greater than the greatest surviving ID. The
old format had no empty-store or deleted-ID history, so an ID deleted above
all surviving records may be reused after that migration. If the metadata is
fully expressible by the old format, the encoder continues to emit those same
record-only bytes. New state uses the marked section. Both session checkpoints
and host record files validate the complete record section before publishing
the candidate state.

The guest `RecordStore` binding covers same-package open, close, store
deletion, record count, and record add, size lookup, copy-read, set and delete.
The caller-buffer read checks the destination range before writing and returns
the number of bytes copied.
Repeated opens return the same object until the last close. A live open
object keeps its reference count and store name in the core checkpoint.
Session restore validates the name against its accompanying record collection.
Open stores retain their VM identities through collection. Closed references
remain closed when a store is reopened.

MIDP 2.0's [RecordStore API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordStore.html)
requires `addRecord` to write persistent storage before returning. A host
can attach an exclusive `RecordSlot` to the session. Guest mutations stage
a bounded candidate, publish it through the slot, then replace the session
collection before the guest call returns. A commit failure preserves the
previous collection. Sessions without an attached slot keep their changes
in memory for isolated execution and recovery tests.

The local runtime also supports `enumerateRecords(filter, comparator, false)`.
It captures a bounded index of record IDs. Guest filter and comparator
callbacks receive copies of the captured data. A checkpoint preserves the
cursor and in-progress callbacks. Rebuilding takes a new capture, and calls
that return record contents read the current store by ID.
[MIDP 2.0 RecordEnumeration](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordEnumeration.html)

Live enumeration updates, record listeners, cross-suite access, suite
upgrades, timestamps and other RMS overloads remain open.
The implementation-use conditions on the [JSR 118 final release](https://jcp.org/aboutJava/communityprocess/final/jsr118/)
remain a separate rights gate; this partial subset and its tests do not
establish that the grant applies.

The host provides an existing private directory and holds one `RecordSlot`
lease from startup load through the last save. The lease locks
`.records.lock` for cooperating callers. A second opener receives `Busy`.
The host owns the directory and lease. Shared stores and access by unrelated
writers are outside this policy.
[Rust file locking](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock)

Explicit load replaces the session's records after validation. A missing
file leaves the current collection intact. Save rejects invalid or
foreign-package committed data. It writes `.records.pending`, syncs the
file and replaces `records.bin` by renaming within the directory. Rename is
the commit point. Startup reads only `records.bin`; a later save clears
any staged file left by an interrupted process. The contract covers
ordinary process restart on a local filesystem supporting file locking and
same-directory replacement. Power-loss durability remains unverified.
[Rust file synchronization](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all)
[Rust rename](https://doc.rust-lang.org/std/fs/fn.rename.html)

The record file stores eight-byte magic `J2MREC\0\0`, big-endian u16
version 1, the exact JAR's 32-byte SHA-256, the session record section, and
a final big-endian u32 CRC-32. Its size bound follows the bounded section
codec. Loading it preserves scheduler and raster state. A session with an
attached slot rejects a checkpoint whose records differ from that slot's
current committed collection. The host owns the storage directory and
decides when to attach the slot. The checkpoint carries guest record data
and open identities, while the file lease stays with the host.

## 12. Inspection and future execution engines

G2 introduces bounded stepping and read-only inspection of class/method/bytecode
location, frames, locals, operand stacks and heap identities. Inspection occurs
at a consistent stop point. Add breakpoint/exception stops for the supported
subset, and thread/block/monitor inspection as G4 introduces concurrency.
Source-line/name views depend on available debug metadata; obfuscated or
stripped JARs retain bytecode-level support. A debugger write is a deliberate
state mutation and timeline event, not an invisible inspection side effect.

Future JIT admission must identify live references for GC, preserve exception
and monitor behavior, honor scheduling/stop boundaries, and materialize
logical state at supported safepoints. Machine code is a disposable cache;
restore may resume in the interpreter. Compare optimized behavior with both
the applicable normative tests and interpreter results; agreement between two
wrong implementations is insufficient. Backend/IR design and any unsafe/FFI
boundary require a later focused decision under the existing safety policy.

## 13. Compatibility and format evolution

Record profile/API selections and evidenced compatibility quirks in snapshot
and replay identity. Keep quirks at the owning runtime/profile boundary; do not
add title-specific interpreter branches without a reviewed semantic reason.
API availability, snapshot support and replay support are separate capabilities.

Initially reject mismatched build/semantics, code or profile identities. Version
the explicit wire schema; never dump Rust layout. Snapshot migration and stable
embedding ABI are later commitments, with a tested supported-version matrix.
Integrity checks detect corruption but do not make untrusted snapshots safe:
all bounds, references and allocation budgets still require validation.

## 14. Profile-aware contexts and recovery scope

The [profile study](profile-evolution.md) records source findings, gaps and
experiments; [ADR-0005](adr/0005-legacy-midp-first-with-profile-aware-contexts.md)
records the direction. The following are proposed project contracts, not a
claim of complete MIDP 3 conformance.

- Distinguish suite identity, MIDlet instance, execution context, guest thread
  and host process. A context owns mutable loaded-class state, initialization,
  statics, heap and execution state. The runtime maps MIDlets to contexts under
  its selected specification contract. Do not hard-code either shared-suite
  or per-MIDlet isolation for all versions. Immutable code may be reused only
  if context-local Java identity, statics and initialization remain correct.
- Core instances must not depend on a process-global active game/class table.
  Object/class/thread references carry or structurally enforce their ownership
  boundary. This need not mean adding a runtime context ID to every value or
  creating a general abstraction framework. Physical heap/process layout is
  still an implementation choice.
- Keep declared JAD requirements separate from selected runtime semantics,
  actual capability availability and evidenced vendor quirks. Validate their
  relationship at admission; persist the selected contract and code identities.
  Exposing a newer class must not silently replace legacy lifecycle or error
  behavior. Legacy-on-MIDP-3 compatibility is a separate claim requiring its
  own final normative mapping and evidence.
- Decode/verify independently of symbolic resolution and initialization.
  Optimization must not move observable failures earlier than the selected
  contract allows. In particular, settle profile-study N01 before deciding how
  missing optional classes affect loading and a guarded use. Invalid structural
  input is still rejected; this is not a permission to skip verification.
- AMS lifecycle, display foreground, thread blocking and VM stop/checkpoint
  are independent states. VM control pause does not fabricate a MIDlet callback.
  Lifecycle hooks and exceptional transitions follow the selected profile.
- Host operations retain caller ownership and timeline identity through async
  completion. Authorization applies before an external effect and must be
  reconciled with current host policy on restore; a snapshot must not silently
  grant permissions the host no longer allows. Exact profile-specific security
  checks remain required before the relevant APIs are admitted.
- A recovery unit includes all supported coupled logical state: relevant
  contexts, messages/completions, storage versions and resources. Initially
  support isolated sessions. Before shared effects are enabled, prove a coherent
  grouped/replay boundary or refuse recovery for that coupling. Do not repair
  one session by silently rolling back another live session's data.

Before G6C, close applicable legacy behavior gaps and demonstrate the declared
scope. Before a later MIDP 3 implementation increment, close its final
concurrency, compatibility, binding and security questions. Preserve the
legacy regression corpus while extending the same core and repository.
