# WP04 local host-request evidence

Observed 2026-10-30 on `codex/wp04-host-feasibility`. Implementation commit:
`0668e0d1684203d32ad5815f8c652d391c0e90ed`; reviewed source/documentation head:
`fd500deb9c1aea6c29f1c068f52f5fb90ff646cd`. Nothing was pushed, submitted as a
PR or merged. The [host contract](wp04-host-feasibility-contract.md) owns the
binding, lifecycle, v2 format and failure rules.

## Observed behavior and review

The original `HostRequest.evaluate()I` suspends at `hostEcho(7)` with stack
prefix 5 and continuation PC 6. Its 353-byte class produces a 437-byte pending
image. Producer A exits before B starts. B restores the file with different
host identities, rejects old/owner-mismatched tokens, completes the request
once, and matches A's trace and result 12. Fresh process C restores an image
whose pending argument is 8, supplies the echo result 8, and returns 13. Both
continuations execute `evaluate` PCs 6 and 7. The supervisor owns no VM.

Initial source and fixture reviews found no defect in the native boundary or
process proof, and both independently passed 32 execution tests. The
coordinator's subsequent Rust API audit found a separate contract violation:
the original manual `Clone` dropped bound authority while derived `Eq`
included it. A public-API reproducer at `98abc29` observed self-equality but
clone inequality, violating Rust's
[`Clone`/`Eq` law](https://doc.rust-lang.org/std/clone/trait.Clone.html#clone-and-partialeqeq).
Commit `fd500de` removes `IntMachine: Clone` and provides explicit
`fork_detached()` instead. Full equality and callback isolation remain; an
unbound or retired fork preserves its binding state. Both reviewers verified
the correction and its focused tests. No v2 encoding or guest/native behavior
changed; the process image remained byte-identical after this API correction.

The committed unsupported-active test proves its original token remains
usable through cancellation after restore refusal. The coordinator separately
completed that request with 42 after `BusyTarget` and observed guest result
42. The contract permits either matching completion or cancellation; no
additional repository test was needed for that review suggestion.

The coordinator passed fmt, locked Clippy with warnings denied, and all 82
unit/integration tests, including worker entry points, plus the compile-fail
doctest that prevents reintroducing `IntMachine: Clone`. The old Clone
reproducer is rejected with Rust error E0599 on the corrected API. The host
process proof also passed in release mode. All eleven compiled fixture hashes
and four canonical source hashes matched. Independent ECJ recompilation reproduced the new class
exactly: SHA-256 `8cd875de1b3e2d6d534f0500c085ef71d6838d00268d36d1835115de6c69e9c3`.
The 423-byte LF source and compiler digest also matched the
[manifest](../tests/fixtures/manifest.json). No CI workflow ran.

## Independent probes

Original auxiliary classes exercise behavior beyond the committed fixture:

- A 404-byte class changes a private static marker and suspends two calls.
  Its second pending image is 498 bytes. Restore preserves marker 10 and stack
  prefix 5; replacing the saved argument with 11, `i32::MAX` or `i32::MIN`
  produces the expected Java wrapping sum. Equal logical states under
  different live identities encode identically.
- Public-API checks cover explicit detached forks, same-owner activation rotation,
  provider refusal/current-activation collision, sequence-only stale events,
  missing/exhausted nonterminal stops, retired-target refusal and unsupported
  active completion after restore refusal. An ordinary bytecode helper named
  `hostEcho` still returns 9 without activating a host binding.
- Sixteen method-flag variants check accepted hooks, legal-but-unsupported
  flags, invalid combinations and all seven bits unassigned by the selected
  historical method-flag table.
- Every single-bit change in the auxiliary pending image's 54-byte state area
  was tried with a fresh CRC: 432 candidates, 128 accepted and 304 rejected.
  Accepted states re-encoded exactly; rejected states retained their logical
  image and original activation, checked by issuing a subsequent request.
- The W14 graph's v2 image is 1,067 bytes. Its expected 25/22-step original and
  changed-payload paths still hold. All 1,067 proper image prefixes rejected
  atomically. Of 992 state-bit changes, 159 accepted states re-encoded exactly
  and 833 were rejected without changing the target. A real historical v1
  image was rejected with `UnsupportedFormatVersion` and unchanged state.

No VM panic occurred in these bounded campaigns. They are not exhaustive
fuzzing, authentication or proof of historical reachability. Type-valid
alternate state is intentionally allowed; a CRC is not an authorization check.

## Measurements and retained artifacts

Host: Windows 11 64-bit build 10.0.26300, AMD Ryzen 7 7445HS, six cores/twelve
logical processors, Rust/Cargo 1.99.1, `x86_64-pc-windows-msvc`. The library was
built with `cargo build --release --locked`; the original timing probe used
`rustc --edition 2021 -O` against that release library.

After 100 warmups, 1,000 alternating save/restore samples used the committed
fixture's one-frame, zero-object pending stop. Restore timing includes a
deterministic in-memory fresh-identity provider, validation and commit. Guest
execution, completion delivery, preparation, file I/O and process startup are
outside the operation intervals.

| Operation | Minimum | Median | 95th percentile | Maximum |
| --- | ---: | ---: | ---: | ---: |
| Save | 5.8 us | 6.3 us | 8.6 us | 30.0 us |
| Restore | 5.1 us | 5.6 us | 7.4 us | 35.2 us |

Separate optimized A/B/C workers had whole-process peak working sets of
5,476,352 / 5,492,736 / 5,468,160 bytes. These include the Rust test harness,
not just the guest heap. The external wrapper waits for exit and reads
[`GetProcessMemoryInfo`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo)
using the retained child handle. Process wall times were 53.65 / 40.83 / 54.25
ms, including startup and filesystem activity. These observations for one tiny
workload do not establish product performance or identity-service latency.

The ignored local bundle `target/handoff/j2me-vm-w15-2026-10-30.zip` retains
original probes/fixtures, reproduction instructions, both process images,
synthetic out-of-band token transport, A/B/C reports and measurements. Size:
32,186 bytes; SHA-256
`9bb682615bba8306dcb4f84dd8b3bcd488af65079108d7fe7e93e9792306144e`.
Use its pinned source head for reproduction. The older W14 bundle remains
unchanged; reproduce that v1 evidence on its recorded W14 head, not this v2
implementation. Neither bundle is a public CI dependency.

## Acceptance boundary and next action

This is positive local evidence for a synthetic single-thread host boundary,
not accepted G3H completion. The host must still supply fresh, nonreused owner
and activation identities; fixed test identities are not a production identity
service. No real resource, I/O recovery, multiple pending requests, scheduler,
Java ME native library or MIDP runtime was implemented. Maximum policy limits
were not stress-tested; forced allocator failure was not tested. Earlier G2/profile and
specification-use questions remain open.

Prepare the next foundational dependency from the project plan: the virtual
thread/scheduler contract, with explicit normative limits and VM-owned state.
Preserve these recovery and callback tests; do not infer Java thread behavior
from the synthetic host bindings or silently expand a gate claim.
