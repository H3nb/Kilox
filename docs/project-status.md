# Current project status

**Last examined:** 2026-11-06, `main` at `ed2ff1e72a9065933ac8a2c8b1b4b4aeb6274d14`. Check live GitHub branches, PRs, Issues and CI before resuming.

## Implemented on main

- **G1 structural class-file reader:** bounded CLDC-era class-file parsing, not a bytecode verifier ([PR #1](https://github.com/H3nb/J2ME-VM/pull/1)).
- **Partial G2 execution proof:** validated limited integer opcodes, locals, branches and stepping; nested/recursive **same-class** `invokestatic`, descriptor-aware lookup and VM-owned frames ([PR #3](https://github.com/H3nb/J2ME-VM/pull/3), [#16](https://github.com/H3nb/J2ME-VM/pull/16), [#23](https://github.com/H3nb/J2ME-VM/pull/23)). [PR #29](https://github.com/H3nb/J2ME-VM/pull/29) bounded repeated method lookup work.
- **Original fixtures and bounded research:** independently authored test inputs and provenance ([PR #11](https://github.com/H3nb/J2ME-VM/pull/11), [#20](https://github.com/H3nb/J2ME-VM/pull/20)); reference/exception prerequisites remain *research*, not executable support ([PR #31](https://github.com/H3nb/J2ME-VM/pull/31)).
- **WP05 concurrency contract:** a **proposal only**, referencing separate unpublished local experiments, with no concurrent runtime implementation on public `main` ([PR #34](https://github.com/H3nb/J2ME-VM/pull/34), [contract](wp05-concurrency-contract.md)).
- **Host-independent package and raster primitives:** bounded ZIP entry reads with payload validation and an owned ARGB raster with clipping and overlap-safe copies ([PR #36](https://github.com/H3nb/J2ME-VM/pull/36), [#37](https://github.com/H3nb/J2ME-VM/pull/37)).

The last examined [post-merge main CI](https://github.com/H3nb/J2ME-VM/actions/runs/42138912676) passed for `ed2ff1e`.

## Not implemented or proven

On public main, no full CLDC `StackMap` verifier, general class loader/resolver, class initialization, object heap, general reference semantics, exception propagation, MIDP runtime, virtual thread scheduling, complete VM checkpoint/restore, rewind, Android integration, or game compatibility claim. The [architecture](architecture.md), [plan](project-plan.md) and [validation gates](validation-plan.md) describe goals and hypotheses, **not completed capabilities**.

## Active constraints and next work

- **Issue [#30](https://github.com/H3nb/J2ME-VM/issues/30):** historical specification implementation-use basis remains unresolved. Final/version-specific CLDC technical clauses and terms are also not fully authenticated; former [#12](https://github.com/H3nb/J2ME-VM/issues/12) being closed **does not** establish N01 clearance. [PR #32](https://github.com/H3nb/J2ME-VM/pull/32) records official acquisition routes, not permission or final technical verification.
- **Issue [#33](https://github.com/H3nb/J2ME-VM/issues/33):** bounded local typed-reference/Object experiment. Do **not** publish or merge that experimental runtime work before the applicable contract/rights review. Check the Issue and its current owner before resuming.
- **Next:** advance the specific standards/rights evidence needed for dependent public VM behavior; in parallel, pursue genuinely independent authorized work such as original fixture quality or bounded validation. Avoid unneeded coordination PRs and speculative implementation paths.

**Continuity:** The [documentation map](README.md) identifies owning contracts. Current Issue/PR contents and live GitHub results supersede these dated pointers. For a completed increment, update this page **only** if supported capability, a material blocker or priority has changed; GitHub already retains the full merge and CI history.

## Local experimental branch (unpublished)

The local experiment at `0475c09bdcfc22d21508581e6f564c63442cfb54` can prepare
explicit qualified roots from JAR bytes and run the closed version-48 class
bundle. It validates entry paths against internal class names and checks the
combined class budget before inflating each entry. The underlying bundle
supports virtual and interface dispatch, inherited field layouts and guest
exception subclasses. The scheduler retains explicit object monitors and
checkpointable quiescence. See the [execution contract](wp02-execution-contract.md)
and [concurrency contract](wp05-concurrency-contract.md).

Version-7 images bind all class bytes and ordered roots. After the producer
exited, a fresh process resumed its 4,555-byte image using a differently
ordered stored JAR with the same class bytes as the producer's DEFLATE JAR.
Both traces and results matched (57 and 7). A changed class payload, invalid
receiver, and unknown class tag each caused restore rejection and preserved
the target's continuation. Versions 1–6 are incompatible.

On Windows MSVC, formatting, locked Clippy, locked build, 131 unit/integration
tests and one compile-fail doctest passed. The package tests reuse an original
archive fixture with [recorded provenance](../tests/fixtures/README.md).

This branch is unpublished and has no GitHub CI. General class loading,
class initialization, arrays, the CLDC class library, Thread/Runnable,
wait/notify and MIDP remain open. Manifest/JAD selection and guest resource
access remain outside the explicit-root package path. Public acceptance still
requires the standards/use basis in issue #30.
