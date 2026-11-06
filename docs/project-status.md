# Current project status

**Last examined:** 2026-11-06, `main` at `bee1ea98fcffb332797afeef45d77416e03df87e`. Check live GitHub branches, PRs, Issues and CI before resuming.

## Implemented on main

- **G1 structural class-file reader:** bounded CLDC-era class-file parsing, not a bytecode verifier ([PR #1](https://github.com/H3nb/J2ME-VM/pull/1)).
- **Partial G2 execution proof:** validated limited integer opcodes, locals, branches and stepping; nested/recursive **same-class** `invokestatic`, descriptor-aware lookup and VM-owned frames ([PR #3](https://github.com/H3nb/J2ME-VM/pull/3), [#16](https://github.com/H3nb/J2ME-VM/pull/16), [#23](https://github.com/H3nb/J2ME-VM/pull/23)). [PR #29](https://github.com/H3nb/J2ME-VM/pull/29) bounded repeated method lookup work.
- **Original fixtures and bounded research:** independently authored test inputs and provenance ([PR #11](https://github.com/H3nb/J2ME-VM/pull/11), [#20](https://github.com/H3nb/J2ME-VM/pull/20)); reference/exception prerequisites remain *research*, not executable support ([PR #31](https://github.com/H3nb/J2ME-VM/pull/31)).
- **WP05 concurrency contract:** a **proposal only**, referencing separate unpublished local experiments, with no concurrent runtime implementation on public `main` ([PR #34](https://github.com/H3nb/J2ME-VM/pull/34), [contract](wp05-concurrency-contract.md)).

The last examined [post-merge main CI](https://github.com/H3nb/J2ME-VM/actions/runs/41849876427) passed for `bee1ea9`. CI supports only the exercised Rust proof, not Java ME conformance.

## Not implemented or proven

On public main, no full CLDC `StackMap` verifier, general class loader/resolver, class initialization, object heap, general reference semantics, exception propagation, MIDP runtime, virtual thread scheduling, complete VM checkpoint/restore, rewind, Android integration, or game compatibility claim. The [architecture](architecture.md), [plan](project-plan.md) and [validation gates](validation-plan.md) describe goals and hypotheses, **not completed capabilities**.

## Active constraints and next work

- **Issue [#30](https://github.com/H3nb/J2ME-VM/issues/30):** historical specification implementation-use basis remains unresolved. Final/version-specific CLDC technical clauses and terms are also not fully authenticated; former [#12](https://github.com/H3nb/J2ME-VM/issues/12) being closed **does not** establish N01 clearance. [PR #32](https://github.com/H3nb/J2ME-VM/pull/32) records official acquisition routes, not permission or final technical verification.
- **Issue [#33](https://github.com/H3nb/J2ME-VM/issues/33):** bounded local typed-reference/Object experiment. Do **not** publish or merge that experimental runtime work before the applicable contract/rights review. Check the Issue and its current owner before resuming.
- **Next:** advance the specific standards/rights evidence needed for dependent public VM behavior; in parallel, pursue genuinely independent authorized work such as original fixture quality or bounded validation. Avoid unneeded coordination PRs and speculative implementation paths.

**Continuity:** The [documentation map](README.md) identifies owning contracts. Current Issue/PR contents and live GitHub results supersede these dated pointers. For a completed increment, update this page **only** if supported capability, a material blocker or priority has changed; GitHub already retains the full merge and CI history.

## Local experimental branch (unpublished)

The local experiment at `593eaae7efc3f607cc09f27c8bd777443a0aeccd` adds one
closed bundle of version-48 class files with qualified entry points, virtual and
interface dispatch, inherited field layouts and guest exception subclasses.
Separate symbolic and declaring owners preserve receiver and field identity.
The scheduler still supports explicit object monitors and checkpointable
quiescence. The [execution contract](wp02-execution-contract.md) and
[concurrency contract](wp05-concurrency-contract.md) define the boundaries.

Version-7 images bind all class bytes and ordered roots. In an independent
multi-class probe, a fresh process resumed a 4,555-byte image after the
producer exited and produced the identical trace and two return values (57
and 7). The saved frame retained a `BundleLeft` invocation receiver after
bytecode wrote a `BundleBase` reference into local 0. A valid-checksum operand
edit changed the first return value to -1. A wrong receiver and an unknown
class tag were rejected atomically with the original continuation still
available. Versions 1–6 are incompatible.

On Windows MSVC, formatting, locked Clippy, locked build, 118 unit/integration
tests and one compile-fail doctest passed. All 24 recorded fixture class hashes
and available normalized source hashes match the
[manifest](../tests/fixtures/manifest.json). The eight bundle fixtures rebuilt
byte for byte. Independent controls exercised ordinary and malformed linkage
and checkpoint continuations at 252 eligible step boundaries.

This branch is unpublished and has no GitHub CI. General class loading,
class initialization, arrays, the CLDC class library, Thread/Runnable,
wait/notify and MIDP remain open. Public acceptance still requires the
standards/use basis in issue #30.
