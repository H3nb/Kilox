# WP03 bounded checkpoint-feasibility contract

> **Format history:** This document records W14's version 1 core-state format
> and evidence. W15 introduced version 2 for one pending synthetic host request;
> W18 advanced the core and scheduler formats to version 4 for category-2 long
> values. W19 advanced both active formats to version 5 for the fixed guest
> exception hierarchy and exception graph metadata. W20 advanced the current
> core and scheduler formats to version 6 for `IllegalMonitorStateException`
> metadata and explicit monitor state. W21 advances both formats to version 7
> for closed class-bundle identity and dynamic object classes. Versions 1–6
> are rejected without migration. Current wire details and host lifecycle are owned by the
> [WP04 contract](wp04-host-feasibility-contract.md).

**Status:** local bounded implementation and feasibility evidence. W21
extends the versioned codec and staged restore to the closed class-bundle
execution subset. It does not claim accepted G3 completion, runtime acceptance,
or specification-use clearance. The bundle uses one prepared environment and
`IntMachine`; it does not add general class loading or new host APIs. Fixture
compiler and class provenance remain in the
[fixture manifest](../tests/fixtures/manifest.json), and executable limits are
owned by the [WP02 contract](wp02-execution-contract.md).

W18 introduced version 4 with one signed 64-bit long value tag and the
two-slot/two-word validation rules owned by WP02. W19 set both active
checkpoint/runtime-semantics versions to 5, extending object records with the
fixed exception class tags and validated trace metadata. W20 set the active
core and scheduler versions to 6; the scheduler payload also carries bounded
monitor ownership and blocked-entry state. W21 sets both formats to version 7
for the canonical class bundle, ordered `(class, name, descriptor)` launch
roots, dynamic class IDs, and immutable instance-frame receivers. The long
value and monitor fields retain their meaning. Versions 1–6 are rejected
without migration. WP04 owns the current wire layout and pending-host behavior.

The optional expanded MIDlet heap profile uses scheduler runtime token 51 and
allows at most 256 simultaneous object records. A byte array can use the 4 MiB
aggregate array budget. Default sessions retain the existing 64-record heap
and 1,048,576-element array limit. Runtime token 51 identifies these expanded
limits. Its decoder bounds heap records, monitor slots, UI references and
array payloads to that profile, and preserves the Canvas viewport when used.
Restore derives the expected token from the target runtime, so images cannot
cross between the default and expanded profiles. Existing default-profile
images remain readable without migration.

The opt-in large MIDlet heap profile uses scheduler runtime token 53 and allows
at most 4,096 object records. It retains the expanded 4 MiB array budget and
caps aggregate user-class instance fields at 262,144 slots. Restore applies
that field-slot bound before allocating decoded fields, alongside the existing
object, monitor, UI-reference, array-payload, and image-size bounds. Token 53
keeps large-profile images distinct from both default and expanded images;
resource-stream and Canvas-viewport checkpoint payloads remain composable.

Core heap checkpoints use runtime token 36 for Sprite collision state alone
and token 37 when RMS enumeration state is present. A combined RMS and Sprite
image uses token 37 while retaining both feature-specific object payloads;
other non-RMS core tokens remain unchanged.

The RMS enumeration scheduler payload uses token 60 for the default non-MIDlet
session and tokens 67, 68, and 69 for default, expanded, and large MIDlet
profiles. Restore derives the expected token from the prepared program and
heap profile, so RMS enumeration checkpoints retain the same exact-profile
boundary as other scheduler features. When RMS enumeration shares an image
with Sprite collision or HTTP state, these RMS tokens identify the combined
feature set and the prepared program selects the additional payload fields;
all existing non-RMS Sprite, HTTP, and heap-profile tokens remain unchanged.

The container and checkpoint protocol below are project policy; the JVMS does
not define this format. The fixture is a useful core-state case because its
current execution has several suspended guest callers, aliased guest objects,
mutable instance fields, and per-machine statics, without an external resource
or thread to reconcile.

## Version 1 eligibility and fixture oracle

Version 1 is structurally eligible for a `Running` machine prepared by the
existing bounded one-guest-class reference path, at an instruction boundary,
when every active frame is a static method owned by that guest class and all
serialized values and records are in the supported subset below. Eligibility
depends on the prepared program and current logical state, not a method name,
PC, object ID, or expected field value from one test. V1 carries no
fixture-specific checkpoint tag. Checkpoint creation and restore additionally
require the identity-bound bytes preparation path described below; a machine
prepared through the legacy parsed-model API remains executable but is not
checkpoint-eligible.

