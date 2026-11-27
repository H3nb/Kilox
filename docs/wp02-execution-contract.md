# WP02: bounded execution experiments

**Status:** [PR #3](https://github.com/H3nb/J2ME-VM/pull/3),
[PR #16](https://github.com/H3nb/J2ME-VM/pull/16), and bounded invocation
[PR #23](https://github.com/H3nb/J2ME-VM/pull/23) integrated; **partial G2
proof only**. The relevant technical baseline is the
[JVMS Second Edition](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)
(§§3.6, 4.7.3, 4.9 and chapter 6 instruction definitions).
Version-specific CLDC `StackMap` verification, linking and resolution are
**not** implemented; see [N01 evidence grades](specification-map.md).

The first sections below describe the **legacy single-method** `IntProgram::prepare` path. W7's invocation-aware `prepare_with_calls` and its additional supported opcode, frame, and admission rules are specified in a later section. Statements below that exclude invocation apply only to the legacy path.

## Entry and supported method shape

`ClassFile::parse_class` structurally reads version 45.x–48.0 and exposes
method `Code`. `IntProgram::prepare` independently checks the **selected
method**, not the whole class or loader dependencies. Exactly one method
matching the name is required; only static, concrete, unsynchronized
`()I` or `(I)I` methods are admitted. `IntMachine::new` invokes the
no-argument method; `IntMachine::with_int_arg` supplies the one integer
argument. Calling the wrong host constructor is a programming error that
panics, not a guest verifier error.

Method names on the selected legacy method, or on the selected/reachable
invocation closure, are checked at executable admission. This policy accepts
the implemented ASCII Java 2 identifier subset (including `$` and `_` starts,
and the Java 2 keyword/literal exclusions), rejects malformed ASCII names such
as `bad/name` with `InvalidMethodName`, and reports non-ASCII names and
historically valid identifiers containing ASCII identifier-ignorable controls
as unsupported.
The structural parser continues to retain validated MUTF-8 bytes; the execution
subset does not decode, normalize, or compare names lossily. Exact `<init>` and
`<clinit>` declaration names are recognized separately, but special names are
not executable entries/helpers; only the bounded constructor paths described
below accept `<init>` references. This check covers selected/reachable method
declarations and reached method references, not unrelated methods, fields, or
all class names. The relevant historical rules are JVMS Second Edition
[§§4.4.2, 4.4.6, 4.4.7 and 4.6](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
which tie method names to Java-language identifiers and give `<init>`/`<clinit>`
their separate roles; non-ASCII identifier classification remains outside
this executable subset. Java 2's `Character` API documents identifier-part
characters that are ignorable in an identifier; this subset reports valid
ASCII control forms as unsupported rather than implementing that full name
behavior ([Java 2 `Character` API](https://docs.oracle.com/javase/jp/1.4/api/java/lang/Character.html)).

The supported method may have no exception handlers or nested `Code`
attributes. Project resource policies cap the method at **4096 code bytes,
64 operand slots and 64 local slots**. No class loading, class/field
resolution, initialization, object allocation or instance methods occur.

| Bytecode | Supported behavior |
| --- | --- |
| `iconst_m1`–`iconst_5`, `bipush`, `sipush` | Push an `int` (signed immediate sign-extension) |
| `iload`, `iload_0`–`iload_3` | Read a definitely initialized in-range integer local |
| `istore`, `istore_0`–`istore_3` | Store an `int` into an in-range local |
| `iinc` | Add signed 8-bit immediate to initialized integer local, wrapping as Java `int` |
| `iadd`, `isub` | Signed 32-bit arithmetic with two's-complement wraparound |
| `imul` (local experiment) | Pop two `int` values and push the low 32 bits of their product, following [JVMS Second Edition, chapter 6](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html#imul) |
| `if_icmpeq`, `if_icmpne`, `if_icmplt`, `if_icmpge`, `if_icmpgt`, `if_icmple` | Pop two `int` values; evaluate signed comparison; branch relative to opcode PC |
| `goto` | Branch relative to opcode PC |
| `ireturn` | Return one `int` |

No `wide`, switch, floating-point, reference, invocation, monitor,
exception or dynamic-linking instructions are supported. All unsupported
opcodes fail before a machine is created; CLDC `StackMap` and modern
`StackMapTable` are **not interchangeable**.

## Method admission and explicit state

The proof decodes the entire instruction stream, validates operand widths
and local bounds, and records instruction boundaries. Branch targets must
point **inside Code, at an opcode boundary**, not into an operand.
A worklist traverses reachable control flow, validates operand-stack
underflow/overflow and equal depths at merges, intersects definitely
initialized local facts on joins (including back edges), rejects invalid
fall-through and unreachable instructions, and requires a reachable
`ireturn`. These are **subset-specific** structural/type checks, not
general JVMS or CLDC verification.

`IntProgram` owns the validated decoded instructions and their bytecode
PCs. Each `IntMachine` owns its own program, current instruction index,
`Vec<i32>` operand stack, `Vec<Option<i32>>` local slots and result.
Read-only accessors expose the next PC, stack and locals. `step()` consumes
one guest instruction; `run(budget)` executes at most
`min(budget, 65_536)` instructions per call. Exhausting this budget returns
`None` and leaves the frame resumable; there is **no lifetime-wide
execution cap**, process-independent checkpoint format or snapshot API.

## Empirical evidence and limitations

Original self-authored ECJ 3.26.0 Java 1.4 (**class 48.0**) fixtures are
recorded with SHA-256 in [fixture provenance](../tests/fixtures/README.md).
`MinimalClass.answer()I` returns 42;
`LocalArithmetic.evaluate(I)I` exercises locals and signed overflow;
`BranchLoop.evaluate(I)I` covers conditional and backward branches.
Positive and negative regression cases cover corrupt targets, invalid
stack/local state, all six signed comparison branches, step PC, independent
frames, bounded loops and resume.

[Final W4 PR CI](https://github.com/H3nb/J2ME-VM/actions/runs/40816652770),
[W3+W4 combined-tree CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817525937)
and [post-merge main CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817648432)
each succeeded. The resulting main Git tree exactly matches the validated
combined candidate; **22 Rust tests pass**. These tests do not include a
CLDC TCK, preverified class, external VM oracle comparison of CLDC behavior,
or a cross-process restore.

## Further gates

N01 still requires original final JSR 139 editions and legally reviewed
implementation terms before CLDC-admission assertions can be finalized.
Full G2 additionally needs broader class/descriptor constraints,
general type verification where applicable, class loading and symbolic
resolution beyond W7's same-class proof, general object identity and typed
references beyond the narrow W10/W11 experiment, exception propagation beyond
the narrow W12 experiment,
debugging stops and non-`int` state. W7 has already
proven **bounded** nested calls and return frames; that is not equivalent to
general invocation support. G3 separately requires a real **process A exits →
process B restores** proof. This execution prototype does not justify
a MIDP compatibility, Java certification or JL-Mod Plus integration claim.

## WP02-W7 bounded same-class invocation — experimental contract

This experimental increment was developed under [Issue #22](https://github.com/H3nb/J2ME-VM/issues/22) using the original fixtures from [W6 PR #20](https://github.com/H3nb/J2ME-VM/pull/20). It changes no general CLDC verifier, loader, or G2 gate claim.

A caller explicitly requests `IntProgram::prepare_with_calls(class, name, descriptor)`. The old `prepare(class, name)` remains a single-method compatibility path and still rejects invocation. This new entry must match **both** name and descriptor, and explicitly rejects special method entry names such as `<init>` and `<clinit>` (including other names starting with `<` in the experimental admission policy). It prepares the statically reachable same-class `CONSTANT_Methodref` calls, with only `()I` and `(I)I` descriptors; unused compiler-generated constructors are ignored. Unsupported or malformed reachable callees, invalid constant-pool kind/index, truncated `invokestatic` operands, stack-underflow at invoke, invalid return/CFG, and external calls are rejected before an `IntMachine` exists. Calls do not guess CLDC linkage errors or their timing.

Admission also enforces two **bounded format constraints** from JVMS Second Edition §§4.1 and 4.6 before guest execution: an ordinary class may not be both `final` and `abstract`, and a method may not have multiple visibility flags (`public`, `private`, `protected`). The class-only proof explicitly excludes `ACC_INTERFACE` classes as unsupported, not as universally malformed. Both the legacy one-method path and the invocation path apply the same relevant checks; transitive callees are checked before a machine is constructed. Other class-file verification rules remain outside this subset, and reserved access-flag bits are not blanket-rejected. These are experimental `PrepareError` diagnostics, not claimed CLDC guest exception types or timing.

The synthetic class environment is treated as already initialized **only for this proof**: classes declaring `<clinit>` are excluded, and the superclass is not initialized/loaded. This is not JVM class-initialization semantics. General class loading, fields, objects, `void` or two-argument methods, handlers, native/instance/synchronized methods and legacy CLDC `StackMap` remain unsupported.

A prepared `IntProgram` owns each reachable validated method once, and `IntMachine` owns explicit frames with method ID, position/PC, operand stack and locals. At `invokestatic`, the argument is moved from the caller into the new callee's local 0; the caller's remaining stack and next PC are retained. At callee `ireturn`, the callee frame is removed and the int value is pushed on the caller stack. These transitions each consume **one guest opcode**, with no recursive Rust interpretation. `run(budget)` counts across the complete stack and executes at most 65,536 instructions per call; a normal exhausted budget preserves resumable frames. At most **64 distinct entry/reachable methods** are prepared in one `IntProgram` (experimental method-table resource bound), independently of the maximum **64 active frames, including the entry**, admitted at runtime. A 65th-frame attempt reports `CallDepthExceeded`, separately from budget exhaustion, without performing a partial frame transition; it is a terminal experimental host-policy failure, **not** a Java `StackOverflowError`. Inspection exposes active frame locals/stacks/PCs. The existing exact-one-stack-item `ireturn` rule remains an **experimental restriction**, not a JVMS return requirement.

This increment depends on original 48.0 W6 fixtures; tests and CI must establish its actual behavior. It does **not** establish CLDC verification, heap support, snapshot/restore or G2 completion. Normative base: JVMS Second Edition §§3.6, 4.3.3, 4.4.2, 4.7.3, 4.9, 5.4.3.3, 5.5 and chapter 6 `invokestatic`/`ireturn`, with JSR 139 N01 gaps still pending in Issue #12.

## WP02-W10 and WP02-W11 bounded reference-identity and Throwable experiments

These local experiments extend the W7 frame engine for the original
[`ReferenceIdentity`](../tests/fixtures/reference-exception-w9.md) and
`ThrowableIdentity` fixtures. They do not claim full G2, a CLDC runtime, MIDP
compatibility or Java certification. The W10/W11 increments did not include
`athrow` or handlers; the bounded extension is specified below.

### Closed entry and reachable-method subset

`IntProgram::prepare_reference_program(class, entry_name, entry_descriptor)`
admits one version 48.0 class with an exact, non-normalized class name distinct
from `java/lang/Object` and `java/lang/Throwable`, direct superclass
`java/lang/Object`, no fields, interfaces, or `<clinit>`. The selected entry
must be an ordinary static concrete unsynchronized `()I` method. This is the
only root shape supported by the existing `IntMachine::new` host API; helper
methods may use the narrower descriptors below, but reference-returning or
parameterized helpers cannot be selected as machine entries. A generated
guest `<init>` is not entered by this API.

Preparation decodes and resolves the entry's static same-class helper closure,
bounded to 64 guest methods including the entry; unused method bodies are not
treated as loaded or executable. A reachable method must be static, concrete,
unsynchronized, and have at most one parameter and one result. Supported
parameter and result types are `int`, `java/lang/Object`, and
`java/lang/Throwable`; a helper may also return `void`. Arrays, other classes,
fields, interfaces, class initialization, cross-class calls, nested `Code`
attributes, and unsupported constant-pool references or opcodes are rejected
before execution. W10/W11 reject handlers; W12 below adds only its stated
Throwable handlers. Reachable methods may allocate only bootstrap
Object or Throwable and may invoke only their matching `()V` bootstrap
constructor or another admitted same-class static helper. Calls and allocations
inside helpers are included in that closure; this remains a closed subset, not
a general class loader or symbolic linker. The shared integer arithmetic,
local, branch and return instructions remain available alongside `new`,
`dup`, `aconst_null`, `aload`/`astore`, `if_acmp*`, `ifnull`/`ifnonnull`,
`invokestatic`, `invokespecial`, `areturn`, and `return`.

### VM-owned identity and constructor state

The existing interpreter represents values as typed integers, null, or
machine-local Object IDs. Each `IntMachine` owns at most 64 object records;
IDs are monotonic and never reused, and host pointers are never guest values.
There is no collector, fields, arrays, or cross-machine reference transfer.
Public scheduler callbacks do not accept an `ObjectId` as a receiver or
reference argument. They require an opaque, non-rooting `HostObjectHandle`
issued from the current VM timeline; it pairs the unchanged logical object ID
with a process-unique scope. A new machine, successful fork, or successful
restore gets a fresh scope, while a failed restore preserves the prior scope.
The scope and handle are host-only and are never written to guest values or
checkpoint images. Current roots, object fields, and frame locals can issue
scoped handles for host inspection and subsequent use in that same timeline.
The handle does not retain an object or add a collector.
The verifier's uninitialized allocation fact is keyed by class and bytecode
allocation site; constructor `this` state is tracked separately in its frame.
Neither fact is the runtime Object ID. An allocated record also tracks its
exact bootstrap class and whole-construction completion.

`new Throwable` creates one uninitialized Throwable identity. Its guest
`invokespecial Throwable.<init>()V` enters a VM-authored ordinary constructor
frame, which loads `this`, invokes the VM-authored `Object.<init>()V` frame,
then returns. The root Object constructor's one-instruction body is a stepped
`return`; the Throwable constructor's super call is also a stepped call. When
Object's constructor returns into Throwable's constructor, only the latter
frame's `this` becomes usable. The outer allocation-site aliases and object
record remain uninitialized. Only after the Throwable constructor itself
returns does the record become fully initialized and matching aliases in
remaining frames become usable. This distinction prevents a superclass
constructor return from completing a derived allocation. Early use, alias
escape, double initialization, and a wrong constructor owner are rejected by
the subset verifier.

The root Object constructor is represented internally; no literal
`Object.class` bytes are required by this experiment. JVMS Second Edition
ClassFile §4 allows class representations without external class-file bytes,
§3.7 leaves object representation open, and §4.8.2 exempts the root Object
constructor from the superclass-initialization requirement. A derived
Throwable constructor still follows the ordinary superclass call path. The
official [CLDC 1.1 Object API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Object.html)
declares Object as the hierarchy root and its no-argument constructor public.

### Throwable creation trace and limits

The official [CLDC 1.1 Throwable API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Throwable.html)
specifies a stack snapshot at Throwable creation and a null message for its
zero-argument constructor. That constructor's logical message state is exactly
null. Because the closed subset admits only `Throwable.<init>()V` and no message
mutation, the VM represents this as fixed constructor state rather than a
mutable per-object payload. The host inspection method `throwable_message(id)`
returns `Some(Value::Null)` only for a completed Throwable and `None` for an
Object or an incomplete Throwable; it is not a guest `getMessage` method.

As a separate project experiment policy, immediately before the successful
Throwable-constructor frame is pushed, the VM records an immutable
root-to-current logical guest trace on that object. A suspended caller
contributes its invocation bytecode PC; the current guest method contributes
the `invokespecial` PC. Entries are program-local method-table IDs and guest
PCs, not Rust/native/OS frames or pointers. This capture phase and representation
are project choices; the API does not prescribe this format or instruction
phase. The view is available only after complete construction and remains
unchanged as execution advances. Message-taking constructors, guest
`getMessage`, trace API formatting, `printStackTrace`, `athrow`, and handler
behavior are unsupported.

The experiment assumes the guest class and bootstrap classes are already
initialized; it excludes `<clinit>` and does not establish class-initialization
semantics. At most 64 active frames, including the entry, are admitted. The
65th object allocation fails with terminal host-policy `ObjectLimitExceeded`,
not a guest `OutOfMemoryError`; the failing PC, stack, locals, and object count
remain unchanged. The cap includes unreachable records because there is no
collector. Call-depth failure is likewise a terminal host-policy error. A
normal `run(budget)` executes at most 65,536 guest instructions per call and
leaves frames resumable on budget exhaustion. Unsupported bytecode and
malformed reachable references fail preparation; these are subset diagnostics,
not claims about CLDC guest error types or failure timing.

### Evidence and remaining gates

Original 48.0 class files and provenance are recorded in the
[fixture manifest](../tests/fixtures/manifest.json). The W10 and W11 fixture
programs return `0` in the Rust experiment; focused step tests observe Object
construction, Throwable-to-Object-to-Throwable constructor returns, helper
identity transport, and trace persistence. These fixtures lack CLDC legacy
`StackMap` attributes and are **not CLDC-preverified**; they do not establish
CLDC verification, complete API behavior, general heap/exception semantics,
snapshot/restore, or runtime acceptance.

Normative references are JVMS Second Edition §§3.4, 3.6, 3.9, 4.3.3, 4.4.2,
4.7.3, 4.8.2, 4.9.4 and the chapter 6 definitions for the supported
instructions, plus the official CLDC 1.1 Object and Throwable API contracts.
They do not close the open CLDC verification or implementation-terms questions.
Rights and implementation clearance remain a separate unresolved gate under
[licensing and provenance](licensing-and-provenance.md); this local experiment
makes no permission, distribution, or public-runtime acceptance conclusion.

## WP02-W12 bounded guest exception experiment

This local increment extends `prepare_reference_program` and the existing
frame engine for the original `ExceptionIdentity` program. The integer-only
preparation paths retain their handler/opcode exclusions. W10/W11 class,
descriptor, constructor, method/frame/object and instruction-budget boundaries
remain. No new dependency, external runtime class or host thread is needed.
This is a feasibility experiment only; its admitted classes lack CLDC legacy
`StackMap` preverification and the increment does not establish CLDC/MIDP
runtime acceptance or specification implementation rights.

The admitted extension is `athrow` of a fully constructed bootstrap Throwable
and ordered exception tables whose `catch_type` is zero or exactly
`java/lang/Throwable`. Other catch classes are outside this closed class
environment; `Object` is not a legal catch class. Preparation must validate
every admitted handler's constant-pool kind, instruction boundaries,
`start_pc < end_pc`, inclusive start/exclusive end and in-range handler target.
An end equal to code length is permitted. At most 32 handlers per method are
admitted as a project resource policy, checked before handler CFG expansion.

The subset verifier includes a handler successor from every covered reachable
instruction. It uses the local-variable state after modeling that instruction,
as JVMS Second Edition §4.9.2 specifies, and replaces the operand stack with
exactly one Throwable reference for the handler edge. Runtime dispatch keeps
the selected frame's actual locals, clears its complete operand stack and
pushes the thrown identity. The verifier checks handler stack capacity, local
merges and all normal control-flow/type invariants. `athrow` has no normal
successor. A method may have only in-bounds cyclic control flow. The
verifier still rejects any path that can fall off the end of the code array
under [JVMS Second Edition §4.9.2](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html).
The instruction budget limits execution even when the guest method loops.
An integer, Object-typed or uninitialized operand cannot be thrown. As explicit
experimental restrictions, protected constructor invocations and any
uninitialized local fact at the start or modeled end of protected code are
excluded; this increment does not solve general constructor-exception
verification or legacy CLDC StackMap checking.

One successful non-null `athrow` is one guest instruction step, including its
bounded handler search and frame unwinding. Search preserves table order and
uses the throwing opcode's PC in its frame. In each caller it uses the stored
invocation PC, not the normal continuation PC. Unmatched frames are removed;
the first matching frame keeps its locals, clears its complete operand stack,
pushes the same thrown Object ID and resumes at the handler. Throwing and
catching do not change the object's creation trace or message state.

If no frame handles the object, all frames leave the active stack and a
terminal uncaught-object outcome retains its ID for inspection. This host API
outcome is distinct from normal return, budget exhaustion and terminal
resource-policy failure; it does not establish Java thread lifecycle or
uncaught-exception printing. The interpreter must have one authoritative
execution outcome rather than independent potentially conflicting result,
failure and uncaught flags.

The normative behavior of `athrow null` is a new NullPointerException. This
experiment does not yet implement that class/hierarchy: a null operand yields
an explicit terminal unsupported-operation host failure, preserving the
failing PC, frames, heap and operand stack. It is neither malformed bytecode,
a caught Java exception nor an uncaught null object. Implicit guest exceptions,
other Throwable classes, synchronization and general linking remain excluded.

Acceptance evidence is the independently authored 48.0 `ExceptionIdentity`
fixture (expected result zero), local/caller caught identity, unchanged creation
trace, caller call-site range selection, handler ordering/range boundaries,
handler stack clearing, uncaught identity, unsupported null-throw atomicity,
and meaningful malformed/type/handler-limit rejection. Record the fixture
compiler, source, SHA-256 and lack of CLDC preverification in the manifest.
Run relevant local fmt/Clippy/tests and independently review the effective diff.
The original fixture exercises one entry method, the reachable
`rethrow(Throwable)V` helper, the VM-owned Object/Throwable bootstrap
constructors, and non-null explicit throws. The preparer retains the bounded
same-class static helper closure described above; cross-class linking and
implicit exception construction remain outside this slice.

Normative base: JVMS Second Edition §§3.6.5 and 3.10, the [Code attribute and
exception table in §4.7.3](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
§§4.8.2, 4.9.2 and 4.9.4, and [chapter 6 `athrow`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#athrow).
The official CLDC 1.1 Throwable API supplies its class/interface contract, not
final verifier clauses or implementation-use clearance. This remains a local
feasibility experiment; no full G2, CLDC/MIDP runtime, distribution, or rights
claim follows.

## WP02-W13 bounded guest field-state experiment

This contract extends the same `prepare_reference_program` interpreter subset
for the original `GuestStateGraph` fixture. It supersedes the W10/W11 “no
fields” and one-argument helper limits only for this extension; W10-W12
behavior and the integer-only preparation APIs remain. This is a bounded local
experiment, not general class loading, CLDC verification, or a completion of
G2.

Admission remains one version 48.0 guest class, distinct from
`java/lang/Object` and `java/lang/Throwable`, with direct superclass Object
and no interfaces. The existing class-admission check rejects interfaces and
the invalid `ACC_FINAL | ACC_ABSTRACT` combination; this slice does not require
the `ACC_PUBLIC`, `ACC_FINAL`, or `ACC_SUPER` bits. Unknown class attributes
are ignored under JVMS Second Edition §4.7.1 and have no execution semantics
here. `<clinit>` remains excluded. If a decoded `new` in a selected or reached
method targets the guest class, preparation rejects it when `ACC_ABSTRACT` is
set, because that class cannot be instantiated by this bounded slice.
The selected entry remains an ordinary static `()I` method. Reachable static
helpers remain same-class, concrete and unsynchronized; they may take at most
three one-slot arguments in the original W13 proof (superseded by the
[local wider-call bound](#local-systemarraycopy-and-wider-calls)) and return
`int`, `void`, or an admitted reference. Reference descriptors may name only
Object, Throwable, or the exact guest class. Arrays, other guest classes,
instance helpers (apart from the admitted constructor), cross-class calls and
other descriptors remain outside the subset. Same-class reachable static
helper closure remains bounded to 64 guest methods, including the entry and
constructor. The only guest constructor is public `()V` with exactly
`ACC_PUBLIC`: it is a concrete, unsynchronized instance method with `Code`.
Alternate constructor descriptors and access flags are unsupported. It must
call the direct Object superclass constructor exactly once before normal
return. Existing Object/Throwable bootstrap constructors and W12
non-null throw/handler rules remain as previously specified.

The class may declare at most 64 fields. Each field name uses the existing
exact ASCII identifier subset; each descriptor is either `I` or the exact
`L<guest-class-name>;` type. Admit only `ACC_PRIVATE`, optionally combined with
`ACC_STATIC`; final, volatile, transient and other field flags are unsupported.
Validate the entire declared field table, including unreferenced fields:
duplicate `(name, descriptor)` pairs are rejected, while same-name fields
with different descriptors remain distinct and resolve by the exact pair.
`ConstantValue` is unsupported because this experiment does not implement
class-initialization assignments. `<clinit>` remains excluded. Other field
attributes carry no executable semantics in this slice and are not interpreted.
A reached field reference must be a `CONSTANT_Fieldref` to the exact guest
class and resolve by its exact name and descriptor to one declared field.
`getstatic`/`putstatic` must resolve to a static field; `getfield`/`putfield`
must resolve to an instance field. There is no inherited or cross-class field
lookup. Wrong constant-pool kinds, missing fields, unsupported descriptors
and staticness mismatches fail preparation before a machine is created; these
are subset diagnostics, not claims about JVM linkage-error timing.

The immutable prepared program owns field definitions and resolved field
identities. Each `IntMachine` owns a separate static store and its object
records; no static or object state is shared between machines created from
the same program. Machine construction treats the admitted guest class and
bootstrap types as already initialized. This is an explicit experiment
precondition, not implemented initialization timing; it is permitted for this
fixture because the guest has neither `<clinit>` nor `ConstantValue`. Its
static storage begins with specified defaults: `int` zero and guest references
`null`. `new` creates those same defaults in every guest object's instance
slots before its constructor runs. Static `root`/`constructorCalls`, object
`next`/`payload`, and all reference IDs are machine-local. The machine
continues to own the existing 64-object budget; the project-policy 64-field
cap bounds each object to at most 64 instance slots and the class to at most
64 static slots.

For the fixture's `create()` method, `new` at PC 0 is one step: it allocates a
machine-owned GuestStateGraph record, initializes its instance fields to
defaults, and pushes an uninitialized allocation-site value. It does not call
the constructor. `dup` at PC 3 is a separate step. `invokespecial` at PC 4 is
another step: it passes one matching allocation-site value to the real guest
`<init>()V` frame. In that frame, the first two instructions are `aload_0` and
`invokespecial java/lang/Object.<init>()V` at PC 1; the latter pushes the
VM-authored Object constructor frame as another ordinary step. The direct
super-constructor call uses `uninitializedThis`, must return exactly once
before normal guest-constructor return, and precedes the fixture's field
accesses. No constructor is elided or replaced with host-created state.

JVMS Second Edition §4.1 does not require every class to have an external
class-file representation, and §4.8.2 exempts Object's constructor from the
superclass-constructor rule. This slice therefore uses a VM-authored Object
bootstrap body; it does not require literal `Object.class` bytes or claim a
complete CLDC Object implementation. Before the direct-super call returns,
the uninitialized `this` value cannot be used as a field receiver or escape
through a static call, return, or field store. W13 does not admit the JVMS
Second Edition §4.9.4 allowance for assigning current-class fields before a
superclass call; the fixture does not need that behavior. Operations on other
initialized objects and static fields remain governed by the admitted types
and opcodes.

After Object's constructor returns, verifier aliases of the guest constructor's
`uninitializedThis` become ordinary typed GuestStateGraph references. They may
be used by any otherwise-admitted instruction and method in the closed subset;
W13 does not add a receiver-only restriction or track special post-super
provenance. A constructor frame retains the original receiver's machine-local
object ID separately from its mutable local slots. Its direct-super-return
fact is also separate from those slots. This permits ordinary bytecode to
overwrite local 0 without changing which allocation that constructor belongs
to or falsely satisfying the superclass-call requirement. The usable `this`
reference has the same identity while the allocation record remains incomplete
and the allocating caller's aliases remain uninitialized. Only normal return
from that guest constructor completes the original record and promotes matching
caller aliases. The completion flag is not a verifier type and must not block
an otherwise-valid typed reference operation.

The guest constructor's own `Code` exception table and direct `athrow` opcode
are unsupported. W13 performs no call-graph throw-effect analysis: an otherwise
admitted helper may throw. If an exception unwinds through a guest constructor,
the W12 dispatcher pops that frame without completing its allocation or
promoting the allocating caller's aliases; an outer handler may catch the same
Throwable under the existing W12 rules.

The added executable instructions are `getfield`, `putfield`, `getstatic`,
and `putstatic`; `new` now admits the exact guest class, and
`invokespecial` admits its actual `<init>()V` target in addition to the
existing bootstrap targets. The GuestStateGraph fixture also needs these two
single-integer conditional branches:

| Opcode | W13 behavior |
| --- | --- |
| `ifeq` (`0x99`) | Pop one `int`; branch if it is zero. |
| `ifne` (`0x9a`) | Pop one `int`; branch if it is nonzero. |

Each branch uses the signed 16-bit offset relative to its opcode PC, validates
an opcode-boundary target, and has both target and fall-through CFG successors.
These two opcodes are admitted only in the W13 `prepare_reference_program`
closure; legacy `IntProgram::prepare` and `prepare_with_calls` remain unchanged
and continue to reject them. `iflt`, `ifge`, `ifgt`, and `ifle` remain
unsupported. The fixture uses `ifeq` at `evaluate` PC 11 and `ifne` in
`<init>` at PC 15. All previously admitted integer, reference, call and W12
exception instructions remain. The supported field value types at W13 were
`int` and the guest class reference (including `null`); W18 adds `long`.
Receiver or stored-value type mismatches fail preparation. W19 implements the
supported null receiver results as guest `NullPointerException` dispatch at the
faulting `getfield` or `putfield` instruction. The check precedes operand
removal and any field write. If the shared object limit prevents creating the
implicit exception, execution fails with `ObjectLimitExceeded` before changing
the faulting instruction state. No host API may write guest fields or statics.

Read-only inspection must expose a frame's exact method name, descriptor and
next bytecode PC, plus static and instance values by exact field name and
descriptor. The host drives the existing one-op `step()` loop and stops before
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` PC 0; it does not
execute that opcode before reading state. At this point the active guest
frames are `evaluate`, `link`, `inspect`, and `finish`; `finish` locals 0–2
contain parent, child and alias. The stop can inspect `root`,
`constructorCalls`, both `next`/`payload` pairs, and identity equality through
the machine-local IDs. This is the needed inspection point, not a general
breakpoint or debugger service.

Preparation retains the existing 4096-byte Code, 64-stack-slot, 64-local-slot,
64-method, 64-frame and 32-handler bounds; the project-policy limits are 64
field definitions; its original three-argument helper limit is superseded by
the local wider-call bound below. Reached symbolic references,
field/value types, constructor ownership/use, branch boundaries and stack
effects must be validated before machine creation. Object-limit, call-depth
and unsupported-null-field failures are terminal host-policy outcomes. A
failing `new` or field instruction must not partially change its PC, stack,
field slots, object count or static store.

The admitted original fixture is a version 48.0 `ACC_PUBLIC | ACC_FINAL |
ACC_SUPER` class with no interfaces, class attributes, or `<clinit>`. It has
four private fields (`root` and
`constructorCalls` static; `next` and `payload` instance), public
`evaluate()I`/`<init>()V`, and same-class static helpers
`create()LGuestStateGraph;`,
`link(LGuestStateGraph;LGuestStateGraph;)I`,
`inspect(LGuestStateGraph;LGuestStateGraph;)I`, and
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I`. Its
constructor checks `next == null` and `payload == 0`, writes a payload and
increments the static counter; two allocations are linked, aliased across
helpers, and one payload is changed through an alias. `evaluate()` returns 0
on a fresh machine. The committed UTF-8 source is 2,038 bytes after CRLF-to-LF
normalization, with portable SHA-256
`f31a2a2ad3b79624e2d800ceb7f6c10725135215882b3e68d0a39fa91c8db258`. The
original 2,039-byte compiler input has one CRLF terminator and SHA-256
`bfb3612f6f564ad6390b148e44473991e5dc6f5d746dc45a286c56fa408664a8`; both
hashes identify the same source text: one is the committed LF-normalized text,
the other is the exact historical compiler-input byte sequence. ECJ
3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`), run
with `java -jar <ecj-3.26.0.jar> -source 1.4 -target 1.4 -g:none -d
<temp>/classes <temp>/src/GuestStateGraph.java`, produced the checked-in
903-byte version
48.0 class, SHA-256
`71f273310b3ac9302ee579d41cc7e633e8ab20b2ab395beaa9a3e3207c7e0cbd`.
The source is original GPL-3.0-only fixture material. Its JDK 17 result of 0
is auxiliary source evidence, not Rust execution or a CLDC oracle. The Rust
execution and field-state assertions are recorded in the focused tests.
Useful failure cases
are wrong field constant-pool kind/owner/type/staticness, missing direct
super-constructor call, field use before that call, null receiver atomicity,
the field bound and existing allocation-cap atomicity. Running the original
entry in two fresh machines and stopping before the named helper opcode
protects machine-local statics and inspectable guest state.

Normative base: JVMS Second Edition [§2.5.1 default variable values](https://docs.oracle.com/javase/specs/jvms/se6/html/Concepts.doc.html),
[§4.3.2 field descriptors and §4.5 field declarations](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
[§4.7.2 `ConstantValue`](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
[§4.1 class-file representation, §4.8.2 and §4.9.4 constructor constraints](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
[§5.4.2 preparation, §5.4.3.2 field resolution and §5.5 initialization](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html),
and chapter 6 [`new`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc10.html),
[`ifeq`/`ifne`/`invokespecial`/`invokestatic`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html),
[`getfield`/`getstatic`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc5.html),
and [`putfield`/`putstatic`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html).
The constructor signature also follows the official
[CLDC 1.1 `Object()` API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Object.html);
the VM-authored stepped body is only this experiment's bootstrap behavior,
not a full CLDC library implementation.
These historical sources do not close the unresolved CLDC preverification,
final-clause or implementation-use questions; this draft does not claim
CLDC/MIDP acceptance or rights clearance.

## W18 bounded category-2 long values

The current typed reference-program path admits signed `long` values in `J`
fields and same-class static-helper parameters and returns. `Value::Long(i64)`
is one indivisible operand-stack value. It occupies two words for `max_stack`
accounting and two local slots; a long may start at an odd local index. A
write to either slot invalidates any old long pair it overlaps. A long load
requires a coherent head/tail pair, and control-flow joins preserve a complete
pair or make the affected slots unusable. Unusable locals may retain legitimate
stale values, but a saved long must still have a coherent empty tail.

The base long subset admits `lconst_0`, `lconst_1`, `ldc2_w` for
`CONSTANT_Long` only, `lload`/`lload_0`–`lload_3`, `lstore`/`lstore_0`–
`lstore_3`, `lreturn`, `ladd`, `lsub`, `lneg`, `i2l`, `l2i`, and `lcmp`.
`dup2` and `pop2` accept the JVMS category shapes: one long or two
category-1 values. `dup` and `pop` reject category-2 values. The six integer
zero-branch opcodes are admitted in this typed path because compilers emit
them after `lcmp`. Long arithmetic wraps as signed 64-bit Java arithmetic;
`l2i` retains the low 32 bits with Java narrowing semantics.

Long operations outside this subset and the local numeric extensions below
remain unsupported, as do `double`/`float`, long arrays, `wide`, and long-valued native
hooks. The later primitive-array section defines the admitted int/byte arrays.
The legacy integer-only preparation APIs retain their prior opcode and
descriptor exclusions. No native signature changes:
the existing synthetic host hooks remain exactly `(I)I`. The scheduler
reference-preparation mode admits `ACC_VOLATILE` for the supported field
types, including long; singleton field-flag admission remains unchanged.
Volatile reads and writes follow the scheduler's one executor instruction
order; this does not assert a broader Java memory-model implementation.

The runtime and snapshot checks use the same local-pair and stack-word rules.
The W18 version-4 checkpoint stores a long as tag 4 followed by signed `i64`
big-endian bytes. W19 advanced the active checkpoint to version 5 with fixed
exception class tags and validated exception traces; W20 advanced the core and
scheduler formats to version 6 for `IllegalMonitorStateException` metadata and
scheduler monitor state. W21 advances both formats to version 7 for closed
bundle identity, dynamic class tags, and instance invocation receivers.
Versions 1–6 are rejected without migration. This behavior is bounded VM
evidence, not a claim of full JVM verification or CLDC conformance.

Normative basis: JVMS Second Edition §§3.3.1, 3.6.1–3.6.2, 4.3.2–4.3.3,
4.4.5, 4.7.3, 4.9.2–4.9.3 and chapter 6 [`ldc2_w` and long operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html),
[`i2l`/`l2i`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html),
[`dup2`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc3.html),
and [`pop2`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html).
This historical specification crosswalk does not resolve the repository's
separate CLDC final-text or specification-use questions.

### Local bitwise and shift operations

The typed paths additionally admit `iand`, `ior`, `ixor`, `ishl`, `ishr`,
`iushr`, `land`, `lor`, `lxor`, `lshl`, `lshr` and `lushr`. Bitwise operations
require two operands of their named type. All shift distances are `int`,
including for a `long` value. Integer shifts use the low five distance bits;
long shifts use the low six, including for negative distances. Left shifts
discard high bits, signed right shifts extend the sign, and unsigned right
shifts fill with zero. No arithmetic exception is introduced.

These follow the individual instruction definitions in JVMS Second Edition
chapter 6: [integer operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
and [long operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html).
The existing category/word checks apply: a long shift consumes three words
and leaves two. Saved frames retain the same int/long value representation
and are checked against the prepared instruction's stack shape; no codec or
runtime version changes. Legacy integer-only preparers retain their earlier
exclusions. This remains an unpublished experiment under the existing rights
and final-CLDC-evidence gates.

### Local integer arithmetic and narrowing

Typed paths also admit `ineg`, `lmul`, `idiv`, `ldiv`, `irem`, `lrem`, `i2c`
and `i2s`. Negation and multiplication retain their result-width bits.
Division truncates toward zero and remainder has the dividend's sign when
nonzero. For either width, MIN / -1 returns MIN and MIN % -1 returns zero.
A zero divisor instead raises an implicit ArithmeticException at the original
division/remainder PC, through the existing catch/unwind mechanism. The
exception is a RuntimeException subtype; guest constructors, messages and
String APIs for it remain unsupported. The hierarchy is also listed by the
[CLDC 1.1 RuntimeException API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/RuntimeException.html).

`i2c` keeps the low 16 bits with zero extension; `i2s` keeps them with sign
extension. Both leave an int on the operand stack, and do not enable scalar
char/short fields, method descriptors or arrays. The numeric behavior follows
the individual instruction definitions in the same JVMS Second Edition
[integer](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
and [long](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html)
chapters linked above. Legacy integer-only preparers retain their exclusions.

Fault allocation uses the existing shared object bound. An allocation-limit
failure preserves the original operands, PC and heap, and is a host failure
rather than a fabricated guest OutOfMemoryError. The [arithmetic codec capability](wp04-host-feasibility-contract.md#arithmetic-fault-checkpoint-capability)
owns the added exception identity and restore checks. Primary API observations
and this original local experiment do not clear the final CLDC clauses or
specification-use/publication gate.

### Local integer switch dispatch

Typed single-class and closed-bundle paths admit `tableswitch` and
`lookupswitch`. Each consumes one int key and selects exactly one target,
including the default. Dense ranges, signed sparse keys, shared destinations
and fallthrough follow the actual method bytecode. A switch consumes one
instruction from the existing execution/scheduler budget.

Preparation checks method-relative four-byte alignment, zero padding,
complete signed operands, valid table ranges/counts and strictly increasing
lookup keys. Counts must fit the remaining payload before allocation, within
the applicable method bytecode budget. All case/default offsets are relative
to the switch opcode and must resolve to instruction boundaries in that
method. Verification checks every successor, requires an int key and retains
the existing uninitialized-reference backedge rule. There is no implicit
fallthrough from a switch to its following instruction.

The instruction contracts are JVMS Second Edition
[`tableswitch`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc14.html)
and [`lookupswitch`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html),
with static operand/target constraints in
[§4.8.1](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html).
This remains the local typed subset; legacy integer-only preparers keep
these opcodes unsupported, and final CLDC verification/use-rights gaps remain.

Prepared switch tables are immutable data derived from the exact class bytes.
They add no durable execution record or native identity. Existing wire/runtime
profiles stay unchanged: restore reconstructs the tables while preparing the
saved program and validates frame PCs against instruction boundaries. Padding
and table payload bytes cannot become saved PCs.

### Local reference type checks

Typed single-class and closed-bundle paths admit `checkcast` and `instanceof`
for resolved bootstrap/application classes, admitted interfaces, int[] and
byte[]. A successful cast preserves the object identity; null casts remain
null. `instanceof` replaces its operand with int 0 or 1, with null producing
0. Class inheritance, inherited interfaces and primitive-array identity use
the same closed hierarchy as field/call checks. A successful cast narrows the
verified stack type, allowing subsequent member access through that type.
Both instructions reject uninitialized references and numeric operands.

A failed nonnull cast raises ClassCastException at the original `checkcast`
PC through the existing guest catch/unwind path. It is a RuntimeException
subtype. Guest constructors, messages and String APIs for this exception
remain unsupported; allocation exhaustion is the existing host resource
failure and leaves the failed instruction's operands, PC and heap unchanged.

The behavior follows JVMS Second Edition
[`checkcast`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc2.html)
and [`instanceof`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html),
with the exception hierarchy identified by the
[CLDC 1.1 ClassCastException API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ClassCastException.html).
Resolution remains eager within the existing preparation subset. An absent
class, unsupported array type, invalid constant-pool target or truncated
operand fails preparation; this does not implement general Java linking
errors, reflection or the CLDC verifier. Final CLDC clauses
and specification-use/publication gates remain open. The
[reference-check codec capability](wp04-host-feasibility-contract.md#reference-check-checkpoint-capability)
owns recoverable type-check state and exception identities.

## W19 bounded guest exception classes

The typed reference path has the fixed hierarchy `Object <- Throwable <-
Exception <- RuntimeException <- NullPointerException`. The existing `Guest`
class remains a direct `Object` subclass. This is closed metadata for the
current execution subset, not general class loading or user-defined exception
subclasses. VM-authored no-argument constructors execute as ordinary guest
frames and call their immediate superclass constructor; receiver aliases are
completed together when the outermost constructor returns. Constructor-chain
frames do not add duplicate trace entries. Explicit construction captures one
immutable guest call trace when the outermost exception constructor is invoked;
the trace becomes readable after construction completes. An implicit null fault
records the faulting method and PC directly. Explicit no-argument constructors
have no detail message. VM-created NPEs also use a fixed null message as this
experiment's diagnostic policy; no String constructor or guest message API is
admitted.

Known exception descriptors are usable in fields, helper arguments and
returns. Typed exception handlers resolve the declared catch class, use that
type for handler-entry verification, and select the first in-range handler in
class-file order whose class accepts the thrown object's actual class.
`catch_type = 0` remains catch-all. Assignability and reference joins follow
the fixed superclass chain. `athrow null`, and null receivers for `getfield`
or `putfield` (including a category-2 field's receiver position), create an
NPE and enter this same dispatcher. If an uncaught exception terminates a
scheduler context, its peers remain runnable; an execution/resource failure
still freezes the scheduler under the existing global policy.

The typed reference path admits category-1 `pop`, which compiler-generated
unused catch variables require; it rejects category-2 values. Legacy
integer-only preparation remains unchanged. Checkpoint v7 records dynamic
object class tags and validates exception hierarchy, completed graph edges, and
trace method/PC identities before committing restore. Active constructor
frames remain ineligible, while a completed trace may retain a guest
constructor frame that was present when the exception was created.

Normative basis: JVMS Second Edition §§3.10 and 4.9.2, chapter 6
[`athrow`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#athrow),
[`getfield`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc5.html),
[`putfield`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html),
and [`pop`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html);
official CLDC 1.1 [`Throwable`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Throwable.html),
[`Exception`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Exception.html),
[`RuntimeException`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/RuntimeException.html),
and [`NullPointerException`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/NullPointerException.html).
These historical API and JVM sources do not resolve final CLDC text or
specification-use terms; no certification or rights clearance is claimed.

## W20 bounded explicit monitors

Scheduler preparation admits explicit `monitorenter` and `monitorexit` over
the one shared guest heap. Each object ID has one logical owner, checked
`u32` reentry count, and FIFO entry queue. Reentry increments the count;
contended entry leaves the reference and PC unchanged and blocks that context.
When exit releases the count to zero, all queued contexts become Ready in
queue order and retry the original instruction. This deterministic wake-and-
retry policy does not hand off ownership or claim Java FIFO acquisition
fairness. Singleton reference preparation rejects monitor bytecodes, and
`ACC_SYNCHRONIZED`, `wait`/`notify`, class monitors, timers, and Thread APIs
remain unsupported.

Null monitor operands dispatch a guest NPE; non-owner `monitorexit` dispatches
a guest `IllegalMonitorStateException`, both through the fixed exception
hierarchy. During exception unwinding, guest handlers must execute the explicit
monitor cleanup; ordinary `monitorexit` also releases monitors on normal paths.
The reviewed historical JVMS clauses do not establish a general disposition of
explicit monitors at thread termination, so this slice makes a bounded project
choice: a root return or genuinely uncaught exception while holding a monitor
fails globally as `UnsupportedMonitorTermination` before changing the
instruction, frames, heap, statics, monitor table, or peer state. A caught
exception may run cleanup handlers, and an inner helper may return while its
caller still owns a monitor. `u32` reentry overflow and the bounded entry-queue
resource limit are structured global execution failures, not guest errors.

Version-7 scheduler images preserve monitor owner/count/entry order and the
matching per-context blocked cause. Restore validates the monitor/object
identity, live owner, unique queue membership, blocked frame at its pending
`monitorenter`, and intact reference operand before commit. If every live
context is blocked and there is no Ready entry, the scheduler reports a
checkpointable `Quiescent` state rather than completion or a spin. Images from
versions 1–6 are incompatible. JVMS Second Edition chapter 6 defines the
explicit monitor instructions; these project queue and terminal policies do
not resolve final CLDC text, the CLDC memory-model crosswalk, or use rights.

## W21 bounded closed class bundle

The byte-based bundle preparers accept one to 64 class files in the parser's
legacy version range: 45.x or 46.0, 47.0, or 48.0 (minor 0 for majors 46–48),
bounded to 512 KiB total, with one static `()I` root for the singleton machine
or two to 64 ordered static `()I` roots for the scheduler. Class bytes are
canonicalized by internal class name. The complete class set and each qualified
root `(class, name, descriptor)` bind the v7 image. This is one
caller-supplied closed environment. Missing or unsupported reachable
dependencies fail preparation. The package entry points use the same
[bounded class initialization](#local-class-initialization) rules.

This range follows the class-file version admission recorded for CLDC 1.1
§5.3.1 in the [specification map](specification-map.md#g1-parser-traceability-implementation-scope-not-verification),
and is applied independently to each class, so a bundle may mix admitted
versions.

The closed bundle admits public and package-private application class and
interface declarations. All supplied application classes share one definition
context; VM-provided bootstrap/library classes use another. Runtime-package
equality requires both this context and the package name
([JVMS Second Edition §5.3](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html)).
An application class named java/io/... therefore gains no package privilege
over VM library fields. This is a bounded identity/access model, without a
ClassLoader API or general loading.

Class references and direct superclass/superinterface edges must be accessible
to the referencing class: the target is public or in the same runtime package.
The host-selected root class and callback receiver class must remain public.
Field access includes package-private declarations when the caller and the
declaring class share a runtime package. This check applies after field
resolution, even when the symbolic owner is a different class. Following JVMS
Second Edition §§4.5, 5.4.4 and 6.5, preparation rejects conflicting visibility
bits, simultaneous `final` and `volatile`, and writes to a `final` field
from a class other than the one that declares it.
When an accessible symbolic class inherits a public member from a
package-private declaration, member resolution uses that symbolic class and
does not separately require the declaring class to be public.

The closed-bundle field subset includes `boolean` (`Z`). Boolean instance
and static fields start at `false` and use int operands per
[JVMS Second Edition §3.3.4](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html)
and the legacy [field instructions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html).
Stores keep the low bit, the explicit rule in
[JVMS SE 17 §6.5](https://docs.oracle.com/javase/specs/jvms/se17/html/jvms-6.html#jvms-6.5.putfield).
Checkpoint validation rejects other stored representations before restore.
Bundled methods also admit boolean parameters and results as single-word int
operands, retaining the exact `Z` descriptor when resolving calls.
[JVMS Second Edition `ireturn`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)

The closed bundle initializes static fields from `ConstantValue` for the
admitted `I`, `Z`, `J`, `F`, `D`, and `Ljava/lang/String;` descriptors. The
fixed-width attribute must occur at most once per field and reference the
matching constant-pool kind. A well-formed instance-field attribute has no
effect. String values resolve through the bundle's canonical literal table
and are assigned before the declaring class's `<clinit>` runs. This follows
[JVMS Second Edition §4.7.2](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html),
which orders assignment before `<clinit>`, and
[§5.1](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html),
which requires identical literals and `String.intern()` to share identity.

Scalar `float` (`F`) fields, parameters and returns use one stack or local
word and preserve IEEE 754 binary32 bits. Fields default to positive zero.
Typed execution admits float constants and local accesses, arithmetic,
comparisons, and conversions between float and int or long. Arithmetic
uses the standard value set from
[JVMS Second Edition §§3.3.2 and 3.8](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html).
Kilox canonicalizes NaNs produced by arithmetic for reproducible state.
Recovery preserves stored bits and uses runtime profiles 21 (standalone)
and 34 (scheduler) to gate the float value tag.

Scalar `double` (`D`) uses IEEE 754 binary64 and two guest words in
locals, argument lists and operand stacks. The typed paths support
`dconst`, double constants through `ldc2_w`, double loads and stores,
arithmetic, both NaN comparison variants, narrowing and widening
conversions, and `dreturn`. Double and long share the verifier's
two-word layout rules and retain distinct types. A write to either word
invalidates the corresponding old local. Arithmetic uses the standard
value set and canonicalizes generated NaNs. Constant, field and frame
storage preserve raw bits, including signed zero. Standalone profile 28
and scheduler profile 41 gate the double wire value. Float and double
arrays remain outside this slice.
[JVMS Second Edition §§3.3.2 and 3.8](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html)
[JVMS Second Edition Chapter 6](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc3.html)

For prepared closed-bundle methods, the optional legacy `StackMap` can be
checked against the instruction-entry types inferred by the existing verifier.
Each supplied frame must name an instruction boundary in increasing order.
Initialized references are checked from inferred type to declared type. A
class reference can match an interface declaration under CLDC's historical
interface assignment rule. Arrays keep their array assignment rules. Null
matches reference declarations. Primitive categories, uninitialized
references and empty local slots still require the same verifier type.
Declared frames do not replace independently inferred state. The decoder
checks frame counts, word limits, class references and allocation offsets.
The layout follows the published CLDC typechecker appendix §2.1. The
[specification map](specification-map.md) records the historical edition gap.
Exception-handler edges preserve the locals at instruction entry and replace
the operand stack with the caught exception, following the published typechecker
appendix §3.2.5. Its exact identity with the final CLDC 1.1/1.1.1 text remains
unverified; see the specification map's N01 record.

A protected call may invoke an admitted guest constructor. The verifier still
rejects uninitialized local aliases in a protected range. On failure the
catching frame discards its operand stack, including any uninitialized
duplicates from a `new` expression. A guest object can remain observable if
one of its constructors already returned from its super call and published
`this`. When its last constructor unwinds, the VM leaves the object eligible
for use through an already-initialized reference, preserving its fields and
identity. The failed call never promotes an uninitialized caller alias.
Unreachable records remain eligible for collection. Checkpoints still require
a boundary without active constructor frames.

This path continues to infer the whole method independently of the supplied
frames. It admits the float and double type tags and rejects duplicate legacy
maps. Other bounded nested `Code` attributes are opaque metadata. In
particular, `StackMapTable` supplies no types to the legacy verifier. Full
CLDC preverification and historical error mapping remain outside the
experimental contract.
[January 2003 CLDC typechecker manuscript, §3.1.1](https://www.researchgate.net/publication/242481956_CLDC_Byte_Code_Typechecker_Specification)
[JVMS Second Edition §4.7](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)

This path admits public and package-private guest classes and abstract
interfaces, superclass chains, supported inherited and hidden instance/static
fields, stepped constructors with supported scalar/reference arguments,
cross-class static calls, virtual calls, private same-class calls, superclass
calls, and interface calls through `invokeinterface`. Instance field access
checks the receiver against the symbolic owner and uses the declaring owner's
field slot. Superclass calls resolve the symbolic method before applying
`ACC_SUPER` selection, following JVMS Second Edition §4.8.2 and chapter 6
(`invokespecial`).

Protected field declarations are admitted in closed bundles. Across runtime
packages, access must originate in a subclass of the declaring class. The
instance receiver must also be an instance of the accessing class or one of
its subclasses. The verifier and runtime both enforce that receiver
constraint. See JVMS Second Edition
[§4.5 and §4.8.2](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html).

Scalar `byte`, `short`, and `char` fields use `int` operands as described
by [JVMS Second Edition field instructions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc11.html).
Kilox canonicalizes field writes and integer `ConstantValue` initializers
to the declared width, then sign-extends `byte` and `short` and zero-extends
`char`. Restore requires the same canonical representation.

Constructor descriptors must return void and resolve to the exact declaration
in the symbolic owner; constructors are not inherited, and a missing overload
cannot fall back to a bootstrap no-argument constructor. A long argument uses
one logical operand and two local words, like ordinary typed calls.
A constructor may delegate through `this(...)` or its direct superclass.
A package-private constructor requires the same runtime package as the caller.
A private constructor requires the caller to be its declaring class. A
protected constructor can initialize a new allocation when the caller and
declaration share a runtime package. Across runtime packages it requires an
uninitialized `this` in a legal delegation call under [JVMS Second Edition
§5.4.4](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html).
The symbolic relationship and receiver token are both checked. Delegation
initializes the caller's `this`, while allocation-site aliases become usable
only when the outermost constructor returns. A Throwable's creation trace is
captured once at the outermost invocation, across same-class and super calls.
These rules follow JVMS Second Edition [§4.8.2 and §4.9.4](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)
and [`invokespecial`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html).

Constructor launch still requires a public no-argument entry. The existing
frame/local/heap limits apply. Snapshots of active constructor frames remain
unsupported. Protected calls to guest constructors follow the exceptional
unwinding rules above. Bootstrap constructor calls in protected ranges remain
limited to the explicitly admitted library paths.

Virtual dispatch uses the completed receiver's actual class; interface calls
also check that actual class at runtime. A reference join uses its common
superclass; where that fact cannot establish interface compatibility, the
runtime checks actual class compatibility before an interface-typed call,
field store, or return. This bounded typed analysis is not a CLDC verifier.

A resolved virtual or interface call can have an empty dispatch table when
the closed bundle contains no legal concrete receiver class. Preparation
still verifies the declared receiver, argument and result types. A null
receiver throws `NullPointerException` at the invocation PC. An original
[fixture](../tests/empty_dispatch_tests.rs) catches both forms and restores
their creation traces in a fresh process. [JVMS Second Edition §5.4.3](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html)

The scheduler bundle and headless JAR entry points share the W20 explicit
monitor instructions and queue rules. A host request can suspend a monitor
owner, so competing contexts stay blocked until ordinary guest execution
releases the monitor. The singleton bundle entry point excludes these
instructions.

Guest calls admit public methods, private methods declared in the caller,
protected methods accessible from the caller's runtime package or class
hierarchy, and package-private methods declared in the caller's runtime
package. The check uses the declaring class found by resolution. When
`invokevirtual` resolves a package-private method, the search for an override
continues past same-signature declarations in other runtime packages. The
accessible declaration may itself be abstract. Cross-package protected
instance calls still require a receiver compatible with the symbolic owner
and the caller. The host separately admits public and protected callback roots.
[JVMS Second Edition §5.4.4](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html)
[JVMS Second Edition §§4.8.2 and 4.9.1](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)

Interface default/static methods, general linkage errors and their timing,
and arbitrary native hooks remain outside this slice.
A non-implementing interface receiver or
unavailable/abstract call target stops atomically with an explicit execution
failure; no Java linkage error is fabricated. Legacy one-class preparers keep
their existing admission boundaries. Ordinary private and superclass calls may
appear in protected ranges.

Objects store their actual class and the full declaring-owner field layout;
hidden fields and same-named static fields remain distinct. The one heap,
static store, interpreter, and scheduler serve every class and root. Instance
frames retain an immutable invocation receiver independently of local slot 0.
This identity supports constructor alias completion, ordinary instance-call
validation, Throwable creation traces, and v7 restore validation even when
guest bytecode overwrites local 0. Checkpoints bind every exact class file and
ordered qualified roots, and validate dynamic object layout, typed references,
instance frames and caller prefixes before commit.

Fixtures and bounded execution/snapshot tests are recorded in
[`tests/fixtures/README.md`](../tests/fixtures/README.md). These observations
cover the closed-bundle execution described here. See the
[project status](project-status.md) for later integration and conformance limits.

### Operand stack permutations

The typed executor supports `pop`, `pop2`, `dup`, `dup_x1`, `dup_x2`,
`dup2`, `dup2_x1`, `dup2_x2`, and `swap`. Duplication and insertion each
operate on whole one- or two-word operand groups. A long or double stays one
value in a two-word group. The type check rejects a split value, missing
operands, and use beyond the method's declared stack size. Copied references
retain their identity, including the allocation-site identity of uninitialized
references. The checkpoint format stores the resulting typed operands in order.
An original fixture suspends after `dup2_x2` with a long and array reference
still on the operand stack and finishes the store in a fresh process.
[JVMS Second Edition dup family](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc3.html)
[JVMS Second Edition swap](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc13.html)

### Local class initialization

The closed-bundle and MIDlet entry points run an admitted guest `<clinit>()V`
before first active use. The launcher initializes the entry class before a
static root or the MIDlet constructor begins. The instructions `new`,
`getstatic`, `putstatic` and `invokestatic` trigger initialization before
allocating a new object or consuming operands. Static member access triggers
the resolved declaring type. Interface field lookup follows the declared
interfaces before the superclass. Interface fields may be public static final,
with writes confined to the declaring initializer.

A class initializes its superclass first, then installs its primitive
`ConstantValue` fields and runs its reachable body. An interface initializes
independently of its superinterfaces. Initializers may call back into their
own type on the same thread and observe the values assigned so far. A different
thread waits at its triggering instruction and resumes after the owner succeeds
or throws. Successful classes initialize once. An escaping `Error` propagates
to the triggering caller. Following the CLDC 1.1 section 4.2 error substitution
rule, Kilox maps an escaping non-Error to `java.lang.Error`, the available
superclass of `ExceptionInInitializerError`. Later active use of the erroneous
class throws `NoClassDefFoundError`. Kilox also marks an initializer erroneous
when the host terminates its suspended session request and releases its waiters.
[JVMS Second Edition sections 5.4.3.2 and 5.5](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html)
[JVMS Second Edition section 2.17.5 initialization procedure](https://docs.oracle.com/javase/specs/jvms/se6/html/Concepts.doc.html)

Initializer frames and class status use core runtime encoding 34 or scheduler
runtime encoding 47. Restore checks the activating instruction and the
ownership of every initializing class before committing state. A packaged
fixture restores an initializer suspended in `Thread.sleep` while a second
thread is waiting. It checks both classes that initialized successfully and
classes that failed on later use. The existing ban on checkpoints during
MIDlet construction still applies, including its pre-constructor initialization.
The initializer body must fit the current linking and opcode subset. Static
String `ConstantValue` fields use the same bounded initializer path and the
canonical literal table described above.

### Explicit roots from package bytes

The JAR entry points apply the bounded [package reader](architecture.md#package-bytes)
to caller-owned bytes and select every exact `.class` file. Each path stem
must byte-match the class file's slash-separated internal name. Class count
and combined source limits are checked before each payload is read.
Preparation then validates and canonicalizes the exact class bytes.

MIDlet preparation accepts up to 2,048 classes and 4 MiB of uncompressed
class bytes. Its tables allow 8,192 fields including registered bootstrap
fields, 16,384 application method declarations and 16,384 reached application
methods. The 64-class and 512 KiB limits apply to the other bundle entry
points. Hierarchy validation visits declarations in parent-first order and
rejects cycles before linking.

A MIDlet method may have up to 16,384 bytecode bytes when its declared frame
fits the verification budget. Verification retains an abstract frame per
instruction, so preparation charges code length times one plus declared
operand and local slots. The limit equals the worst-case cost of a 4,096-byte
method with 64 operand slots and 512 locals. Other bundle modes retain their
4,096-byte code limit. These are host resource bounds. The classfile format
allows up to 65,535 code bytes under [JVMS Second Edition §4.8.1](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html).

A v7 image binds the canonical class bytes and ordered qualified roots.
Different ZIP compression and entry order therefore preserve execution
identity. Other package entries are outside that identity because this mode
only exposes class execution. Resource access, manifest and JAD selection,
and MIDlet lifecycle require separate runtime integration.

### Local MIDlet bootstrap

`HeadlessSession::new_for_midlet` selects one concrete subclass of
`javax.microedition.midlet.MIDlet`, runs its public no-argument constructor,
and prepares `startApp()V`, `pauseApp()V` and `destroyApp(Z)V` for explicit
host activation. This optional bootstrap class has a protected no-argument
constructor and three protected abstract declarations. Its constructor calls
the VM-owned Object constructor using the existing uninitialized-receiver
rules. Other preparation modes retain their bootstrap environment.

A MIDlet-mode bundle that contains an exact Class constant for
`javax/microedition/midlet/MIDletStateChangeException` also prepares that
optional public Exception subclass and its public no-argument constructor.
The VM-owned constructor chains to Exception. Bundles without that reference
retain their earlier bootstrap and method IDs. Inherited `getMessage()` returns
null. The String constructor remains unbound. The class and
constructor basis is the MIDP 2.0
[MIDletStateChangeException API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDletStateChangeException.html).

In this mode, application definitions under `java/` or `javax/` fail
preparation. Reachable guest allocation of a MIDlet subtype also fails
preparation as an unsupported operation. This bounded rejection does not
implement the API's guest security-exception behavior. Remaining MIDlet APIs
are unavailable; an unsupported reachable call fails explicitly. The three
hooks are ordinary budgeted guest frames, with checkpointing available after
successful construction. The low-level session does not order lifecycle
requests; the [local lifecycle controller](wp05-concurrency-contract.md#local-midlet-lifecycle-controller)
adds that behavior and supplies notification state.

The bootstrap MIDlet declares public final `notifyPaused()V`,
`notifyDestroyed()V` and `resumeRequest()V`. Resolved virtual and superclass
calls lower to typed void intrinsics, retaining the symbolic receiver
constraint. The operation validates the sole constructor-launched MIDlet
receiver and delivers null as a guest NPE before requiring an AMS context.
A raw low-level session without that context fails explicitly before
consuming the call's operand or PC. `MidletRuntime` supplies the owned
lifecycle borrow; no Java placeholder bodies or host handles are involved.
Overriding the final declarations fails admission. Interface dispatch to
these bootstrap declarations remains outside the supported invocation subset.

The interface and namespace basis is the MIDP 2.0
[MIDlet API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
and [package contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/package-summary.html).
The original compile-only API stub is excluded from application fixtures.
Publication remains subject to the [implementation-use review](https://github.com/H3nb/Kilox/issues/43).

## Widened local instructions

Typed execution admits `wide` forms of int, long, float, double and
reference loads and stores, and `iinc`. Preparation reads the local index
as unsigned big-endian 16-bit and the widened increment as signed
big-endian 16-bit. It lowers them to the same local operations used by the
narrow encodings, including category-2 slot checks and 32-bit wrapping for
`iinc`. The prefix marks the instruction boundary. Branches and exception
handlers cannot enter the operands. Subroutine
bytecodes, including wide `ret`, remain outside the admitted subset.
[JVMS Second Edition, wide](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc15.html)

The typed per-frame limit is 512 locals. Argument slots and the early
int-only preparation path retain their 64-slot limits. Standalone and
scheduler checkpoints already encode local counts and PCs as 16-bit
values and validate each frame against the prepared method. An original
fixture restores local 300 before the second widened increment in a
fresh process through both checkpoint paths.
[Wide local tests](../tests/wide_local_tests.rs)

## Local primitive-array execution subset

The unpublished typed reference and closed-bundle paths admit all eight
primitive array kinds for fields, parameters and return values. Arrays share
the ordinary VM-owned ObjectId namespace. Allocation sets every element to
its default zero value.
References preserve identity through locals, fields, calls and checkpoints.
They are assignable to their exact array type and Object. Array interfaces
remain outside this subset. Ordinary `new` and subclassing cannot create
an array.

The executable operations include `newarray` atypes 4 through 11 and
`arraylength`, plus each primitive element's load and store instructions.
Byte stores retain the low eight bits. Byte loads
and `i2b` sign-extend to int. On a boolean array `bastore` stores the low
bit and `baload` yields 0 or 1. Char stores retain the low 16 bits even without
a preceding `i2c`. Char loads zero-extend to int. A char payload contains
unsigned 16-bit units, including isolated surrogates, without Rust Unicode
scalar validation. Short stores retain the low 16 bits and loads sign-extend.
Long and double operations use category-2 stack operands. Float and double
arrays store the same binary32 and binary64 representations as scalar values.
Null access throws NullPointerException before checking the index. Negative sizes throw
NegativeArraySizeException; negative or past-end indexes throw
ArrayIndexOutOfBoundsException. The latter extends IndexOutOfBoundsException,
which extends RuntimeException. NegativeArraySizeException extends
RuntimeException. Existing handler dispatch and creation traces apply;
constructors and messages for the three added exception classes are not bound.
Unsupported array kinds and mixed-kind operands fail preparation explicitly.

Normative inputs are JVMS Second Edition chapter 6 instruction definitions
([newarray](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc10.html),
[arraylength](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html),
[byte operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc1.html),
[char operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc2.html),
[short operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc13.html),
[long operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html),
[float operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc4.html),
[double operations](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc3.html),
[int operations and i2b](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html))
and the Oracle-hosted CLDC 1.1
[ArrayIndexOutOfBoundsException hierarchy](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ArrayIndexOutOfBoundsException.html).
Implementation-specific boolean-storage notes on those instruction pages are
excluded from the design. The final CLDC clauses and specification-use basis
remain unresolved under the existing publication gate.

The default heap bounds each array to 1,048,576 elements and the combined
array payload to 4 MiB, within the 64-record heap. The expanded MIDlet heap
allows 256 records and lets a single byte array use the existing 4 MiB array
budget. The element limit remains unchanged for other kinds. Char and short
elements are charged two bytes, int and float four bytes, long and double
eight bytes, and byte and boolean one byte. A 240 by 320 int
pixel buffer fits. Exceeding either array bound reports ArrayLimitExceeded.
Allocation failure reports AllocationFailed. These are terminal host resource
failures, not guest negative-size or OutOfMemoryError behavior. The failed
instruction preserves PC, operands and heap contents. Read-only Rust array
views borrow that heap; they neither inject guest references nor expose a
general native writeback mechanism. This increment supplies storage for
future graphics/resource bindings, not those guest APIs themselves.

Checkpoints encode `boolean[]` elements as bytes 0 and 1 and reject other
values before committing the heap. The capability uses standalone profile 25
and scheduler profile 38. The ChoiceGroup fixture captures boolean arrays
in its scheduler profile 39 checkpoint.

The short-array record stores big-endian signed elements. Standalone runtime
profile 31 and scheduler profile 44 admit the record when the program uses
`short[]`. An original MIDP 2.1 fixture restores a nested copy helper with
its arrays live and verifies signed values, overlap, invalid cross-kind copy,
and aliasing when the MIDlet pauses after recovery.

Long, float, and double array records use standalone profile 32 and scheduler
profile 45. Checkpoints keep all element bits, including signed zeros, and
validate payload size before allocation. An original MIDP 2.1 fixture
restores a call holding long and double arguments loaded from arrays and
verifies overlapping copies, NaN, subnormal values and signed zero.

## Local System.arraycopy and wider calls

The typed single-class and closed-bundle preparers bind exact `invokestatic`
`java/lang/System.arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V` to a
synchronous heap operation. No guest System class or native pointer is created.
Guest definitions of `java/lang/System` are rejected in both preparers so
application bytecode cannot shadow the intrinsic owner. Other System methods
and general class-library/native binding remain unsupported.

Null operands raise NullPointerException first. Non-array objects, distinct
primitive array kinds, or a primitive/reference mismatch then raise
ArrayStoreException. After those checks, invalid offsets or lengths raise
IndexOutOfBoundsException. These failures leave the destination intact.
Empty copies still validate kinds and ranges. An offset at the array length
is valid for zero elements. Overlapping self-copy preserves the original
source elements.

Copies between reference arrays preserve the element identities. When the
source component type is wider than or unrelated to the destination
component type, the VM checks the source elements against the destination
type. It copies the compatible prefix and raises ArrayStoreException at the
first incompatible element. A copy consumes one guest instruction and
allocates no second guest array. ArrayStoreException constructors and messages
remain outside this slice.

The behavior basis is the Oracle-hosted CLDC 1.1
[System.arraycopy contract](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html)
and [ArrayStoreException hierarchy](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ArrayStoreException.html).
The [existing specification-use restriction](licensing-and-provenance.md)
remains unresolved; this is unpublished original local evidence.

Typed helper signatures now use the existing 64-local-word frame budget
instead of a separate three-parameter limit. Each long consumes two local
words, and instance invocation also needs its receiver word. Caller stack
and callee local budgets still apply. The normative word-count model is
[JVMS Second Edition §4.3.3](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html);
64 is the smaller host resource policy, not the JVM's 255-word limit.
Static, virtual and interface calls retain order, aliases and category-2
slots through explicit frames and restore. The project-private SessionService
interface still has its own three-int limit; it is not a replacement for
standard LCDUI signatures.

## Local offscreen LCDUI execution

The [graphics binding contract](graphics-lcdui-contract.md#bounded-guest-imagegraphics-binding)
owns the exact Image/Graphics method subset, mutability, targets, resource
limits and guest/host errors. Native factory results are completed heap
references, not uninitialized Java constructor frames. The existing typed
frame/call verifier checks every intrinsic argument and result, and guest
platform-class definitions or constructors cannot replace these bindings.
No image/screen object lives in an untracked host handle table.

Typed paths also admit ldc/ldc_w for CONSTANT_Integer, so original ARGB literals
and ordinary integer constants need no arithmetic construction workaround.
The index widths and pushed int behavior follow
[JVMS Second Edition chapter 6](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html).
Legal float/string ldc categories remain explicitly unsupported; bad indexes
and incompatible pool-entry kinds fail before execution. The legacy
integer-only preparer keeps its previous opcode exclusions. These additions do not establish a complete
class library, CLDC verifier or MIDP acceptance. The bounded Canvas/display
increment is defined in the [graphics contract](graphics-lcdui-contract.md#bounded-canvasdisplay-controller).

## Explicit heap identities

The local heap stores a nonzero `ObjectId(u64)` in every record. Records remain
ordered by identity, and reference lookup resolves that identity rather than
subtracting one to obtain a storage offset. A focused lookup test removes an
earlier record while retaining the same identities for the remaining records.
Frames, fields, monitor lookup, Image targets and screen leases use this
identity resolution. Host handles still add a separate VM-timeline scope and
remain non-rooting.

The local collector reclaims unreachable records at allocation pressure (and,
for the String and byte-output capabilities below, at incomplete-record cleanup boundaries), retaining
at most 64 live records in the default profile or 256 in the expanded MIDlet
profile. The independent 4 MiB array and image payload budgets also apply.
These are host limits for this runtime.
Automatic reclamation follows JVMS Second Edition
[§3.5.3](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html);
the marking algorithm and collection timing are independently chosen.

Automatic collection is an explicit `GarbageCollected { objects }` step before retrying
an allocation-capable instruction or issuing a screen Graphics record. It
executes no guest instruction, leaves PCs, scheduler quantum and virtual time
unchanged, and consumes one bounded run-loop work unit. Pause prevents this
transition. Planning validates referenced IDs and reserves bounded marking
storage before mutation; applying a successful plan is non-fallible. A full
live heap still reports `ObjectLimitExceeded` without changing the failing
instruction's frames, heap or allocation counter. Payload and host allocation
failures retain their explicit existing errors rather than claiming complete
Java `OutOfMemoryError` behavior.

CLDC `System.gc()` runs the same collector directly within the guest call.
It traces the complete root set even when the heap is below its limits.
The call consumes a regular instruction budget unit and returns void.
The scheduler retains the other contexts and monitor roots while the call
runs. A checkpoint before the call resumes the collection at the same PC.
[CLDC 1.1 System.gc](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html#gc())

Roots include every context's frames and immutable invocation receiver,
including references in verifier-unusable locals, static fields, the launched
receiver, uncaught outcomes, blocked monitor references and owned/queued
monitors. UI Display/current/pending selections and active Canvas/Graphics
leases are roots. Traversal follows instance fields, Display's MIDlet and
Graphics image/screen targets. The Canvas metadata registry is weak and is
pruned with collected records. Monitor storage moves with its retained object.
Host inspection handles do not root objects; collecting their target expires
them without changing the timeline scope.

A durable monotonic next-ID counter starts at 1 and advances only when an
allocation commits. Collection never recycles IDs. Counter exhaustion fails
explicitly instead of wrapping. Checkpoints preserve this counter and sparse
identities through the [explicit-ID profile](wp04-host-feasibility-contract.md#explicit-heap-identities-and-collection).
Original fixtures exercise cyclic garbage, alias/array/long preservation,
payload pressure, a fully reachable heap, repeated painting, and timer/paint
continuations restored in different processes. This remains an unpublished
execution experiment; it does not add weak-reference/finalizer APIs or clear
the specification-use gate.


## Guest String execution

The local typed reference and closed-bundle experiments bind final bootstrap
java/lang/String. The [library coverage](cldc-library-coverage.md#local-utf-16-string-binding-and-backend)
owns the exact constructor/member subset and primary API links. Literal
CONSTANT_String derivation follows [JVMS Second Edition section 5.1](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html):
ldc and ldc_w return canonical instances by original UTF-16 contents, including
when explicit intern precedes the first literal load. Preparing a program
allocates no guest String; launch construction still reserves ID 1 first.
Strings have immutable VM-owned code units and a persisted canonical-membership
flag. Canonical records are strong roots, with unique canonical contents.
Monotonic IDs and the 64-live-record heap bound continue to apply. String
payloads have a separate 1 MiB aggregate byte limit; allocation checks precede
payload installation and exhaustion is host StringLimitExceeded. Each char
unit is charged two bytes; no Rust Unicode scalar normalization is performed.

Trusted String constructor wrappers execute Object's partial constructor and
then copy validated input units before normal constructor completion. They may
be called from protected exception ranges; the existing verifier still rejects
uninitialized references in protected locals. Other guest constructor-handler
admission is unchanged. Null/range String faults use existing catchable
NullPointerException/IndexOutOfBoundsException identities with creation-time
traces, including the linked terminal String initialization frame. The
`charAt` result adapter admits chars for the supported String calls.

For prepared String-capable programs, an incomplete heap record also requests
the shared collection plan at an instruction boundary. That plan traces all
core/scheduler frames, statics, intern records, owned monitors and UI roots;
only unreachable objects are removed. This clears abandoned constructor
records after caught faults without completing them or discarding live aliases.
It may also reclaim other unreachable records. A collection step leaves the
fault-continuation PC, scheduler quantum and virtual time unchanged; pause
prevents the step. Active/live incomplete records remain roots and snapshots
remain UnsupportedState during active construction. Programs without String or byte-output capability retain
the previous pressure-only policy and checkpoint profiles.

General linking, unrestricted class initialization, Object/Class methods,
String-message exception APIs, character encodings and CLDC verification
remain outside this slice. Original guest fixtures and staged restore tests
are described by [testing](../tests/fixtures/README.md#cldc-string-guest-fixture)
and the String `ConstantValue` fixture section below it.

## Memory-only guest byte output

Closed-bundle preparation binds the limited OutputStream/ByteArrayOutputStream
surface listed in [library coverage](cldc-library-coverage.md#memory-only-byte-array-output).
The stream is an ordinary instance: protected buf:[B and count:I are the sole
authoritative state, inherited by application subclasses. These two fields count
within the active bundle's field budget and are registered only
when the prepared bundle needs this capability. Non-IO field identities and
profiles remain unchanged. Protected access resolves the declaring class, then
checks the caller and the receiver separately from the symbolic Fieldref owner
([JVMS Second Edition §5.4.4](https://docs.oracle.com/javase/specs/jvms/se6/html/ConstantPool.doc.html)
and [§4.8.2](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)).

OutputStream.write(byte[]) delegates virtually to write(byte[],int,int).
Its default range implementation checks source/range before an ordinary VM
loop which rereads each current source byte and virtually calls write(int).
The loop's locals, PC and selected guest frames are recoverable state; a guest
override may mutate the source or throw after a partial transfer. Native BAOS
operations run only after normal target selection, including invokespecial;
no symbolic-owner fast path bypasses an override.

BAOS initialization, copy and growth validate resource budgets before installing
payloads. Growth atomically installs a fresh byte-array identity and count;
old aliases keep their bytes. Copies have fresh identities even when empty.
Native writes/copies are atomic VM instructions, with full-root collection at
the preceding instruction boundary. Caught trusted BAOS constructor failures
use the same orphan cleanup policy as String; live construction remains
unsnapshotable. Default write loops have normal creation-time fault traces.

Snapshot validation enforces field types and references, not a global
count<=buf.length or non-null-buf invariant: subclasses may suspend between
two putfields. size returns raw count and reset only writes zero. Copy/write
on inconsistent protected storage currently stops explicitly with host
UnsupportedClassOperation; it does not clamp or repair guest state. This is
an experimental limitation rather than a Java exception-timing claim.
The capability uses runtime semantics 18 (core) and 29 (scheduler), composed
with the existing bounded heap formats and explicit-ID profile. It introduces
no host IO, close/flush policy, encodings, general IOException identities or
class initialization. Specification-use/publication restrictions remain open.

## Local reference-array execution

The closed-bundle preparer resolves reference arrays whose component class,
interface or array belongs to its class environment. Fields,
parameters, results, array class constants and `anewarray` use the same
component identity. The older typed single-class path admits `Object[]`.
New arrays start with null elements. `aaload` yields the verified component
type, and `checkcast`, `instanceof` and assignments apply component
covariance. `aastore` accepts null or a value assignable to the actual
array component type, raising ArrayStoreException on an incompatible store.
The published [CLDC typechecker appendix §3.3.5](https://docs.oracle.com/javame/8.0/api/cldc/api/Appendix1-verifier.pdf)
provides the covariance crosswalk.

Closed bundles resolve nested descriptors over supported primitive leaves
and known reference types. `anewarray` allocates an outer array of null
references. `multianewarray` checks every requested length for negative
values, including lengths after zero. It then creates only the requested
dimensions and leaves unallocated child rows null. The VM preflights the
total number of objects and array bytes and commits the entire tree as one
instruction. Each row has its own durable identity. Collection can reclaim
unreachable records before allocation. This follows JVMS Second Edition
[`multianewarray`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc9.html#multianewarray).

Null and bounds faults follow the existing array path: null access dispatches
NullPointerException, and a negative or past-end index dispatches
ArrayIndexOutOfBoundsException before any store. Negative lengths dispatch
NegativeArraySizeException. Existing handlers can catch these supported
faults. Each reference element is charged eight bytes to the existing 4 MiB
aggregate array payload limit, and arrays share the existing per-array and
64-live-object limits. This host accounting is not a Java ME heap-size promise.

The collector follows each non-null ObjectId held by a live reference array,
so elements remain reachable through array roots in frames, fields and other
arrays. The checkpoint stores ordered element identities and validates each
non-null element against the recorded component type before commit. Typed
array programs use runtime profiles 22 (standalone) and 35 (scheduler).
These bind array identities to the ordered component table reconstructed
from the exact bundle. Existing `Object[]` tags and runtime profile selection
for programs using the original array subset remain compatible.
Nested types append to the ordered table under its 4,096-type limit. The
bundle's class-byte limit also caps the sum of newly derived array descriptor
lengths. Nested types use the same reference-array records and preserve row
aliases. A packaged MIDP 2.1 fixture restores a sparse byte cube, aliased
short rows, and an opaque boolean matrix after a collection and a caught
negative-size fault.

The independently authored in-Rust bytecode probes start from the
provenance-recorded `ReferenceIdentity.class` constant pool and replace only
its selected method code with generated `Object[]` instructions. They check
the null default, alias identity, overlap-safe `System.arraycopy` identity,
collection of unrelated objects while an array retains its element, and a
fresh-process checkpoint/restore with the array and element live. The fixture
lacks CLDC legacy `StackMap` data and this does not establish Vector execution,
full CLDC verification, MIDlet compatibility, or Java certification.
The original `TypedReferenceArrayProof` also exercises `String[]` and
`TypedReferenceArrayProof[]` through a separate-process restore, covariant
stores, casts and a partial `System.arraycopy` failure.

The opcode behavior follows the JVMS Second Edition chapter 6 definitions for
[`anewarray`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#anewarray),
[`aaload`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#aaload),
[`aastore`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#aastore),
and [`arraylength`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc.html#arraylength).
The public Oracle-hosted [CLDC 1.1 Vector API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Vector.html)
records its `Object[]` element-storage interface, which explains the ordinary
collection usefulness of this exact type. No Vector methods are implemented
by this increment. Applicable final CLDC verification and implementation-use
terms remain unresolved under [implementation-use review](https://github.com/H3nb/Kilox/issues/43);
this local experiment does not close that boundary.
