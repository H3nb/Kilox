# WP03 local checkpoint evidence

Observed 2026-10-30 on `codex/wp03-checkpoint-experiment`. Production code is
`1a90b1e6f02a739f94de11fd15ab133ca18f8730`; final test head is
`0a02be4bd385c3abb1e7a6f35ac3c2a466e7322a`. Subsequent handoff documentation
does not change that source. Nothing in this increment was pushed, submitted
as a PR, or merged. The [checkpoint contract](wp03-checkpoint-contract.md)
owns the schema and eligibility rules.

## Result and review

The original 903-byte `GuestStateGraph.class` produces a 1,059-byte image at
the selected four-frame, two-object stop. Producer A exits successfully before
restorer B starts. Their entire structured continuation traces and final
graph reports agree, with result zero. A third fresh process consumes a
type-valid, rechecksummed image whose child payload is 14 rather than 15:
the restored value is 14 and the guest returns its failure status 15.
The saved parent operand and the null child edge are explicitly checked.

The coordinator independently derived the expected bytecode paths before
running restore: 25 steps for the original image, 22 for the changed payload.
Both observations matched. An independently authored raw 226-byte class
also restored a suspended stack prefix, a stale initialized local at a
verifier-unusable slot, and a callee parameter overwritten after invocation;
its alternate valid entry rejected the image without mutation.

The source reviewer inspected the final codec, identity binding, allocation
bounds, verifier reuse, caller chain and commit boundary at `0a02be4`, found
no confirmed defect, and independently passed fmt and seven checkpoint tests.
The fixture reviewer checked source/class hashes, binary structure, same-class
entry identities and process oracles. Review identified two evidence gaps:
the harness initially compared A/B without directly asserting zero, and its
report omitted the child's null edge. Test-only commits `d1808fb` and
`0a02be4` make those checks direct. They do not alter production behavior.

## Checks and hostile-input probes

On Windows MSVC with Rust/Cargo 1.99.1, the author and coordinator passed
`cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked` for the implementation: 69 tests, including the
process worker entry. The final seven checkpoint tests also passed in debug
and release builds. No CI workflow ran for this local increment.

The coordinator verified all ten compiled fixture hashes and three canonical
source hashes. Recompiling the new original `CheckpointState.java` from its
560-byte LF source using the recorded ECJ compiler reproduced the committed
305-byte class exactly. Its provenance and limits are in the
[manifest](../tests/fixtures/manifest.json).

Additional deterministic local probes used the declared image schema:

- All 1,059 proper prefixes of the graph image were rejected without changing
  a nontrivial running target.
- Every single-bit change in its 116-byte state area was tried with a fresh
  CRC: 928 candidates, of which 96 were structurally valid and accepted, and
  832 were rejected with whole-machine equality preserved. Accepted states
  were stepped under a bounded budget; no panic occurred. The unchanged
  target subsequently returned zero.
- The exact expected continuation PCs, changed payload, entry mismatch, stale
  local and suspended stack prefix were checked outside the committed tests.

These probes are bounded evidence, not exhaustive fuzzing, authentication or
a claim that every possible image has been exercised. A valid CRC does not
establish structural validity or historical reachability.

## Measurements

Host: Windows 11 64-bit build 10.0.26300, AMD Ryzen 7 7445HS, six cores and
twelve logical processors; `x86_64-pc-windows-msvc`. The library was built with
`cargo test --release --locked --test checkpoint_tests`; the separate timing
probe used `rustc --edition 2021 -O` against that release library.

After 100 warmup iterations, 1,000 alternating save/restore samples used the
same graph stop. The intervals include encoding or decode/validation/commit,
and exclude class preparation, guest execution, process startup and file I/O.

| Operation | Minimum | Median | 95th percentile | Maximum |
| --- | ---: | ---: | ---: | ---: |
| Save | 48.6 us | 49.5 us | 79.0 us | 280.6 us |
| Restore | 48.4 us | 49.2 us | 80.0 us | 378.5 us |

Separate optimized worker runs measured whole-process peak working sets of
5,455,872 bytes (A), 5,468,160 bytes (B) and 5,455,872 bytes (C). These include
the Rust test harness and are not VM-heap measurements. The external Windows
wrapper retained the child handle, waited for exit, then queried
[`GetProcessMemoryInfo`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo)
and its
[`PeakWorkingSetSize`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters)
counter. Process wall times were 42.35, 34.90 and 35.92 ms respectively;
these include startup and filesystem activity, unlike the operation timings.
One tiny fixture on one host supplies no product performance or maximum-limit
claim.

The ignored local handoff bundle `target/handoff/j2me-vm-w14-2026-10-30.zip`
retains original probe sources, reconstruction instructions, the raw auxiliary
class, both images, A/B/C reports and process metrics. Size: 23,440 bytes;
SHA-256 `334491b6dd7f943d8de96a5e27362c1b7369e2a889e092fd04ad4c6d91973ba1`.
It is a local artifact, not a public CI dependency or committed corpus file.

## Acceptance boundary

The declared core-state feasibility result is positive. G3 is still
**unaccepted**: the remaining G2/profile and specification-use dependencies
are not cleared by this experiment. No general class loading/initialization,
constructor or Throwable restore, GC, arrays, threads, monitors, virtual time,
host requests, MIDP runtime, rewind, crash durability or cross-platform
compatibility was demonstrated. Maximum policy limits were not stress-tested.

The next preparatory action is the bounded synthetic host-request contract
for WP04/G3H. It must preserve this proof and explicitly model pending state,
owner/timeline identity, stale or duplicate completions, unsupported resources
and atomic failure. Runtime or publication acceptance remains separate.
