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

The local experiment at `4f37ccbb27b493e4ffb044d89fe8eb5a7b6b3a72` runs
explicit roots from a JAR in an isolated headless session. The host can read
package resources and use the session-owned raster, records, and virtual
input timeline. It can dispatch a due key to a prepared public instance
callback, passing the signed code into guest bytecode. The callback has a
fresh activation ID and uses the existing guest receiver. The host can
also prepare callbacks that are unreachable from the launch roots. Prepared
guest code can call the project-owned synchronous service probe to read and
write integer records and set raster pixels. See the
[session image contract](architecture.md#experimental-headless-session-image),
[scheduler contract](wp05-concurrency-contract.md), and
[host boundary](wp04-host-feasibility-contract.md#synchronous-session-owned-services).

The v3 session image binds the exact JAR through SHA-256 and captures the
scheduler, raster, records, clock, and queued input. A fresh process restored
a 1,060-byte image taken after a guest record write and before its read.
It continued the callback with the same trace and pixel value (41).
Editing the saved record to -17 changed the guest's subsequent pixel
write. A rejected pixel call preserves its operands, PC, and session data.

A three-process probe of explicit callback preparation used the original
`session-archive.jar`. Boot left an inherited field at 10. The host then
invoked its previously unreachable setter and saved a 3,795-byte image
one instruction into the callback. A fresh process replayed the same PCs,
returned void, and observed the field at -17. A third process prepared
the same inherited method through a different receiver class, rejected
the image before mutation, and booted normally. The updated runtime also
restored the earlier token-9 guest service image with the original trace
and pixel value.

A separate [host record slot](architecture.md#isolated-host-record-slot)
persists records across ordinary restart without restoring VM or raster
state. On Windows, an independent four-process probe rejected a competing
opener, preserved the committed file after a controlled exit before rename,
and loaded the successful retry from another fresh process. Checkpoint
restore leaves the committed file intact. Power-loss durability and shared
storage remain open.

On Windows MSVC, formatting, locked Clippy, locked build, 144 unit/integration
tests and one compile-fail doctest passed. The session JAR uses original
fixtures with [recorded provenance](../tests/fixtures/README.md).

This branch is unpublished and has no GitHub CI. General class loading,
class initialization, arrays, the CLDC class library, Thread/Runnable,
and wait/notify remain open. Manifest/JAD selection, guest resource access,
MIDlet lifecycle, guest LCDUI input dispatch, and guest RMS operations are
pending. Public acceptance still requires the standards/use basis in issue #30.
