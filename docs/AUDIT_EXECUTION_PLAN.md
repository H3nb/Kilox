# Kilox development execution plan

This is the active plan based on the consolidated audit Revision 2 (2026-12-02). Recheck findings against the current checkout, primary specifications and independently established behavior before implementation. Follow [AGENTS.md](../AGENTS.md) for engineering, clean-room, verification and publication rules. Close an item when its acceptance criteria are demonstrated.

## Order and dependencies

1. Establish A.1. Then prioritize audio liveness and MIDI delivery (E.4a/E.4b) and VM resource policy and allocation failures (B.1/B.2). Split work at observable, testable boundaries.
2. Address startup and configuration (C.1/C.2), standalone AAC parity (the P0 part of C.3) and class resolution (B.3) early. Keep resource defaults consistent across B.1/B.2 and C.1/C.3.
3. Phase F is a near-term objective. F.2 can follow A.1 once the framebuffer/presentation boundary is usable, with C.1 only if its configuration API is needed. Give reproduced P0 defects scheduling priority. GPU 3D (F.3) requires F.1a/F.1b, applicable C.1 renderer injection and E.2 evidence for the implemented subset.
4. Begin provenance, measurements, real Android validation and targeted modularity alongside the work they support. Schedule the remaining compatibility work by evidence and impact. Finish existing codec validation and parity before expanding codec coverage.

## A — Verification and evidence

- [ ] **A.1 · P0 · CI and standalone features.** The original workflow selected only the facade for lint and tests and targeted `main`. Root test dependencies enable checkpoints, and a workspace build can enable desktop audio features for the embedding facade. The revised workflow targets pushes and PRs for `dev` and `main`, checks classlib reproducibility with Java 17, installs Ubuntu audio/window prerequisites, and runs workspace format, lint, docs and tests. Isolated invocations cover production facade defaults and no defaults, standalone embedding build/smoke tests, standalone audio with and without AAC, and explicit legacy VM tests. Windows baseline passed all 936 workspace tests and the isolated checks. Confirm the Ubuntu job when the workflow is available on GitHub before closing A.1.
- [ ] **A.2 · P1 · Reproducible performance baseline.** Use legal guest fixtures and release builds for relevant VM throughput and allocation/GC pauses, scheduling responsiveness, startup/build time, 2D/3D and audio. Record workload, hardware, toolchain/features, resolution, warmup, variance and limitations so changes can be compared.
- [ ] **A.3 · P1 · Capability and release provenance.** Verify profile properties and advertised APIs against actual behavior and original specs. Document partial/stub/unsupported behavior and evidence confidence. Before release, verify the exact locked packages and distribution features, including AMR upstream attribution and notices and Symphonia's MPL secondary-license conditions. Record unresolved distribution blockers in the relevant existing docs.

## B — Core VM correctness

- [ ] **B.1 · P0 · Resource policy.** Classify parser, verifier, heap/array, stack, native, surface and RMS limits by representation, format, host budget or slice policy. Remove unjustified secondary caps with checked sizes and fallible allocation. Prove arrays larger than the old typed cap under an adequate budget (for example `int[1_048_577]`), correct negative/over-budget behavior with B.2, multidimensional roots, valid high-local/argument/handler classes, equivalent desktop/embedding defaults, and existing RMS save roundtrips.
- [ ] **B.2 · P0 · Allocation failures and GC.** Verify the CLDC 1.1 `Error → VirtualMachineError → OutOfMemoryError` hierarchy, and preserve catchable OOME at exhaustion without depending on a normal heap allocation. Cover object/array/native paths, GC retry, temporary roots and index consistency, catch/uncaught behavior, smaller allocation after recovery and separate negative-array behavior. Keep memory estimates consistent across categories with `0 <= freeMemory <= totalMemory`.
- [ ] **B.3 · P0 · Class resolution.** Resolve CLDC `Class.forName` at runtime for admitted guest/bootstrap classes without string-literal prediction. Prove runtime-only class names, missing classes, applicable initialization/errors and stable class identity. Measure startup and memory if preparation expands.
- [ ] **B.4 · P1 · Scheduler, monitors, verifier and interpreter parity.** Reproduce synchronized and abrupt completion behavior, verify applicable bytecode rules, and test hot/slow execution across arithmetic, conversion, branches, exceptions, allocation, calls and scheduling. Measure low-priority progress. Document behavior-affecting restore gaps and preserve the frozen legacy format.

## C — Embedding and platform readiness

