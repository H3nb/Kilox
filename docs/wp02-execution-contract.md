# WP02: bounded integer execution proof

**Status:** [PR #3](https://github.com/H3nb/J2ME-VM/pull/3),
[PR #16](https://github.com/H3nb/J2ME-VM/pull/16), and bounded invocation
[PR #23](https://github.com/H3nb/J2ME-VM/pull/23) integrated; **partial G2
proof only**. The relevant technical baseline is the
[JVMS Second Edition](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)
(§§3.6, 4.7.3, 4.9 and chapter 6 instruction definitions).
Version-specific CLDC `StackMap` verification, linking and resolution are
**not** implemented; see [N01 evidence grades](specification-map.md).

The first sections below describe the **legacy single-method** `IntProgram::prepare` path. W7's invocation-aware `prepare_with_calls` and its additional supported opcode, frame, and admission rules are specified separately in the final section. Statements below that exclude invocation apply only to the legacy path.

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
successor; a reachable abrupt exit satisfies termination without an invented
normal return.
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