The test harness chooses a nontrivial safe point in the original
`GuestStateGraph` fixture: before
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` at PC 0, step
`aload_0` at PC 0, then capture before PC 1. This is an evidence point for the
cross-process test, not a codec eligibility rule. Only the harness asserts
the following expected state; creation and restore must not hard-code these
method names, PCs, IDs, or values:

| State | Harness expectation |
| --- | --- |
| Outcome | `Running` |
| Frames, bottom to top | `evaluate()I` at PC 86; `link(LGuestStateGraph;LGuestStateGraph;)I` at PC 20; `inspect(LGuestStateGraph;LGuestStateGraph;)I` at PC 72; `finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` at PC 1 |
| Child invocation PCs | Root has none; `link` was called at `evaluate` PC 83, `inspect` at `link` PC 17, and `finish` at `inspect` PC 69 |
| Operand stacks | The three suspended callers have empty stacks after consuming their call arguments; `finish` has one value: parent object reference ID 1, left by `aload_0` |
| Locals | `evaluate`: IDs 1 and 2; `link`: IDs 1 and 2; `inspect`: IDs 1, 2, and 2; `finish`: IDs 1, 2, and 2 |
| Static fields | `root` is ID 1; `constructorCalls` is integer 2 |
| Heap | Exactly two completed guest objects, IDs 1 and 2. ID 1 has `next = ID 2`, `payload = 10`; ID 2 has `next = null`, `payload = 15` |

At this fixture stop, caller PCs are continuations after their `invokestatic`
calls; each caller has consumed its arguments and awaits the child's `int`
result. The fixture's three caller stacks are empty because each call consumes
the entire stack. On return the interpreter pushes the result before
executing the continuation. These PCs and values are fixture evidence, not
Java or ECJ requirements.

Generic v1 state rules are:

- The outcome is `Running` with at least one frame. Every frame is an active
  non-constructor static guest method. The bottom/root frame is the prepared
  entry and has no call site; every child frame has one.
- Each frame PC identifies a valid next instruction and has the prepared
  method's exact
  local-slot count and a verifier-compatible operand-stack height and types.
  Child call-site PC must identify a static guest
  call to that child method. The caller PC must be the instruction after that
  call, and its saved stack must equal the call's runtime state after its
  arguments are consumed and before the return value is pushed, with types
  consistent with the prepared call instruction. This permits
  any valid remaining caller-stack values; it does not require the fixture's
  empty caller stacks.
- Static and field slots and operand stacks contain only values supported by
  their prepared types: `int`, `null`, or a reference to a complete object of
  the prepared guest class. Locals preserve their actual runtime slot values.
  Where the verifier marks a local unusable, its runtime slot may be empty or
  may retain a stale initialized value; preserve either form rather than
  replacing it with an unassigned value. An unusable local may contain only
  `int`, `null`, or a reference to a complete guest object. For a verifier-usable
  local, require a present value of the expected type. Reject uninitialized
  runtime values everywhere, and never allow an unassigned value on the
  operand stack. Every object ID is unique and every reference resolves to a
  saved complete guest object. With no deletion or
  GC, IDs are dense from 1 through the object count and are preserved exactly.
  The allocator uses `object_count + 1` for the next ID, so this dense set
  determines the same next-ID state after restore.
- The heap contains only complete records of that prepared guest class, with
  its prepared instance-field layout and supported field values. Counts and
  lengths stay within the explicit v1 bounds.

V1 rejects active constructor frames, constructor metadata, `uninitializedThis`,
allocation-site values, incomplete objects, `Object` or `Throwable` heap
records, Throwable traces, non-running outcomes, and terminal host-policy
failures (`CallDepthExceeded`, `ObjectLimitExceeded`,
`NullFieldAccessUnsupported`, `NullThrowUnsupported`, or
`InvalidConstructorState`). `Returned` and uncaught-Throwable outcomes are
also rejected. W19's version-5 codec adds the fixed exception hierarchy and
validated exception graph records; W20's version-6 codec additionally records
explicit scheduler monitors. Those records are outside this historical
v1 subset. Class initialization remains W13's completed precondition;
class-init state, scheduler, virtual time, host requests, and external
resources are not represented. Handler/exception state or any record/value
outside the listed subset is unsupported.

Constructor receiver/super-initialized metadata is not encoded. Constructor
frames are ineligible and saved objects must be complete, so the corresponding
frame metadata must be absent for every saved frame. V1 refuses in-progress
construction rather than infer constructor state from mutable local 0.

## Identity and byte format

Use a small, explicit, big-endian schema implemented with the standard library.
Do not serialize Rust struct memory, `Debug` output, `usize`, raw addresses, or
`DefaultHasher` output. Fixed integer widths, explicit tags, checked lengths,
and exact end-of-input handling make the bytes independent of Rust layout and
host endianness.

The checkpoint-bound `prepare_reference_program_from_bytes` path accepts raw
class-file bytes plus the selected entry name and descriptor, parses those
bytes itself, prepares the resulting model in the same call, and retains the
exact input and binding tuple in immutable `IntProgram` state. The path does
not accept a caller-supplied mutable `ClassFile` model.
Inputs larger than the 512 KiB identity cap are rejected by this path before
parsing or copying. The existing parsed-model preparation API remains
executable, but its result is snapshot-unbound and checkpoint creation/restore
must reject it. This avoids attaching stale input bytes to a model that may
have been changed since parse. Restore compares the carried bytes byte-for-byte
with the target's prepared program and never reparses or executes bytes from
the image. It deliberately rejects recompiled but semantically similar
classes. Raw class bytes alone do not identify a prepared program: the binding
tuple is runtime-semantics version, preparation-mode tag (WP02 bounded
reference preparation), exact entry name, exact entry descriptor, and exact
class-file bytes. This prevents a checkpoint prepared for another entry in
the same class from binding to the target. Supplying a parsed model together
with purported source bytes is rejected because mutation could make them
disagree. A canonical prepared-definition identity is another sound option,
but it requires a stable encoding of every prepared detail that affects
execution. This increment uses the smaller, direct path from the exact bytes
through parsing and preparation. The runtime-semantics version must
change when preparation/linkage rules, method or slot mapping, interpreter
behavior, or VM-authored bootstrap behavior changes. It is an explicit
project compatibility token, not a hash of the executable or proof of
bit-identical builds. No cross-version migration is supported.

Exact class bytes are selected over a short SHA-256 identity because the
fixture is only 903 bytes. A digest would require a stable hash implementation
or reviewed dependency and would not remove state validation. Unknown class
attributes are included in this exact identity even though W13 ignores their
execution semantics; v1 does not migrate between different binaries. Restore
does not trust an identity merely because it appears in the image: it compares
the complete binding tuple with the target's already prepared program.

Version 1 uses this fixed envelope:

| Field | Encoding |
| --- | --- |
| Magic | 8 bytes: `J2MECP\0\0` |
| Format version | `u16` big-endian; exactly 1 |
| Runtime-semantics version | `u16` big-endian; exactly 1 for this experiment |
| Payload length | `u32` big-endian; exact number of following payload bytes |
| Checksum | `u32` big-endian CRC-32/ISO-HDLC over the first 16 header bytes followed by the payload; the checksum field itself is omitted |
| Payload | Preparation mode and entry identity, class-file length and bytes, `Running` outcome tag, statics, heap records, and frames |

Payload records appear in this order: `preparation_mode:u8` (1 = bounded
WP02 reference preparation), `entry_name_len:u16`, exact entry-name bytes,
`entry_descriptor_len:u16`, exact entry-descriptor bytes, `class_file_len:u32`,
exact class-file bytes, `outcome_tag:u8` (0 = `Running`), `static_count:u16`,
static values, `object_count:u16`, object records, and `frame_count:u16`,
frame records.
Mode 1 selects an ordinary static entry with descriptor `()I`; other modes
are unsupported. The class-file byte length is at most 512 KiB, and the entry
identity lengths are checked against the prepared target before use.
Counts and lengths are big-endian. A value is one tag plus its data: tag 1 is
an `i32` in big-endian two's-complement form; tag 2 is `null`; tag 3 is a
Guest object ID as `u16`.
Tag 0 means the runtime local slot is empty and is valid only in local arrays;
it is not itself a verifier fact. A local whose verifier fact is unusable may
instead retain an initialized value, which is encoded with its ordinary value
tag. There is no uninitialized-object tag in v1.

Each object record appears in increasing ID order and is `id:u16`,
`class_tag:u8` (1 = Guest),
`construction_complete:u8` (1 only), `field_count:u16`, then typed fields in
the prepared program's instance-slot order. Statics are typed values in
static-slot order. Each frame is `method_id:u16`, `next_pc:u16`,
`call_site_present:u8` (0 or 1), optional `call_site_pc:u16`,
`local_count:u16`, local values, `stack_count:u16`, then operand values. The
root frame has no call site; all other frames have one. The prepared program's
method table and slot order are fixed by the preparation mode, entry tuple,
exact class bytes, and semantics version. Frame PCs and call-site PCs are byte
offsets, not instruction indexes; restore maps them to instruction boundaries
in the target program.

The total image is capped at 1 MiB. Existing W13 bounds still apply: at most
64 objects, frames, guest methods, fields, locals, and operand slots, and no
more than 32 exception handlers per method. The fixture checkpoint happens
to have four frames and two object records; these are not format or codec
eligibility limits. Counts must be checked before allocation;
all additions, offsets, and conversions are checked; unknown tags, invalid
enum values, truncation, overflow, and trailing bytes are rejected. There
is no compression, optional extension area, or schema guessing.

CRC-32 detects accidental corruption; it is not authentication, a signature,
or protection against an attacker who can modify the image and recompute the
checksum. Snapshot bytes remain untrusted. Structural checks, exact program
identity, graph/type validation, and strict resource limits—not the checksum—
protect restore. No new dependency, key management, encryption, or
confidentiality claim is part of W14.

## Restore validation and atomic commit

Restore applies to an already-running target prepared from the same immutable
program. It does not load or replace code. The target must have a `Running`
outcome; a terminal or incompatible target is rejected without mutation.
Decode into bounded temporary state and complete every check before writing
any target field. This two-phase approach is chosen over in-place decoding so
a malformed record or failed allocation cannot leave a partially replaced
machine:

1. Check the fixed header, supported versions, exact declared length, 1 MiB
   bound, CRC, and end of input. Validate entry-name, entry-descriptor, and
   class-file identity lengths before allocating or copying them.
2. Compare runtime-semantics version, preparation mode, exact entry name and
   descriptor, and exact class-file bytes with the target's prepared program.
   Reject an unbound parsed-model target or any mismatch before interpreting
   VM values.
3. Require the `Running` outcome. Validate each frame's prepared method,
   next-instruction PC, exact local-slot count, and verifier-compatible local
   values and operand-stack height/types. Reject constructor frames. The root
   has no call site. For every child,
   validate its actual call-site PC, target method and descriptor, caller
   continuation, and the caller's suspended stack with call arguments
   consumed and return value not yet pushed. Check local values against the
   current verifier facts at each saved PC: a usable fact requires a present
   value of its type; an unusable fact permits an empty slot or a stale
   initialized supported value. Do not normalize stale values or infer
   historical arguments from mutable callee locals. Counts and frame depth
   may vary within the existing limits.
4. Require the prepared static layout and, for each heap record, the prepared
   guest class and its complete instance-field layout. Object count and IDs
   may vary within bounds; IDs must be contiguous from 1 and records appear
   in increasing ID order. Every record must be complete, and
   every reference typed for and resolving to a saved guest object. Validate
   actual values against prepared types and graph consistency, not fixture
   constants. Preserve logical IDs exactly; no host pointer or remapping is
   allowed.
5. Build the complete candidate state using fallible bounded allocations. Only
   after success, replace the target's frames, object table, static slots and
   outcome while retaining its immutable program. The commit has no further
   parsing, allocation, host effect, or guest execution.

Failures are reported distinctly as malformed/unsupported format, size or
resource limit, checksum mismatch, runtime/program mismatch, inconsistent
frame/PC/call chain, mistyped or dangling object reference, unsupported state,
or non-running target. Any failure leaves the target's complete logical state
unchanged. A test must compare the target before and after each representative
failure and then prove it can still continue to its expected result. Include
both a truncated or checksum-damaged image and a correctly checksummed but
semantically invalid image (for example, an out-of-range frame PC or dangling
object ID). Also reject a different raw class, runtime-semantics version,
preparation mode or entry selection, and a snapshot-unbound parsed-model
target. In particular, exercise two static `()I` entries from the same class
so byte equality alone cannot make their prepared identities collide. This
demonstrates that the checksum is not the validator.

## Independent-process proof

The supervisor test process must not create or retain the VM used for either
side of the comparison. It launches producer A, waits for its successful OS
process exit, and only then launches restorer B. Do not infer process
separation from unequal PIDs, which the OS may reuse. Process A prepares the
original fixture using `prepare_reference_program_from_bytes`, steps to
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` PC 1, writes the
image, then continues to completion while recording every post-checkpoint
step and final observations; A exits. Fresh process B independently prepares
the fixture through that same bytes-based preparation path, creates a new
target machine, restores the file, and continues to completion while recording
the same step data and observations, then exits.
The supervisor compares the records only after each child finishes. It waits
for A's successful process exit before launching B; it does not keep either
machine in the supervisor.