- [ ] **C.1 · P0 · Configure before guest startup.** Make resource/device profiles, RMS and relevant host services available before construction and `startApp`. Verify existing RMS in both phases without overwrite, equivalent desktop/embedding behavior, early renderer and host-policy use, attachment errors, and distinct emulation and MIDlet lifecycle controls.
- [ ] **C.2 · P0 · Execution budgets.** Use a bounded scheduler slice within meaningful startup and frame budgets. Prove constructor and `startApp` beyond one slice, responsive wait/yield, distinct failure and exhaustion outcomes, and correct frame, virtual time and audio advancement.
- [ ] **C.3 · P0/P1 · Feature parity and host I/O.** Standalone `kilox-ffi` omits Symphonia while desktop enables it. The VM's `software-3d` feature is currently empty and `kilox-3d` is unconditional. Prioritize AAC parity with legal media proving PCM and status in equivalent builds and guest-visible unsupported behavior when the decoder is disabled. Document real feature meanings. Move HTTP time ownership to the host, record synchronous transport limits, and verify storage and audio status.
- [ ] **C.4 · P1 · Real target validation.** Prove a thin host binding on an actual Android device early with a legal MIDlet, lifecycle, input, RMS, audio, framebuffer, errors and shutdown. Keep one mutable VM owner. Record native desktop/platform coverage and validate iOS/Web separately when pursued.

## D — Modularity and maintainability

- [ ] **D.1 · P1 · Cohesive VM modules.** Extract focused private responsibilities as fixes touch oversized files. Demonstrate clearer ownership or fewer dependencies with behavior and lint checks.
- [ ] **D.2 · P1 · Crate boundaries.** Move concrete responsibilities only where they improve host neutrality, testing or platform support. Verify narrower coupling, an acyclic dependency graph, relevant targets and platform/GPU-free core defaults.
- [ ] **D.3 · P2 · Legacy Java implementations.** Retire duplicates incrementally when compatibility permits, starting with classes relevant to current work. Verify each class's API, exceptions and relevant performance. Preserve existing record data and the frozen checkpoint format.

## E — Compatibility and performance

- [ ] **E.1 · P0 proven defects / P1 expansion · Mascot Capsule V3.** Use original vendor contracts or independently established behavior for each fix. Verify mask-dependent pixels and valid/invalid cases with an independent multi-pattern fixture before changing pattern assignment. Fix independently demonstrable defects and record ambiguous or unverified MBAC/MTRA variants.
- [ ] **E.2 · P1 · Software 3D conformance.** Use the applicable JSR-184/239 and Khronos ES revisions. Prove expected pixels, errors and state for affected target, depth, clipping, projection, texture/mipmap, blend/fog, aliasing and readback behavior. Document differences and any tolerance before using software as a GPU comparison.
- [ ] **E.3 · P2 · Vendor compatibility.** Address supported Nokia Sound and packed graphics behavior first, then fonts and touch/profile features as justified. Prove capabilities per profile and select Nokia UI 2.0 APIs by guest need and primary evidence.
- [ ] **E.4a · P0 · MP3/AAC progress.** Distinguish EOF, recoverable errors, temporary work yield and terminal failures. Prove bounded callback work at a successful rewind with no output for both decoders, including large finite counts, truncation/unusable data and AAC zero-frame/non-target packets. Preserve valid short/finite/infinite playback, seek/restart and media status. Record which scenarios were reproduced and which were modeled.
  - The voice adapters stop after a rewind produces no PCM. AAC yields after bounded no-output packet work and resumes from the same source position. Counted test doubles cover empty rewinds, decode/demux errors and packet skips. Synthetic MP3/AAC clips verify PCM, loops and restart, and the truncated M4A fixture is rejected during preparation.
  - The mixer delivers typed preparation and playback failures to the host once per voice attempt, including during voice retirement. Desktop reports them off the audio callback. The reporting path distinguishes a missing AAC decoder from an invalid stream.
  - Desktop and embedding feed terminal failures back through the scoped player handle. Guest tests cover `CLOSED`, `ERROR` string data, event order, virtual input-stream cleanup and legacy checkpoint rejection while delivery is pending. Standalone embedding reports a missing AAC decoder to the guest while other voices keep playing.
  - Before closure, verify work inside individual decoder/demuxer calls and distinguish AAC short reads from clean EOF where the backend permits it.
- [ ] **E.4b · P0 · Live MIDI delivery.** Prove accepted events cross both VM and host boundaries in order and exactly once, through bursts above 256 with note, sustain, bank/program and control changes. Test repeated sync, delayed consumers, saturation, stop/restart and recovery without stuck notes or stale replay. Preserve JSR-135 MIDIControl contracts, bounded backlog and explicit overload behavior. Verify desktop and embedding or their shared path.
- [ ] **E.4c · P1 · Live MIDI resampling.** Preserve source phase and neighboring samples across buffers. Verify partitions, fractional ratios above and below unity, direct path/ratio transitions, lifecycle and real synth output where feasible against equivalent event timing.
- [ ] **E.4d · P1 · Audio callback discipline.** Prepare or hand off work outside the device callback if necessary. Instrument allocations, blocking and underruns with first playback, decode refill, variable buffers, format/seek changes, concurrent voices and lifecycle. Preserve E.4a/E.4b and equivalent facade/desktop behavior. Document measured guarantees and remaining decoder constraints.
- [ ] **E.4e · P1 · Measured optimization.** Use A.2 to select bottlenecks. Record before/after release measurements and verify unchanged semantics. Retain dense stable-ID heap lookup, current scheduler policy and the `Option<Value>` representation while they meet demonstrated needs.

