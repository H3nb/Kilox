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
| W15 synthetic host request and v2 restore | `codex/wp04-host-feasibility`; implementation `0668e0d1684203d32ad5815f8c652d391c0e90ed`, corrected source `fd500deb9c1aea6c29f1c068f52f5fb90ff646cd`. Owned pending continuation, fresh callback binding, typed event delivery, unsupported-active refusal, and A/B/C process proof. Parent audit found a Rust Clone/Eq-law violation; the correction exposes explicit `fork_detached()` and keeps full equality. Independent reviews and coordinator fmt/Clippy/82 tests plus one compile-fail doctest passed. See [host evidence](wp04-host-evidence.md) for probes, measurements and limits. No CI or accepted G3H claim. |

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
- **W15 local review complete; source/tests frozen.** Baseline
  `422311e8f3d7c01ba51fa37e1158963acc9d3625`; isolated branch
  `codex/wp04-host-feasibility`. The host-feasibility contributor completed the
  host contract, code, original fixtures and process harness; the coordinator
  owns handoff/integration.
  Use the existing local assignment fallback. No publication, new dependency,
  real host effect or Java ME API expansion was accepted.
- The [host contract](wp04-host-feasibility-contract.md) and
  [evidence](wp04-host-evidence.md) distinguish the native argument/return
  boundary from project-defined asynchronous policy. Owner/activation
  identities are host-reserved prerequisites, never checkpoint data.
  `fork_detached()` preserves logical state without copying bound authority;
  `IntMachine` deliberately does not implement Rust `Clone`. Full equality
  remains available for state/authority comparisons. The correction is an API
  change with no v2 byte-layout or native-execution change.
- V2 restore preserves W14's logical recovery proof and intentionally rejects
  v1 images. Restore target eligibility precedes image identity checks;
  active requests are not silently discarded. Provider and validation failures
  retain the target's state and binding. The integer `run()` helper stops with
  `None` at a host boundary while `step()` carries its structured reason.
  No G3/G3H acceptance or resolution of earlier WP02/profile/rights evidence
  follows from these local results.
- **W16 contract review complete; no source changes.** Contract head
  `c475d851535ec8ec42d1ea5ebbaee44970f69ee4` follows draft `f4537e6` and
  review corrections `383d827`. Separate source/state and fixture/process
  reviews confirmed multi-root union preparation, coherent launch selection,
  timed-wait linked indexes, global execution-failure policy and terminal
  lifecycle validation. The coordinator strengthened the process witness to
  compare global interleaving, not only independent per-thread traces.
- The standalone research publication candidate is `e53852be446eebc8c495cb1d6fc5fe546cb8282b`
  on `codex/wp05-contract-publication`, based on public main `5b25524`.
  It contains only the reviewed contract, one documentation-map row and public
  status updates; it excludes this local implementation stack. Exact-head
  publication review and CI are pending. The coordinator alone integrates it.
- **W17 assignment: local WP05 scheduler backend.** Starting head
  `c475d851535ec8ec42d1ea5ebbaee44970f69ee4`; branch
  `codex/wp05-virtual-concurrency`. The concurrency contributor owns source,
  original fixtures/provenance and executable tests for the first slice in the
  [reviewed concurrency contract](wp05-concurrency-contract.md#dependency-order-and-first-increment).
  The coordinator owns status/validation/evidence and integration; separate
  source/state and fixture/process reviewers inspect the frozen implementation.
  Use the existing local assignment fallback. Authorized work is original local
  implementation, checks and focused commits; no publication, dependency,
  Java Thread API, G4 acceptance, Android or real host effect is assigned.
- W17 must reuse one interpreter and one multi-root-prepared method table,
  with shared heap/statics and per-thread frames/outcomes. Preserve W15 callback
  authority and explicit `fork_detached()`; do not introduce Rust `Clone` on
  a live machine. The aggregate 64-frame/object/thread bounds, 32-instruction
  quantum, checked admission, version-3 atomic restore and unsupported-state
  refusals are acceptance conditions. Volatile admission applies generically
  to the supported field types, without fixture-name special cases.
- The W17 process witness must capture an already-terminal uncaught context,
  at least two Ready IDs in rotated order, and a selected context with a partial
  quantum whose continuation reaches its saved rotation boundary before return
  or blocking. Four original entry roots can protect these conditions in one
  fixture. A/B must match the global ordered thread/method/PC trace and final
  state; C must consume the saved altered field after publication but before
  the consumer's read. Include meaningful execution-failure, multi-root
  rejection and correctly checksummed invalid-restore evidence. Run relevant
  fmt/Clippy/locked tests, retain previous core/host regression proof, and freeze
  focused commits for independent review before acceptance.

G2 remains partial. No general loader, class initialization, general heap,
arrays, GC, general guest exception handling, concurrency, JAR/MIDlet runtime,
general checkpoint/restore, rewind, Android/JL-Mod Plus integration or
certification is established. W14 supplies positive bounded core-recovery
evidence, including process exit and independent restoration. G3 remains
unaccepted while its preceding dependencies are unresolved. W15 adds positive
synthetic host-boundary evidence; G3H is likewise unaccepted.
