# Kilox development execution plan

This is the single active execution board based on the consolidated audit Revision 2 (2026-12-02). External audit prose is reference-only; recheck findings against the current checkout and primary specs before editing. Follow [AGENTS.md](../AGENTS.md) for engineering, clean-room, verification and publication rules.

## Execution discipline (anti-gold-plating & primary evidence)

- **Primary specs first (original language, never guess):** Before changing guest-visible JVM/CLDC/MIDP/JSR/vendor semantics, verify the exact target revision from primary authoritative sources (Oracle CLDC 1.1 / JSR-139, JSR-118, JSR-135, JSR-184, JSR-239 & Khronos OpenGL ES 1.1, and original vendor SDK docs in their original language—e.g. original Japanese HI Corporation docs for Mascot Capsule, never relying on community translations or memory). If primary evidence is missing for a detail, stop and record the ambiguity instead of guessing.
- **Simplest complete fix first (1–2 focused commits per sub-task):** Fix the verified root cause directly. Do not build multi-crate abstractions, elaborate mock frameworks, or speculative protocols for un-reproduced edge cases.
- **Close pragmatically & stay honest:** Once the core failure mode and observable guest/host behavior are fixed and tested, mark the task `[x]` and note any residual theoretical edge cases in one line rather than stalling across 4–5+ commits.
- **Real-workload compass (clean-room black-box testing):** Specs define correctness, while black-box smoke tests against a local external MIDlet corpus (never committed to git, never decompiled, never patched with per-game hacks) determine priority among P1/P2 items. Always reproduce real-world defects with independent clean-room fixtures in `tests/`.

## Order and dependencies (High-Impact First)

1. **Embedding & Quick Wins (`C.3` AAC parity → `C.1` → `C.2`):** Standalone AAC parity, pre-boot host configuration with desktop-aligned heap limits, and sliced boot/frame budgets are verified.
2. **Core VM Blockers (`B.1` → `B.2` → `B.3`):** Reconcile arbitrary resource caps, implement catchable CLDC `VirtualMachineError → OutOfMemoryError` recovery, and replace the `O(N^2)` `Class.forName` literal-guessing heuristic with real runtime resolution.
3. **Pragmatic Live MIDI Fix (`E.4b`) + Real-Game Check:** Fix the two real loss points in `live_midi.rs` / `midi_device.rs` in one focused increment, then re-test representative real 2D/3D/audio MIDlets locally to rank remaining `B.4`, `E.1–E.3`, and `E.4c/d` work by actual impact.
4. **Real Target & Early GPU Deliverable (`C.4` Android minimal PoC + `F.2` GPU presentation):** Prove an end-to-end Android build early and ship optional `wgpu` framebuffer presentation + WGSL post-processing without waiting for GPU 3D.
5. **GPU 3D Prerequisites & Backend (`F.1a` + `F.1b` → targeted `E.2` → `F.3–F.7`):** Start `WgpuRenderer3d` only after renderer contracts (`F.1a/F.1b`) are clean and software 3D renders real 3D test games accurately as ground truth.
6. **Ongoing (on-demand alongside active work):** Close `A.1` once Ubuntu CI runs on GitHub; run `A.2`, `A.3`, `D.1–D.3`, and `E.4e` incrementally when triggered by active work or release gates.

## A — Verification and evidence

- [ ] **A.1 · P0 · CI and standalone features.** The original workflow selected only the facade for lint and tests and targeted `main`. Root test dependencies enable checkpoints, and a workspace build can enable desktop audio features for the embedding facade. The revised workflow targets pushes and PRs for `dev` and `main`, checks classlib reproducibility with Java 17, installs Ubuntu audio/window prerequisites, and runs workspace format, lint, docs and tests. Isolated invocations cover production facade defaults and no defaults, standalone embedding build/smoke tests, standalone audio with and without AAC, and explicit legacy VM tests. Windows baseline passed all 936 workspace tests and the isolated checks. Confirm the Ubuntu job when the workflow is available on GitHub before closing A.1.
- [ ] **A.2 · P1 · Reproducible performance baseline.** Use legal guest fixtures and release builds for relevant VM throughput and allocation/GC pauses, scheduling responsiveness, startup/build time, 2D/3D and audio. Record workload, hardware, toolchain/features, resolution, warmup, variance and limitations so changes can be compared.
- [ ] **A.3 · P1 · Capability and release provenance.** Verify profile properties and advertised APIs against actual behavior and original specs. Document partial/stub/unsupported behavior and evidence confidence. Before release, verify the exact locked packages and distribution features, including AMR upstream attribution and notices and Symphonia's MPL secondary-license conditions. Record unresolved distribution blockers in the relevant existing docs.

## B — Core VM correctness