## F — Host GPU backend

Keep wgpu optional and host-side, software selectable, and guest logical dimensions independent of internal 3D scale and physical presentation. Presentation WGSL effects leave guest pixels intact. Verify native/Web threading and actual device limits as relevant. New dependencies and major architectural changes follow [AGENTS.md](../AGENTS.md).

- [ ] **F.1a · P0 · Texture identity and lifetime.** Prove cross-API keys cannot alias at equal numeric identity/version. Verify mutation, authored mip levels, color-key variants, GC retention/eviction and disposal with stable ownership.
- [ ] **F.1b · P0 · Depth, targets and failures.** Require correct depth load/store, authored mips, target identity and explicit backend failures. Verify sequential occlusion, separate offscreen targets, active content across VM slices, clear/readback and invalidation on the software baseline and applicable backend paths.
- [ ] **F.2 · P1 · GPU presentation.** Present the software framebuffer with correct colors/layout, aspect and input mapping, nearest/optional linear sampling and an optional WGSL effect. Prove resize/recreation, disabled shader and unchanged guest readback, unavailable adapter/shader errors and software-only build/run. Record adapters and presentation overhead.
- [ ] **F.3 · P1 · Initial GPU 3D.** Implement common transformed geometry, textures, culling, depth, scissor/viewport and target operations. Verify independent triangle, texture, clipping and sequential depth results plus a legal guest, selectable fallback and surfaced device failures. Trace transfers to demonstrate GPU residency across draws.
- [ ] **F.4 · P1 · Fixed-function semantics.** Verify applicable blending, masks, alpha, fog, lighting/material, interpolation, texture state, depth and API-specific primitive/copy/readback behavior on GPU and software against independent expectations. Record unsupported states, tolerances and measured shader/pipeline overhead and reuse.
- [ ] **F.5 · P1 · HD 3D.** Demonstrate 1x and a higher internal scale with original guest geometry, UI, input and readback semantics. Derive limits from device and attachment budgets, handle excessive scales and compare memory/performance with software and GPU 1x.
- [ ] **F.6 · P1 · Mixed 2D/3D and offscreen sync.** Prove interleaved draw order, reused mutable offscreen targets, depth and guest pixel queries at supported scales using independent expected pixels. Trace bounded transfers and presentation without readback. Record platform-specific readback limitations.
- [ ] **F.7 · P1 · GPU lifecycle on real devices.** Exercise desktop and actual Android devices with legal guests, orientation/resize, suspend/resume, surface/device failure, fallback and shutdown. Document hardware/backend, shader validation, scale, recovery boundaries, GPU memory and frame times.
- [ ] **F.8 · P2, conditional · GPU/HD 2D.** Consider `Display2dSink` only for demonstrated compositing or HD geometry/text needs. Prove benefit and equivalent logical clipping, metrics, sampling, alpha, ordering and reads with a software path.

## Earlier work packages

The full WP-1–WP-6 plan remains in Git at `f5bc3d6`. The table retains the implemented foundations and maps remaining verification or work to the active items above.

| Earlier item | Foundation or remaining work | Active items |
| --- | --- | --- |
| T1.1 | Targeted Nokia/Mascot native GC pre-flight | B.2 |
| T1.2–T1.4 | Existing class-name heuristics, device properties and unified DeviceControl require targeted follow-up | B.3, A.3, C.3, E.3 |
| T1.5 | Targeted split borrows and projection guard | E.2, F.1 |
| T2.1–T2.3 | Dense heap with indexed lookup, priority aging, incremental rasterization, compact locals and isolated CRC | B.2, B.4, E.2, E.4e |
| T2.4 | Nonblocking audio lock acquisition and pause plumbing, with remaining callback and playback gaps | E.4a–E.4d |
| T3.1–T3.3 | Owned `Send + 'static` runtimes, host storage boundary, optional filesystem adapters and Rust embedding facade | C.1–C.4 |
| T4.1–T4.3 | Shared software-capable renderer abstraction, initial GLES state support, and partial MBAC/MTRA support | E.1, E.2, F.1a–F.4 |
| T5.1–T5.3 | Partial Nokia profiles and selective consideration of 2.0 | E.3 |
| T6.1–T6.3 | Feature-gated frozen checkpoint, migrated Random/Hashtable/Vector/Stack/Layer/Sprite and VM/MIDP crate split | B.4, D.1–D.3 |

## Evidence for closure

Use the repository gate and isolated CI checks as applicable. Report the exact commands, actual results, primary specification/version or independent evidence, changed contracts, limits and next concrete actions for partial items. Keep license decisions in [licensing.md](licensing.md), module contracts in [architecture.md](architecture.md), and milestones in [roadmap.md](roadmap.md).
