# WP03 bounded checkpoint-feasibility contract

**Status:** local design contract only. No codec, restore path, cross-process
test, G3 pass, runtime acceptance, or specification-use clearance is claimed.
This increment reuses the admitted W13 `GuestStateGraph` program and
`IntMachine`; it does not broaden class loading, execution, or host APIs. The
fixture's compiler and class provenance remain in the
[fixture manifest](../tests/fixtures/manifest.json), and its executable
boundary remains in the [WP02 contract](wp02-execution-contract.md).

The container and checkpoint protocol below are project policy; the JVMS does
not define this format. The fixture is a useful core-state case because its
current execution has several suspended guest callers, aliased guest objects,
mutable instance fields, and per-machine statics, without an external resource
or thread to reconcile.

## Version 1 checkpoint boundary

Version 1 accepts one running state of the exact prepared `GuestStateGraph`
program. Starting from W13's existing stop before `finish(...)I` at PC 0, step
the `aload_0` at PC 0, then capture before the next instruction at PC 1. This
leaves a nonempty operand stack as well as the nested call chain. The selected
safe point is an experiment-specific boundary, not a general debugger or
arbitrary-instruction snapshot promise.

The expected state at that boundary is:

| State | Required value |
| --- | --- |
| Outcome | `Running` |
| Frames, bottom to top | `evaluate()I` at PC 86; `link(LGuestStateGraph;LGuestStateGraph;)I` at PC 20; `inspect(LGuestStateGraph;LGuestStateGraph;)I` at PC 72; `finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` at PC 1 |
| Child invocation PCs | Root has none; `link` was called at `evaluate` PC 83, `inspect` at `link` PC 17, and `finish` at `inspect` PC 69 |
| Operand stacks | The three suspended callers have empty stacks after consuming their call arguments; `finish` has one value: parent object reference ID 1, left by `aload_0` |
| Locals | `evaluate`: IDs 1 and 2; `link`: IDs 1 and 2; `inspect`: IDs 1, 2, and 2; `finish`: IDs 1, 2, and 2 |
| Static fields | `root` is ID 1; `constructorCalls` is integer 2 |
| Heap | Exactly two completed guest objects, IDs 1 and 2. ID 1 has `next = ID 2`, `payload = 10`; ID 2 has `next = null`, `payload = 15` |

The saved caller PCs are the continuations after their `invokestatic` calls.
Each caller has consumed its arguments and is waiting for the child's `int`
result; the result is not yet on the caller's operand stack. Here those caller
stacks are empty because each call consumes the caller's entire stack. On
return, the existing interpreter pushes the result before executing the
continuation. The image must preserve each child's invocation PC as well as
the caller's next PC, and validate that the call target, descriptor, consumed
arguments, empty caller stack, and continuation belong together. These PCs
are evidence from the original version 48.0 fixture, not values mandated by
Java or by ECJ.

Snapshot creation rejects any other state. In particular, v1 rejects an
active constructor, `uninitializedThis`, allocation-site values, incomplete
objects, `Object` or `Throwable` heap records, Throwable traces, class
initialization in progress, handler dispatch, non-`Running` outcomes, and all
terminal host-policy failures (`CallDepthExceeded`, `ObjectLimitExceeded`,
`NullFieldAccessUnsupported`, `NullThrowUnsupported`, or
`InvalidConstructorState`). `Returned` and uncaught-Throwable outcomes are
also rejected. The bootstrapped Object constructor has returned before this
checkpoint, and the guest class retains W13's already-initialized precondition.
No class-initialization state, scheduler, virtual time, host request, or
external resource is represented.

This boundary intentionally leaves constructor-frame metadata out of the
image. No active frame is a constructor and every saved object is complete, so
`constructor_receiver` and `constructor_super_initialized` must be absent or
false as determined by the prepared method. A later checkpoint inside
construction needs a separate contract for those facts and for exceptional
constructor completion; v1 must refuse it rather than infer from mutable local
0.

## Identity and byte format

Use a small, explicit, big-endian schema implemented with the standard library.
Do not serialize Rust struct memory, `Debug` output, `usize`, raw addresses, or
`DefaultHasher` output. Fixed integer widths, explicit tags, checked lengths,
and exact end-of-input handling make the bytes independent of Rust layout and
host endianness.

For compatibility, the image carries the exact original class-file bytes for
the admitted program. Preparation retains a bounded owned copy in `IntProgram`;
restore compares it byte-for-byte with the target's already prepared program
and never reparses or executes bytes from the image. This deliberately rejects
recompiled but semantically similar classes. These bytes identify guest code,
not the Rust interpreter. A separate monotonically increased
runtime-semantics version covers interpreter and VM-authored bootstrap
behavior; it must change when those semantics change. This is an explicit
project compatibility token, not a hash of the executable or proof of
bit-identical builds. No cross-version migration is supported.

