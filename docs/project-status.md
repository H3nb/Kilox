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
- **W13 assignment: implementation ready.** Baseline
  `b2165e18fa4678b8a3a581517e21c0d7915ee15b`; separate local branch
  `codex/wp02-guest-state-experiment`. The guest-state contributor is the sole
  execution-contract and later source/test/fixture writer; the coordinator
  owns status/integration, and separate source and fixture reviewers retain
  their roles. Publication/PR/merge is excluded; the existing local handoff
  fallback applies. The contract at
  `3830e6acd5471f2b316656ddb20e57caf468b800` passed independent source-clause
  and fixture review; no production code or W13 execution evidence exists yet.
  The same contributor may now implement that bounded contract.
- W13 serves R02/R08 and the state prerequisite for R03: a real guest
  constructor, default int/reference fields, per-machine static root/counter,
  two linked objects and aliases across nested helpers, plus a precise inspect
  stop. Reuse the existing engine. Specify supported field/descriptor/constructor
  rules, method arity and bounds, ownership, failure atomicity and applicable
  primary clauses. Preserve the explicit class-initialization precondition;
  do not invent general initialization/linking semantics from N01 assumptions.
- The original `GuestStateGraph` proposal is outside the repository, not yet
  admitted: source SHA-256 `bfb3612f6f564ad6390b148e44473991e5dc6f5d746dc45a286c56fa408664a8`;
  compiled 903-byte class 48.0 SHA-256 `71f273310b3ac9302ee579d41cc7e633e8ab20b2ab395beaa9a3e3207c7e0cbd`.
  Independent coordinator compilation reproduced the class hash. A temporary
  JDK 17 harness observed `0,1` for two calls in one class context, repeated in
  a fresh host process: the first call meets the source oracle, the second
  detects prior static state. This is auxiliary source evidence, not Rust VM
  execution, CLDC verification, or G3 recovery evidence.
- W13 acceptance requires meaningful defaults/constructor/field/alias/static
  isolation and inspect-state evidence plus malformed/type/limit failures,
  local fmt/Clippy/tests and independent review. No snapshot codec, process
  recovery harness, arrays, GC, concurrency, host resources or new dependency
  is assigned. Do not skip the remaining WP02/G2 evidence.

G2 remains partial. No general loader, class initialization, fields/statics,
arrays, GC, general guest exception handling, concurrency, JAR/MIDlet runtime,
checkpoint/restore, rewind, Android/JL-Mod Plus integration or certification is
established. G3 still requires the old process to exit before a distinct process
restores; local cloning cannot satisfy that gate.
