# Kilox Architecture

This document is the single source of truth for **Kilox's 11-crate workspace architecture**, host boundary contracts, and remaining technical debt.

## Design Principles

1. **Host-neutral, logical-resolution core:** The VM and MIDP runtime operate strictly in logical display coordinates (e.g., 240×320) and never own OS windows, GPU contexts, audio devices, or OS file handles. Hosts plug in via `kilox-host` traits and handle upscaling, HD 2D/3D rasterization, audio output, and storage.
2. **Modular scaling via `classlib/` + `NativeRegistry`:** Standard Java ME, JSR, and vendor classes live as clean-room Java in `classlib/src/` and call Rust only through `Op::NativeCall(NativeId)`—never by adding hardcoded `ClassId`/`Op` variants to the VM core.
3. **Memory safety & hostile-input discipline:** All 11 crates enforce `#![forbid(unsafe_code)]` and validate untrusted JARs, bytecode, descriptors, bounds, and arithmetic explicitly.
4. **Embeddable across platforms:** `HeadlessSession`, `MidletRuntime`, and `KiloxEngine` are `'static + Send` (owned `Arc<[u8]>`, `Send` host traits, `#[non_exhaustive]` public enums, zero `std::fs` without `fs`/`std-fs` features) so third-party Rust, Kotlin/Android (UniFFI), Swift/iOS (UniFFI), C, and WebAssembly frontends can embed Kilox cleanly.
5. **Determinism & virtual time by design:** All observable guest state lives inside VM structs, derived render caches are rebuildable from heap state, and all guest clocks flow from a single host-driven virtual timeline—keeping future save/load state, rewind, speedhack, and memory inspection straightforward without speculative scaffolding today.

## Current Workspace Layout (11 Crates)