Exact class bytes are selected over a short SHA-256 identity because the
fixture is only 903 bytes and the current parser does not retain its complete
input. A cryptographic digest would require raw-input plumbing plus a stable
hash implementation or a reviewed dependency; it would not remove state
validation. The raw identity has a 512 KiB cap. A larger executable may still
run, but checkpoint creation returns an unsupported-size reason. Unknown
class attributes are included in this exact identity even though W13 ignores
their execution semantics; v1 does not migrate between different binaries.
The alternative of serializing only live machine state and accepting a
program identity supplied by the image is rejected: restore binds the state
to the already prepared code, without trusting identity supplied by the
untrusted image.

Version 1 uses this fixed envelope:

| Field | Encoding |
| --- | --- |
| Magic | 8 bytes: `J2MECP\0\0` |
| Format version | `u16` big-endian; exactly 1 |
| Runtime-semantics version | `u16` big-endian; exactly 1 for this experiment |
| Payload length | `u32` big-endian; exact number of following payload bytes |
| Checksum | `u32` big-endian CRC-32/ISO-HDLC over the first 16 header bytes followed by the payload; the checksum field itself is omitted |
| Payload | Program-byte length and bytes, checkpoint tag, `Running` outcome tag, statics, heap records, and frames |

Payload records appear in this order: `program_len:u32`, `program_bytes`,
`checkpoint_tag:u8` (1 = `finish()I` before PC 1), `outcome_tag:u8`
(0 = `Running`), `static_count:u16`, static values, `object_count:u16`, object
records, and `frame_count:u16`, frame records. Counts and lengths are
big-endian. A value is one tag plus its data: tag 1 is an `i32` in big-endian
two's-complement form; tag 2 is `null`; tag 3 is a Guest object ID as `u16`.
Tag 0 means an unassigned local slot and is valid only in local arrays. There
is no uninitialized-object tag in v1.

Each object record is `id:u16`, `class_tag:u8` (1 = Guest),
`construction_complete:u8` (1 only), `field_count:u16`, then typed fields in
the prepared program's instance-slot order. Statics are typed values in
static-slot order. Each frame is `method_id:u16`, `next_pc:u16`,
`call_site_present:u8` (0 or 1), optional `call_site_pc:u16`,
`local_count:u16`, local values, `stack_count:u16`, then operand values. The
root frame has no call site; all other frames have one. The prepared program's
method table and slot order are fixed by the exact class bytes and semantics
version. Frame PCs and call-site PCs are byte offsets, not instruction
indexes; restore maps them to instruction boundaries in the target program.

The total image is capped at 1 MiB. Existing W13 bounds still apply: at most
64 objects, frames, guest methods, fields, locals, and operand slots, and no
more than 32 exception handlers in the program. V1's checkpoint has exactly
four frames and two object records. Counts must be checked before allocation;
all additions, offsets, and conversions are checked; unknown tags, nonzero
reserved values, truncation, overflow, and trailing bytes are rejected. There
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
   bound, CRC, and end of input. Validate the program-identity length before
   allocating it.
2. Compare runtime-semantics version and exact raw program identity with the
   target's prepared program. Reject mismatch before interpreting VM values.
3. Require the v1 checkpoint tag and `Running` outcome. Validate exact frame
   count/order/signatures, PCs, local counts, operand-stack shapes, and
   call-site relationships, including the suspended-caller rule above.
4. Require exactly the prepared static/instance layout and the two completed
   Guest objects. Check object IDs, field value types, `null`, integer values,
   and every object reference against the candidate object table. The statics,
   locals, stacks, and object fields must preserve the same two logical IDs;
   no host pointer or remapping is allowed.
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
object ID); also reject different raw program bytes or a runtime-semantics
version. This demonstrates that the checksum is not the validator.

## Independent-process proof

The supervisor test process must not create or retain the VM used for either
side of the comparison. It launches producer A, waits for its successful OS
process exit, and only then launches restorer B. Do not infer process
separation from unequal PIDs, which the OS may reuse. Process A prepares the
original fixture, steps to `finish()I` PC 1, writes the image, then continues
to completion while recording every post-checkpoint step and final
observations; A exits. Fresh process B independently prepares the fixture,
creates a new target machine, restores the file, continues to completion
while recording the same step data and observations, then exits. The
supervisor compares the records only after each child finishes. It waits for
A's successful process exit before launching B; it does not keep either
machine in the supervisor.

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