The unchanged image and matching A/B trace prove continuation equivalence,
but a deterministic rerun from the entry point could also reproduce that
result while ignoring the serialized state. Add a distinct data-use witness:
the supervisor makes a copy of A's image, changes the child object's `payload`
from 15 to 14 in the saved Guest record, recomputes the CRC, and starts a
fresh process C using `prepare_reference_program_from_bytes`. C restores that
type-valid image and continues. The guest must return 15 at the
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` payload check,
and the observed child payload must remain 14. This is a valid alternate
state, not a corruption case, and demonstrates that restoration consumes the
serialized heap value.

The continuation trace is structured from explicit method signature, pre-step
PC, frame depth, step outcome, and the next frame/PC; it must not use
`Debug`-formatted Rust values as a protocol. Compare the entire continuation
trace and final `0` result, plus `root`, `constructorCalls`, both field records,
object count, and alias IDs. The first restored instruction (`getstatic root`
at PC 1) leaves the saved parent reference on the stack; the following
`if_acmpeq` compares and consumes it with the loaded root. A same-process
clone, serialization round-trip alone, or host-JVM result is not G3 evidence.

This is a single-thread, one-fixture core-state feasibility result. It does not
prove arbitrary-state checkpoints, class loading/initialization, constructors
in progress, Throwable restoration, GC, arrays, threads, monitors, host
requests, MIDP APIs, game saves, rewind, cross-platform runtime compatibility,
CLDC/G2 acceptance, G3 completion, or specification implementation rights.
JVMS Second Edition §3.6 supplies the guest frame model and §4.5 the field
state being preserved; the `finish`/call PCs and graph are fixture evidence.
The encoding, checksum, size limits, restore transaction, and process harness
are project policy. G3 acceptance still requires the independent process,
continuation-trace, final-value, and failure-atomicity evidence in the
[validation plan](validation-plan.md#required-invariants-for-g3).

## Local implementation evidence

`IntProgram::prepare_reference_program_from_bytes` parses and retains the
bounded original class bytes and selected entry tuple. The legacy mutable-model
preparation path remains executable but has no checkpoint identity.
`IntMachine::checkpoint` emits this schema; `restore_checkpoint` checks a
fresh running target, decodes into bounded candidate vectors, validates the
program binding, graph, types, active PCs and call chain, and only then replaces
the four logical state components. The codec implements CRC-32/ISO-HDLC
locally without a new crate dependency. Reviewed observations and measurement
limits are recorded in the [checkpoint evidence](wp03-checkpoint-evidence.md).

The committed original `CheckpointState` fixture protects structural cases
beyond the graph example: it suspends a caller with a stack prefix, retains a
stale initialized value in a verifier-unusable local, and changes a consumed
callee argument in its local array. Its second `()I` entry checks that raw class
equality alone does not bind different preparations. Provenance is recorded in
the fixture manifest and README.

`tests/checkpoint_tests.rs` launches producer A, waits for A's successful OS
exit, then starts fresh restorer B; the supervisor owns no machine. It compares
the explicit continuation trace and final guest observations. A fresh process
C restores a CRC-recomputed image with the child payload changed from 15 to 14;
the guest returns 15 and the observed payload remains 14. Separate restore
cases cover truncation, checksum, header/runtime/mode, exact class and entry
identity, invalid PC, dangling object reference, an unbound target, terminal
target, and preservation/continued execution after failure. These are local
tests of the declared experiment, not a public compatibility result.
