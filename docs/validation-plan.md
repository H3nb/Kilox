# Experiment plan and acceptance gates

**Rule:** Every milestone needs executable evidence and negative tests. Do not expand scope until its core feasibility question has been answered. If fundamentally unworkable, write a short conclusion and stop rather than stacking workarounds.

The [project plan](project-plan.md) owns requirements, work packages and change
control; [project status](project-status.md) owns the dated handoff. A failed
experiment first calls for rework or a narrower scope. A recommendation to stop
the project requires a demonstrated fundamental conflict and a preserved
resumption record; it is not an automatic consequence of a failed test.
G0–G7 identifiers are retained. G3H, G6R and G6C below are additional required proofs
for the proposed recovery-focused baseline, not renumbered existing gates.

| Gate | Experiment | Evidence required | Not proven by this gate |
| --- | --- | --- | --- |
| G0 — design & toolchain | Document VM/host boundary; build empty Rust lib on desktop | `cargo fmt`, `clippy`, `test` pass; specs and ownership explicit | VM functionality |
| G1 — class input | Parse original `.class` fixtures and bounded malformed inputs, reject invalid formats; select explicit opcode subset | Provenance-recorded original fixtures + malformed/truncated/overflow cases with precise errors | General CLDC compliance |
| G2 — execution | Execute a validated, explicit subset of arithmetic, branching, method calls, return and exceptions on owned frames; bounded step/inspect and breakpoint/exception stops | Clause-driven original fixtures; frame/PC inspection; reject unsupported or invalid execution; compatible Java runtime comparison only where appropriate | General CLDC verification or save states |
| G3 — single-thread checkpoint | Pause in a nontrivial call chain, save locals/stack/PC + heap, terminate process, restore in **new process**, continue | Two independent executions have matching final VM-visible values; invalid snapshots are rejected | Multithreaded game save state |
| G3H — early host feasibility | Suspend on a synthetic host request, checkpoint and restore its continuation; declare one unsupported resource | Controlled completion resumes once; stale/duplicate callbacks are rejected; unrecoverable checkpoint reports a reason; no native continuation leaks | Production media/network recovery |
| G4 — virtual concurrency | Add virtual threads, instruction-budget scheduling, monitor enter/exit, wait/notify, sleep, interrupt | Busy-loop fairness, blocked monitor, timeout and snapshot-while-blocked tests; no unresolved state leaks | All concurrency corner cases |
| G5 — runtime boundaries | Integrate necessary CLDC services with G4 threads and the G3H host lifecycle; explicit persistent/ephemeral resource policies | Concurrent blocked guest calls, virtual-clock completions, runtime roots, cancellation/cleanup and unsupported-resource rejection remain correct across checkpoint | Real MIDP compatibility |
| G6 — MIDP pilot | Original offline MIDlet/JAD, minimum lifecycle, selected UI input, mutable graphics and session-managed RMS | Cold launch, lifecycle pause/resume distinct from VM checkpoint, fresh-process session restore, storage consistency and resource accounting; explicit API exclusions | Broad J2ME game support or all media fidelity |
| G6R — rewind pilot | Bounded checkpoint history and controlled event replay; branch after rewinding | Matching state/observable trace, no duplicate external writes, coherent RMS branch, stale-event rejection and measured memory/latency | Live remote-server rollback or universal cross-platform replay |
| G6C — legacy compatibility | Stabilize the declared MIDP 1.0/2.0/2.1 contracts, including accepted maintenance differences; preserve G6/G6R behavior | Versioned API/behavior matrix, original fixtures, representative lawful workloads, profile admission/reporting, lifecycle/sharing evidence and no unresolved release-blocking defects in declared scope | All historical games, TCK certification or legacy-on-MIDP-3 compatibility |
| G7 — decision | Benchmark original JARs and lawful representative MIDlets; evaluate recovery/rewind overhead and future host options | Agreed target workloads/device budgets, compatibility matrix, performance/memory figures, maintenance estimate and go/rework/pause recommendation; no proprietary files in public CI | Automatic Android release or JIT approval |

## Required invariants for G3

1. Restored PCs refer to the correct validated bytecode and operand boundaries.
2. Object IDs, Java identity, static fields, and reference graph are preserved after restore.
3. New VM process never relies on a stale process pointer or system handle.
4. Snapshot contents are versioned, size-bounded, integrity-checked and incompatible inputs fail safely.
5. A paused execution and a restored execution given the same **controlled input events** have equivalent observable VM results.
6. A test must prove the old process ended before the new process started.

## Evidence expectations

The [profile study](profile-evolution.md) assigns E01–E07 experiments and N01–N05
normative deadlines. G2 includes instance-ownership evidence when mutable state
exists; G3H includes owner/timeline isolation. G6/G6C distinguish guest lifecycle
from VM control pause and test confirmed legacy sharing. Preserve these tests
when adding MIDP 3 later; two core instances are not MIDP 3 conformance.


Gate entry requires the preceding dependencies in the project plan, an explicit
behavioral scope, normative clauses for that scope, owned state, realistic
failure modes and a bounded experiment. G3H can use synthetic host requests;
it does not require a full CLDC/MIDP library or all G4 thread semantics.