```text
kilox/
├── crates/
│   ├── kilox-classfile/   # .class parser (v45.3–50.0), OwnedPackageArchive (Arc<[u8]>), JAD/Manifest
│   ├── kilox-host/        # Zero-dependency host traits & contracts (Surface, Presentation,
│   │                      # Key/Pointer/InputEvent, HttpTransport, PlatformRequestPolicy, RecordStorage, Renderer3d)
│   ├── kilox-graphics/    # Host-neutral 2D CPU rasterizer, PNG/JPEG/GIF decode, Unifont, Nokia 2D
│   ├── kilox-3d/          # Shared fixed-function software 3D rasterizer (M3G, GLES, Mascot Capsule)
│   ├── kilox-audio/       # Host-neutral PCM resampler/mixer & rustysynth SF2 MIDI synthesizer (optional `std-fs`)
│   ├── kilox-vm/          # Core VM engine: verify, stack_map, prepare, bundle, heap, gc, interpreter,
│   │                      # hot_loop, hot_ops, scheduler, classlib loader, NativeRegistry, in-memory RMS records,
│   │                      # and feature-gated `legacy-checkpoint` stack
│   ├── kilox-midp/        # MIDP session layer: HeadlessSession, MidletRuntime, DeviceProfile,
│   │                      # timeline, pacing, wall_clock, resource_streams, and optional `fs` RecordSlot
│   ├── kilox-ffi/         # Thin, zero-`std::fs`, `'static + Send` KiloxEngine facade (UniFFI/WASM/C ready)
│   ├── kilox-wgpu/        # WGSL presentation and native scalable Renderer3d
│   └── kilox-desktop/     # minifb or opt-in winit windowing, cpal audio, disk RMS saves
├── src/lib.rs             # Thin root `kilox` facade re-exporting workspace crates
├── classlib/              # Clean-room Java libraries (201 classes in src/, compile-only stubs/)
│   └── kilox-classlib.jar # Reproducible 48.0 JAR built via `python tools/build_classlib.py`
├── assets/fonts/          # Bundled GNU Unifont bitmap data & upstream licenses
└── tests/                 # Integration tests & clean-room Java fixtures
```

## Remaining Technical Debt (Tracked in `docs/AUDIT_EXECUTION_PLAN.md`)

- **Remaining legacy hardcoded classes:** `RecordEnumeration` (`rms_enumeration.rs`, coupled to `RecordStore`), `StringBuffer`, `Timer`, and `HttpConnection` remain in `kilox-vm`; `Random`, `Hashtable`, `Vector`/`Stack`, and `Layer`/`Sprite` have been migrated to `classlib/src/`.

## Host Boundary Contract

| Layer | Owns | Must Never Own |
| --- | --- | --- |
| Core (`kilox-vm` + `kilox-midp`, currently root `kilox`) | Bytecode frames, deterministic heap/GC, virtual clock, logical ARGB `Surface`, logical UI state, virtual audio PCM/MIDI streams, RMS record bytes | OS windows, GPU handles, native audio devices, OS threads/sockets, OS file handles (`std::fs`), real wall-clock calls (`Instant::now`) |
| Host (`kilox-desktop`, Android/iOS via `kilox-ffi`, Web/WASM) | Windowing, upscaling & HD 2D/3D GPU rendering, keyboard/touch/orientation mapping, audio output device, durable RMS storage (`RecordStorage`), HTTP/platform prompts, speedhack/rewind orchestration | Direct mutable pointers into VM heap internals |

### Presentation, Limits & 3D State Ownership
- **Tear-free display sampling:** Hosts sample completed frames via `HeadlessSession::presented_surface()`; while a `Canvas.paint()` is in progress, it returns the last completed raster.
- **Optional GPU presentation:** `kilox-wgpu` reads the completed logical `0xAARRGGBB` pixels into a reusable RGBA upload buffer and an `Rgba8UnormSrgb` texture. Presentation is opaque, like software desktop output. Sampling and CRT operate on linear RGB. The render target encodes sRGB once via an sRGB view or an explicit WGSL transfer for an 8-bit UNORM view. RGBA and BGRA views are both supported. The guest framebuffer supplies both guest readbacks and desktop PPM output. The presenter can also sample a same-device 3D color attachment through an sRGB view at its physical resolution. Desktop continues to present the completed logical framebuffer so that all LCDUI drawing is included.
- **Desktop GPU window ownership.** The desktop `wgpu` feature enables `winit` window events and safe shared window handles. The same physical viewport drives letterboxing and guest mouse/touch mapping. Desktop reconfigures on resize and recreates a lost window surface. Device loss reports an error. Software is the default for both window presentation and 3D. With `--renderer gpu --3d gpu`, the presenter and renderer share the surface-compatible device, queue, and device-loss callback. The desktop initializes them before booting the guest. Headless smoke and software-window runs with GPU 3D use an offscreen device.
- **Host-supplied limits:** Desktop and `kilox-ffi` share the `Large` heap profile and archive admission defaults. Hosts configure archive and heap ceilings independently via `MidletLimits`. Arrays use Java's `int` length and an aggregate payload budget of 32 MiB by default on both frontends. Payload buffers are allocated on demand.
- **Other resource bounds:** Archive byte and entry counts are admission policy. Class-file widths and the frozen checkpoint encoding are representation bounds. Verifier locals, operand stack and handlers, VM frame depth, native codec and surface ceilings, and RMS capacity are Kilox resource policies. `MAX_RUN_STEPS` limits work per scheduler call.
- **Embedding startup:** `EngineConfig` supplies limits, device profile, RMS, SoundFont and an optional renderer to `KiloxEngine::prepare_runtime` or `prepare_runtime_for_class`. Preparation also allows the host to install a platform request policy before calling `boot`. Emulation `pause` / `resume` are independent of the explicit AMS lifecycle requests.
- **Embedding execution budgets:** `boot` allows 500,000 scheduler steps per startup hook per call by default, and `step_frame` allows 250,000 per frame. Both split work at the VM's `MAX_RUN_STEPS` boundary and report budget exhaustion and quiescence separately from typed failures. The host advances virtual time once per call. Frame audio is synchronized after the final slice.
- **Compressed audio failures:** Desktop and embedding report mixer failures using the scoped player handle from a submitted voice. The VM closes the player, schedules `InputStream.close()` where applicable, and delivers `PlayerListener.ERROR` in order through the guest scheduler. Legacy checkpoints reject this transition while cleanup or error delivery is pending.
- **AAC capability:** Desktop and `kilox-ffi` enable AAC by default. The FFI `aac` feature enables only the audio decoder and can be disabled with `default-features = false`. The hosts declare support before guest startup so MMAPI reflects it in capability queries and rejects unsupported AAC at player creation. Low-level hosts can declare their own AAC support when consuming exported voices.
- **3D texture ownership.** M3G, EGL/GLES and Mascot Capsule share the host-neutral `Renderer3d` contract, with `SoftwareRenderer3d` as the default backend. A `TextureKey` includes an API-specific backing object ID, representation and revision. Derived caches keep weak ownership and drop entries when VM GC collects the backing object. GLES uploads authored mip levels in order. M3G generates its mipmaps from the base image.
- **3D target ownership.** Immediate draws load and store the supplied VM color and depth attachments. Offscreen targets identify their LCDUI image or M3G backing pixels. A bound M3G pass keeps pending color and depth across scheduler slices and resolves color on release. Backend failures surface as typed VM execution errors. Legacy checkpoints reject unresolved M3G passes because the frozen encoding has no pending-pass state.
- **Native GPU 3D.** `WgpuRenderer3d` uses `Rgba8Unorm` and `Depth32Float` attachments. Straight ARGB channels become RGBA bytes with no color-space conversion at the 3D boundary. A bound pass imports existing pixels at bind when supplied and reads color once at release if requested. Clear and draw load/store the GPU attachments in queue order across scheduler slices. Immediate draws use independent attachments, import caller depth through a shader, and require adapter support for depth texture-to-buffer copies when depth is requested. `TransferStats3d` counts logical CPU/GPU color/depth transfers independently of vertex, background and texture uploads.
- **Internal GPU 3D scale.** Only screen attachments scale. Viewport and clip are expressed in logical coordinates, scissors and raster dimensions use physical pixels, and HD points and lines expand to one logical pixel in width. The 64 MiB limit is per attachment set, computed as `(width * scale) * (height * scale) * (4 color bytes + optional 4 depth bytes)`. Each renderer may retain one bound set and one immediate set plus logical transfer scratch. Invalid scales return `InvalidDimensions` before target allocation. Desktop validates with depth included.
- **HD screen resolve.** The GPU replicates each supplied logical color/depth sample into a physical block. A bound screen release averages each color channel in that block, rounding ties up. An immediate draw resolves color and depth from the same texel at block offset `floor(scale/2)` on both axes. The VM still supplies logical pixels for the next immediate draw, so subpixel history does not survive that boundary. The backend exposes borrowed bound and immediate screen color textures while retained. The VM, offscreen texture reuse and presentation input keep logical dimensions.
- **GPU fixed-function state.** Triangle lists, strips, fans, points, lines, line strips and loops are assembled into three hardware topologies. WGSL lights vertices in eye space, supports flat, smooth and toon color, and combines two texture units in order before fog and alpha test. The texture cache follows shared ownership rules, including generated and authored mip levels. The pipeline cache keys topology, depth, culling/winding, color mask, blending, and whether the fragment shader writes biased depth. Lighting, texturing, fog, interpolation and the offset coefficients are uniforms.
- **3D conformance tolerances.** Computed color probes allow one RGBA8 step per channel. Native WebGPU lines can differ from software's half-open major-axis coverage at edges and endpoints. HD lines use rectangular coverage. The shared polygon-offset unit is `1/65535`, with slope measured per logical pixel. Both paths use eye Z for fog and the existing Micro3D normal-based environment mapping. Micro3D V3 SDK docs specify the effect and its parameters. Precise handset texgen and toon quantization remain unverified.

### Device Profiles & Capability Advertising
- Hosts select a `DeviceProfile` before launch (desktop defaults to `SonyEricssonK800i`; `--device generic` selects the generic identity).
- System properties (`microedition.m3g.version`, `microedition.media.version`, `com.nokia.mid.ui.version`, etc.) must accurately reflect implemented capabilities for the selected profile—never advertise touch-only or stubbed APIs on keypad profiles.
