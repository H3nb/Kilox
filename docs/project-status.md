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

The local experiment at `821a45f7aa44c94706b66525cb2cf07411c264fe` adds an
isolated headless session around the closed version-48 scheduler. It runs
explicit roots from a JAR and exposes package resources and an owned
offscreen surface to the host. See the [session image contract](architecture.md#experimental-headless-session-image),
[execution contract](wp02-execution-contract.md), and
[concurrency contract](wp05-concurrency-contract.md).

The v1 session image binds the exact JAR through SHA-256 and captures its v7
scheduler and raster state. A fresh process restored a 3,840-byte image and
reproduced the producer's scheduler trace, return values (47 and 7), and blit
output. Changing one saved pixel changed the blit output while preserving the
trace. The tests reject changed package contents and malformed surface or core
state while preserving both components of the target session.

On Windows MSVC, formatting, locked Clippy, locked build, 133 unit/integration
tests and one compile-fail doctest passed. The original session JAR rebuilt
with its [recorded digest](../tests/fixtures/README.md).

This branch is unpublished and has no GitHub CI. General class loading,
class initialization, arrays, the CLDC class library, Thread/Runnable,
and wait/notify remain open. Manifest/JAD selection, guest resource access,
MIDlet lifecycle, input, LCDUI, and session-managed RMS are pending. Public
acceptance still requires the standards/use basis in issue #30.