Record pass, needs rework, blocked or not attempted, together with exact source
commit, fixture hashes, environment, commands, observed positive/negative
results, residual risks and reviewer identity. Link the evidence from project
status. Do not mark a gate passed from a PR description or another agent's
summary alone. A partial implementation PR is not a whole-gate pass.

For G3/G3H, compare continuation traces as well as final values and test failure
atomicity. For G6, inject a resource-recreation failure and check both prior VM
and managed storage remain intact; test ordinary RMS persistence separately
from rewind. For G6R, replay from multiple retained checkpoints, branch with
new input and reject late events from the discarded branch. Select meaningful
cases rather than an exhaustive cross-product.

Performance figures are observations until workloads and budgets are agreed.
Use the measurement contract in [project-plan.md](project-plan.md); report
snapshot/replay costs separately from guest execution. No universal speed,
compatibility or cross-platform determinism claim follows from a pilot.

Capture exact commands, toolchain versions, fixture provenance, observed outputs, and failures. A successful `cargo test` with zero behavior tests is **not** evidence that a VM exists. Compare against CLDC requirements, not only a modern JVM.

## Stop / reassess signals

- Core state cannot be reconstructed without native stack/OS resources for plausible Java ME workloads.
- Required scheduler semantics make snapshots unsafe or impossible within target memory/latency budgets.
- Host API resource model forces unsafe or undefined reconstruction of external state.
- Compatibility/performance costs negate the value compared with the existing JL-Mod Plus engine.

## Integration rule

No branch or code modification in JL-Mod Plus until G3 has been independently reproduced and the relevant architecture/maintenance costs reviewed. Android integration is a separate decision after proof of feasibility.

## G1 execution record

A separate `feature/g1-classfile-parser` branch adds an original compiler-produced 48.0 class-file fixture, a byte reader, typed constant-pool references, Code attribute structure reading, and format rejection tests. It intentionally leaves verifier semantics for the next reviewed scope. The temporary Rust runner validated formatting, Clippy and **7 passing G1 tests** ([workflow run](https://github.com/H3nb/J2ME-VM/actions/runs/40800353347)). This is evidence for the bounded structural reader, **not** class-file semantic verification or CLDC conformance. The permanent workflow must also pass on the reviewed final commit; a pre-merge review then added normative `Code` cardinality tests and exact constant-pool reference error offsets. The 16 MiB input cap is a host security policy, not a claim about the JVM specification. Source/fixture provenance is documented in `tests/fixtures/README.md`.

## WP02 proof boundary (partial G2, not a passed gate)

Public main steps original Java 1.4 static `()I` and `(I)I` fixtures with
integer locals, signed branches, loops and bounded same-class nested calls
under [the WP02 contract](wp02-execution-contract.md). W7 established owned
call/return frames; those are no longer an entirely missing capability.
Instructions are decoded and subset-validated before machine creation; this
is not general class-file or CLDC verification.

The historical W4 [head CI](https://github.com/H3nb/J2ME-VM/actions/runs/40816652770),
[combined-tree CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817525937) and
[post-merge CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817648432) passed
22 tests on their recorded trees. Later integrated and local experimental
results belong in [project status](project-status.md), with their exact heads,
checks and publication limits. A local experiment does not become a public
runtime or a passed gate through a documentation update.

**G2 is not passed.** Its remaining evidence includes the applicable
version-specific verification/admission contract, declared loading/linking
and error timing, object/exception behavior beyond each closed experiment,
and explicit debugger/exception-stop behavior. Resolve affected N01 questions
and review the combined declared subset before acceptance. The local W13
experiment now owns bounded static fields and linked guest objects, with a
named frame/field inspection point. The local W14 increment now supplies a
bounded checkpoint format and process-separated/failure-atomicity evidence;
a same-process clone or the auxiliary host JVM runs cannot supply it.

The local [WP03 checkpoint contract](wp03-checkpoint-contract.md) defines the
implemented feasibility scope. At final test head
`0a02be4bd385c3abb1e7a6f35ac3c2a466e7322a`, A exits before B starts; the
continuation trace and final graph agree, and C consumes an intentionally
changed, type-valid heap value. Wrong-PC and dangling-reference images leave
the running target unchanged and able to continue. Local checks, independent
review, measurements and untested limits are recorded in
[checkpoint evidence](wp03-checkpoint-evidence.md). This is positive technical
evidence for the declared subset, not accepted G3 completion: unresolved G2
and specification-use dependencies remain explicit.

## WP04 local host-boundary evidence

At corrected source `fd500deb9c1aea6c29f1c068f52f5fb90ff646cd`, the
[synthetic host contract](wp04-host-feasibility-contract.md) has positive
local implementation evidence and independent source/fixture review. A exits
before B restores a pending echo; C consumes an altered argument. Token-field
isolation, fresh activation, detached forks, retired authority, provider
failure, unsupported-active refusal and state-preserving validation are
exercised. A final Rust API audit corrected the initial Clone/Eq-law violation
using explicit `fork_detached()`, preserving full equality and v2 data.

Checks, original fixture reproduction, bounded mutation probes and measurements
are recorded in [host evidence](wp04-host-evidence.md). The host must provide
fresh identities, and these bindings perform no real external effect. This
does not accept G3H or prove Java ME native services; earlier gate/profile and
specification-use limits remain unchanged.