- [ ] **B.1 · P0 · Resource policy.** Array lengths use the Java `int` representation and the configured aggregate byte budget. Desktop and FFI share archive and heap defaults. Regressions cover `int[1_048_577]`, multidimensional allocation and RMS roundtrips. Verify catchable over-budget behavior with B.2. Audit the remaining verifier, stack, native, surface and RMS limits by representation, format, host budget or slice policy, with boundary proofs for locals, arguments and handlers. [JVMS §2.5.3 and §6.5](https://docs.oracle.com/javase/specs/jvms/se8/html/jvms-6.html#jvms-6.5.newarray).
- [x] **B.2 · P0 · Allocation failures and GC.** MIDlet heaps preserve a VM-owned `OutOfMemoryError` record for dispatch after allocation pressure. Regressions cover object, array and native allocation, GC retry, saved roots, uncaught errors, smaller allocations after recovery, negative dimensions and the CLDC memory-query invariant. Legacy checkpoint encoding uses the existing object and trace fields. [CLDC 1.1 OutOfMemoryError](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/OutOfMemoryError.html). [JVMS §2.5.3](https://docs.oracle.com/javase/specs/jvms/se8/html/jvms-2.html#jvms-2.5.3).
- [ ] **B.3 · P0 · Class resolution.** Resolve CLDC `Class.forName` at runtime for admitted guest/bootstrap classes without string-literal prediction. Prove runtime-only class names, missing classes, applicable initialization/errors and stable class identity. Measure startup and memory if preparation expands.
- [ ] **B.4 · P1 · Scheduler, monitors, verifier and interpreter parity.** Reproduce synchronized and abrupt completion behavior, verify applicable bytecode rules, and test hot/slow execution across arithmetic, conversion, branches, exceptions, allocation, calls and scheduling. Measure low-priority progress. Document behavior-affecting restore gaps and preserve the frozen legacy format.

## C — Embedding and platform readiness

- [x] **C.1 · P0 · Configure before guest startup.** Both FFI preparation paths accept host configuration before guest code. Desktop and FFI default to the Large heap preset. The embedding fixture sees existing RMS in the constructor and `startApp` with the same values as the direct runtime and no persisted-byte changes. It also verifies constructor renderer and policy calls, MIDI PCM with the configured SoundFont, typed attachment errors, and separate emulation and AMS lifecycle controls. [MIDP lifecycle and platform requests](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html). [MIDP RecordStore](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordStore.html).
- [x] **C.2 · P0 · Execution budgets.** FFI spends configurable boot and frame budgets in `MAX_RUN_STEPS` slices. Guest fixtures verify constructor and `startApp` completion across slices, yield and timed wakeup, separate budget/wait/fault outcomes, completed framebuffer publication, and single virtual time and audio advancement per call. [CLDC 1.1 Thread.sleep and yield](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Thread.html). [MIDP Canvas event delivery](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html).
- [x] **C.3 · P0 · AAC feature parity.** Desktop and standalone `kilox-ffi` enable AAC by default. Isolated FFI tests prove AAC-only PCM and guest capability discovery with AAC enabled, and `MediaException` for streams and locators with AAC disabled. AMR in 3GPP remains playable. Neither isolated FFI build enables filesystem adapters. [JSR-135 Manager](https://docs.oracle.com/javame/config/cldc/opt-pkgs/api/mm/jsr135/javax/microedition/media/Manager.html). [RFC 3839 §1](https://datatracker.ietf.org/doc/html/rfc3839#section-1).
- [ ] **C.3b · P1 · Remaining feature contracts and host I/O.** The VM's `software-3d` feature is currently empty and `kilox-3d` is unconditional. Document real feature meanings. Move HTTP time ownership to the host, record synchronous transport limits, and verify storage and audio status.
- [ ] **C.4 · P1 · Real target validation.** Prove a thin host binding on an actual Android device early with a legal MIDlet, lifecycle, input, RMS, audio, framebuffer, errors and shutdown. Keep one mutable VM owner. Record native desktop/platform coverage and validate iOS/Web separately when pursued.

## D — Modularity and maintainability

- [ ] **D.1 · P1 · Cohesive VM modules.** Extract focused private responsibilities as fixes touch oversized files. Demonstrate clearer ownership or fewer dependencies with behavior and lint checks.
- [ ] **D.2 · P1 · Crate boundaries.** Move concrete responsibilities only where they improve host neutrality, testing or platform support. Verify narrower coupling, an acyclic dependency graph, relevant targets and platform/GPU-free core defaults.
- [ ] **D.3 · P2 · Legacy Java implementations.** Retire duplicates incrementally when compatibility permits, starting with classes relevant to current work. Verify each class's API, exceptions and relevant performance. Preserve existing record data and the frozen checkpoint format.

## E — Compatibility and performance

- [ ] **E.1 · P0 proven defects / P1 expansion · Mascot Capsule V3.** Use original vendor contracts or independently established behavior for each fix. Verify mask-dependent pixels and valid/invalid cases with an independent multi-pattern fixture before changing pattern assignment. Fix independently demonstrable defects and record ambiguous or unverified MBAC/MTRA variants.
- [ ] **E.2 · P1 · Software 3D conformance.** Use the applicable JSR-184/239 and Khronos ES revisions. Prove expected pixels, errors and state for affected target, depth, clipping, projection, texture/mipmap, blend/fog, aliasing and readback behavior. Document differences and any tolerance before using software as a GPU comparison.
- [ ] **E.3 · P2 · Vendor compatibility.** Address supported Nokia Sound and packed graphics behavior first, then fonts and touch/profile features as justified. Prove capabilities per profile and select Nokia UI 2.0 APIs by guest need and primary evidence.
- [x] **E.4a · P0 · MP3/AAC progress (pragmatically closed).** Voice adapters stop after an empty rewind, AAC yields/resumes after bounded no-output packet work, and both desktop and embedding report terminal playback failures back to the guest (`Player.CLOSED`, `PlayerListener.ERROR`, input-stream cleanup, legacy checkpoint guard, and standalone missing-AAC reporting). Counted doubles plus synthetic MP3/M4A and truncated M4A fixtures pass. Residual external decoder/demuxer internal bounds (e.g., Symphonia single-call work or short-read vs EOF distinctions) are deferred to `E.4d` only if reproduced in real workloads.
- [ ] **E.4b · P0 · Live MIDI delivery (keep minimal, 1 commit target).** Fix the two concrete loss points (`midi_device.rs` eviction at 256 and `live_midi.rs` advancing `last_seq` past unqueued events) so accepted events cross VM and host boundaries in order without silent drop, with explicit bounded-backlog handling and clean stop/restart reset. Avoid building a speculative event-broker framework.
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
