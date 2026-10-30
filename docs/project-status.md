# Project status and coordinator handoff

**Observed:** 2026-10-30. Refresh remote heads, open work and Actions before
resuming. The [project plan](project-plan.md), [parallel workflow](parallel-development.md)
and [quality rules](engineering-quality.md) own scope and coordination.

## Public baseline

Public `main` is `5b2552423593a4343ae93166f9783aa29959496b`, observed equal to
the remote with no open PR. [Post-merge CI #40902149184](https://github.com/H3nb/J2ME-VM/actions/runs/40902149184)
succeeded. Public main has G1 structural reading and a bounded integer/static-call
execution proof, not the local reference experiments described below or a MIDP runtime.

| Integrated output | Evidence and limits |
| --- | --- |
| G1 parser and initial integer proof | [PR #1](https://github.com/H3nb/J2ME-VM/pull/1), [PR #3](https://github.com/H3nb/J2ME-VM/pull/3); parsing is not CLDC verification. |
| Original 48.0 fixtures and historical CLDC research | [PR #9](https://github.com/H3nb/J2ME-VM/pull/9), [PR #11](https://github.com/H3nb/J2ME-VM/pull/11), [PR #8](https://github.com/H3nb/J2ME-VM/pull/8), [PR #15](https://github.com/H3nb/J2ME-VM/pull/15); final N01 clauses remain unverified. |
| W4 locals, arithmetic, branches and resumable budgets | [PR #16](https://github.com/H3nb/J2ME-VM/pull/16), squash `263b6326`; 22-test post-merge evidence, not full G2. |
| W6/W7 same-class static calls and owned frames | [PR #20](https://github.com/H3nb/J2ME-VM/pull/20), [PR #23](https://github.com/H3nb/J2ME-VM/pull/23), squash `bc371f1`; bounded method/frame tables, not general invocation. |
| W7 preparation resource correction | Independent [audit #24](https://github.com/H3nb/J2ME-VM/issues/24) found repeated method-table scans; [PR #29](https://github.com/H3nb/J2ME-VM/pull/29), squash `9a77276`, fixes [#28](https://github.com/H3nb/J2ME-VM/issues/28). See [reproduction and limits](wp02-method-lookup-evidence.md). Head and post-merge CI passed; 30 tests. |
| W8/W9 research and original reference/exception sources | [PR #31](https://github.com/H3nb/J2ME-VM/pull/31), squash `2b9e38e`; independent source/fixture review and CI passed. Public documentation and metadata use neutral project roles. |
| Official CLDC access/terms routes | [PR #32](https://github.com/H3nb/J2ME-VM/pull/32), squash `5b25524`; primary acquisition metadata checked without accepting agreements or downloading final specification archives. This is not rights clearance or final-clause verification. |

The W4 combined candidate and merged tree both had Git tree
`1eb592e1d4f435a414dfdeab3852d9792a6c7c9d`; its
[combined CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817525937) and
[post-merge CI](https://github.com/H3nb/J2ME-VM/actions/runs/40817648432) passed.
That integration used coordinator self-review. W7 later received a separate
independent audit; these are distinct review records.

## Local experiments in this checkout

The active goal remains a tested CLDC/MIDP runtime. The maintainer authorized
focused commits and squash merges after review and relevant successful CI.
The following experiments are committed locally and **have not been pushed,
submitted as PRs or merged into public main**. They explore original fixtures
and required interface contracts without accepting new runtime, licensing or
conformance claims. [Issue #33](https://github.com/H3nb/J2ME-VM/issues/33) records
the local reference scope; subsequent local handoffs follow the parallel-workflow
fallback when a new public assignment cannot be created.

| Local increment | Head / evidence / remaining boundary |
| --- | --- |
| W10 Object/reference identity | `codex/wp02-reference-experiment`, `c4491ae0fa18c466eaa08ce2702fade5245ee51e`; typed frames, bounded Object identities, stepped root constructor and atomic host limits. Independent review and local fmt/Clippy/35 tests passed. |
| W11 Throwable identity and helper calls | `codex/wp02-throwable-experiment`, source head `0fc2d4e3c37e557ed74e7bc8861f9714f8a97222`; stepped constructor chain, fixed-null message inspection and logical creation trace. Independent review found and verified the correction of malformed reached method names. Author, coordinator and separate reviewer fmt/Clippy/40-test checks passed on this source head (Windows MSVC, Rust/Cargo 1.99.1). Latest public documentation is included. |
| W12 guest exception propagation | `codex/wp02-exception-experiment`, final source head `e6542cd6aaf03194615daa6563aee85b38316beb`; initial implementation `ef5b5b7`. Original local/caller catches preserve the same Throwable identity and creation trace; ordered/range-correct handlers, stack clearing, uncaught identity and atomic unsupported null-throw failure are exercised. Author, coordinator and independent reviewer fmt/Clippy/49-test checks passed on the final source head. Fixture reviewer verified the original source/class hashes and separate mutation oracles. No CI or runtime/publication acceptance is inferred. |
| W13 guest fields and static state | `codex/wp02-guest-state-experiment`; implementation `ae36e0b`, corrected source `e33e2b1048bcd1341f9fd567b7ef713fd90e57ef`, final documentation head `78b9ec669dc85198273139d889365bd73e971813`. Original GuestStateGraph returns zero and exposes four frames, linked object IDs, payloads and separate per-machine statics before `finish` PC 0. Immutable constructor receiver metadata survives local-0 replacement; helper unwinding does not complete construction. Independent source review and 61-test/fmt/Clippy checks passed; coordinator repeated checks at the final head and verified all nine class hashes and both canonical source hashes. No CI run. |
| W14 bounded checkpoint and restore | `codex/wp03-checkpoint-experiment`; production source `1a90b1e6f02a739f94de11fd15ab133ca18f8730`, final test head `0a02be4bd385c3abb1e7a6f35ac3c2a466e7322a`. Bytes-and-entry-bound preparation, bounded versioned encoding, typed graph/frame validation and staged restore. A exits before B restores; traces/final graph agree, and C consumes an altered heap value. Independent source/fixture review, 69 local tests and coordinator probes/measurements passed within their stated scope. See [checkpoint evidence](wp03-checkpoint-evidence.md). No CI or accepted G3 claim. |

The [execution contract](wp02-execution-contract.md) owns the exact subset.
W11 uses real stepped Throwable-to-Object constructor frames and distinguishes
superclass return from whole-object completion. Creation traces contain logical
guest method IDs and call-site PCs; the only admitted constructor has fixed-null
message state. There are no host pointers, external VM classes or copied runtime
implementations. Original compiled fixture hashes/recipes are in the
[manifest](../tests/fixtures/manifest.json). No experiment CI has run.

The malformed-name fix checks selected/reachable declarations and references at
execution admission using the historical ASCII identifier subset. Non-ASCII
names and historical identifier-ignorable control forms are explicitly
unsupported; keyword checks preserve exact spelling. W12's final follow-up
corrects an inherited false-invalid diagnostic for these control forms. The
structural parser retains exact validated MUTF-8 bytes. This is not complete
class-file or CLDC verification.

## Unresolved evidence and next action

- [Issue #30](https://github.com/H3nb/J2ME-VM/issues/30) remains open for the
  applicable implementation-use basis. [Issue #12](https://github.com/H3nb/J2ME-VM/issues/12)
  was closed by the maintainer; no new final technical text or rights evidence
  accompanied that closure. N01 technical questions remain unresolved under
  the [specification map](specification-map.md) and [licensing policy](licensing-and-provenance.md).
- The SquirrelJME comparison is limited to its public legal statement. Its
  fair-use position does not establish this project's use basis. Unexpected
  nonlegal search excerpts were excluded; no implementation was adopted.
  Affected future design must be independently derived from allowed contracts
  by a contributor who does not rely on those excerpts.
- **W12 local review complete; source writes frozen.** The coordinator owns
  status/integration. The [exception contract](wp02-execution-contract.md#wp02-w12-bounded-guest-exception-experiment)
  distinguishes instruction-end verifier locals from runtime catch state.
  Independent source/fixture review is complete. Performance at every maximum
  policy limit was not stress-measured; no speed claim is made.
- **W13 local review complete; source writes frozen.** The coordinator owns
  status/integration. Review removed unjustified exact class-flag and
  no-class-attribute guards that regressed W12 admission. Non-final and
  abstract static-only classes remain usable; a reached abstract guest
  allocation is explicitly unsupported. A raw unknown-class-attribute probe
  independently confirmed the unchanged parser route. No general class
  initialization or linking claim follows.
- `GuestStateGraph` is now an admitted original local fixture: committed LF
  source SHA-256 `f31a2a2ad3b79624e2d800ceb7f6c10725135215882b3e68d0a39fa91c8db258`;
  compiled 903-byte class 48.0 SHA-256 `71f273310b3ac9302ee579d41cc7e633e8ab20b2ab395beaa9a3e3207c7e0cbd`.
  The [manifest](../tests/fixtures/manifest.json) separates canonical source
  hashes from historical compiler-input byte hashes. The constructor, field,
  null-receiver, helper-arity and inspection boundaries are owned by the
  [W13 contract](wp02-execution-contract.md#wp02-w13-bounded-guest-field-state-experiment).
- **W14 local review complete; source/tests frozen.** Baseline
  `3aa929afc400cf185c56f0220eabd6d0c8e7e212`; branch and final source/test heads
  are recorded above. The checkpoint contributor completed the assigned
  codec/test/harness work; the coordinator owns handoff and integration.
  The [contract](wp03-checkpoint-contract.md) and
  [evidence](wp03-checkpoint-evidence.md) distinguish generic structural
  eligibility from the fixture oracle. Restore consumes serialized state,
  validates suspended callers before their pending result exists, and commits
  only after complete validation. No dependency, unsafe code or host resource
  was added. Publication and runtime acceptance remain unassigned.
- **W15 assignment: local WP04/G3H implementation; no executable evidence yet.** Baseline
  `422311e8f3d7c01ba51fa37e1158963acc9d3625`; isolated branch
  `codex/wp04-host-feasibility`. The host-feasibility contributor owns the
  host contract, code, original fixtures and process harness; the coordinator
  owns status, validation and integration. Use the existing local assignment
  fallback. No publication, new dependency, real host effect or profile/API
  expansion is assigned.
- The [synthetic host contract](wp04-host-feasibility-contract.md), frozen at
  `17e8bf8b9bbb3703133e4a0709d2a44086720f30`, received independent source/state
  and fixture/process review and is ready for local implementation. Follow-up
  clarified native flags and their primary clauses, nonterminal precondition
  stops, and isolated identity/sequence failure oracles. Owner/activation
  identities are host-reserved prerequisites, never snapshot data. A cloned
  logical state must not retain live callback authority.
- W15 implements a pure echo request, one unsupported-active policy, explicit
  pending continuation, event delivery/cancellation and bounded v2 restore.
  Restore target eligibility precedes image identity checks; active requests
  are not silently discarded. The integer `run()` helper returns immediately
  with `None` at a host precondition, while `step()` carries its structured
  reason. Preserve W14's logical proof, record intentional v1 rejection and
  do not infer Java ME APIs from these project bindings. No G3/G3H acceptance
  or resolution of WP02/profile/rights evidence follows. The next action is
  frozen-code review and actual positive, malformed, ownership and process
  evidence for the declared implementation.

G2 remains partial. No general loader, class initialization, general heap,
arrays, GC, general guest exception handling, concurrency, JAR/MIDlet runtime,
general checkpoint/restore, rewind, Android/JL-Mod Plus integration or
certification is established. W14 supplies positive bounded core-recovery
evidence, including process exit and independent restoration. G3 remains
unaccepted while its preceding dependencies are unresolved.
