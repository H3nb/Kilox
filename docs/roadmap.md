# Kilox Roadmap

Development is organized around **concrete, observable milestones** rather than abstract checklists.

## Phase 0 — Repository & Worktree Consolidation (Done)
- Preserve unique WIP from legacy Codex worktrees on local archive branches.
- Remove obsolete worktrees so only one clean workspace remains.
- Consolidate active development on the local `dev` branch while keeping `main` untouched until ready for publication.

## Phase 1 — Documentation & Workflow Reset (Done)
- Archive historical prototyping logs and specs into `docs/archive/`.
- Establish lean, clear living docs and updated [AGENTS.md](../AGENTS.md) rules.

## Phase 2 — Minimal Desktop Runner (`kilox-desktop`) (Done)
- Built `crates/kilox-desktop` as a separate workspace crate on top of `MidletRuntime` and `Presentation`.
- Supports manifest-based `.jar`/`.jad` launch (`--midlet`, `--jad`) and direct `--class` launch, scaled desktop window output, MIDP keyboard/softkey/pointer input, pause (`P`), and headless `--smoke-ticks` / `--dump-ppm` diagnostics.
- Verified on bundled Form, Canvas, GameCanvas, and GraphicsDrawing MIDlet fixtures.

## Phase 3 — Modular Refactor & Cargo Workspace (Done)
- Extracted independent workspace crates with one-way dependencies and `#![forbid(unsafe_code)]`:
  - `crates/kilox-classfile` (`.class`, ZIP/JAR, manifest, JAD)
  - `crates/kilox-host` (zero-dependency `Surface`, `Presentation`, input, HTTP, platform-request traits)
  - `crates/kilox-graphics` (2D CPU rasterizer, PNG decode, Unifont text, Nokia UI graphics)
- Split the 28,242-line `src/execution.rs` monolith into a ~160-line module hub + focused submodules (`types`, `bytecode`, `class_env`, `verify`, `prepare`, `bundle`, `state`, `interpreter`, `scheduler`, `tests`).
- Isolated the frozen 91-version legacy checkpoint matrix, codec, and validators into `src/execution/checkpoint/` so normal VM development no longer touches checkpoint boilerplate.
- Verified with `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, all library unit tests, core integration suites, and `kilox-desktop`.

## Phase 4 — Scalable Runtime: `classlib/` Java + `NativeRegistry` (Done)
- Built reproducible clean-room Java build pipeline (`tools/build_classlib.py` + `classlib/stubs/` + `classlib/src/` -> `classlib/kilox-classlib.jar`, CLDC 1.1 version 48.0, zero JDK runtime dependency).
- Added generic `NativeRegistry` (`src/execution/natives.rs`) dispatched via a single `Op::NativeCall` opcode and on-demand bootstrap loader (`src/execution/classlib.rs`) with proper bootstrap vs guest package isolation (`ClassEnvironment::is_bootstrap_class`).
- Shipped 4 high-impact CLDC/MIDP classes directly in `classlib/` without adding any `ClassId`, `ObjectBody`, or checkpoint versions:
  - `javax.microedition.lcdui.game.LayerManager` (100% pure Java)
  - `javax.microedition.lcdui.game.TiledLayer` (Java + 1 `NativeRegistry` size hook)
  - `java.lang.Runtime` (Java + `freeMemory`/`totalMemory` native hooks + MIDP `SecurityException` on `exit`)
  - `java.util.Date` (100% pure Java)
- Enabled explicit standard `RuntimeException` subclass constructors (`IllegalArgumentException`, `IndexOutOfBoundsException`, `SecurityException`, etc.) across guest & classlib code.
- Verified end-to-end with `tests/classlib_runtime_tests.rs` (pixel-exact `TiledLayer` + `LayerManager` rendering & animated tile switching + `Runtime`/`Date`), `build_classlib.py --check`, strict workspace Clippy, and `kilox-desktop`.

## Phase 5 — Real-World Game Compatibility & Mobile Hosts (In Progress)
- **Completed:**
  - CLDC 1.0 / MIDP 1.0 suite admission, JVMS §4.2.2 obfuscator identifier support, generic verifier constructor handling, `nop` opcode, `static synchronized` methods, and raised MIDlet code/stack/exception-handler limits.
  - Clean-room Nokia UI & Sound extension in `classlib/` (`com.nokia.mid.ui.FullCanvas`, `DirectGraphics`, `DirectUtils`, `com.nokia.mid.sound.Sound`, `SoundListener`) wired via `NativeRegistry` to `kilox-graphics::nokia`.
  - Additional CLDC wrappers & exceptions in `classlib/` (`Character`, `Boolean`, `Short`, `OutOfMemoryError`, `UnsupportedEncodingException`, `InterruptedIOException`).
  - Allocation-free preparation diagnostics (`kilox::execution::last_prepare_error_detail`) surfaced in `kilox-desktop` so missing classes, methods, and fields are reported explicitly.
  - Extended CLDC/MIDP compatibility layer: `(String)` constructors across all standard bootstrap `Throwable` subclasses, `Display.vibrate`/`flashBacklight`/`callSerially`/`isColor`/`numColors`/`numAlphaLevels`, `Canvas.hasRepeatEvents`/`isDoubleBuffered`, `RecordStore` metadata (`listRecordStores`, `getSizeAvailable`, `getNextRecordID`, `getSize`, `getVersion`, `getLastModified`, `getName`), `String` charset constructors & `getBytes(String)`, `StringBuffer.append/insert(float/double)`, `PrintStream.print/println(Object)`, `Object.wait`/`notify`/`notifyAll`, `Thread.join`/`activeCount`, `Hashtable.keys`/`elements`, `HttpConnection` headers/metadata, `DeviceControl.startVibra`/`stopVibra`/`flashLights`, plus clean-room `Ticker`, `TimeZone`, and `Calendar` in `classlib/`.
  - VM hot-loop & GC preflight optimizations: memoized incomplete-object GC scanning (`incomplete_clean`) to eliminate per-instruction mark-sweep scans during constructors, active-monitor/player index tracking and exit-only synchronized frame release tracking (`exited_sync_receivers`), O(1) `object_index` fast path, zero-clone `Call`/`CallInstance`/`GetField`/`PutField` dispatch, `IntFrame` buffer pooling (`frame_scratch`), O(1) cached `user_instance_field_slots`, cached interned `StringLiteral` lookup, zero-alloc interface assignability fast path, and class-initialization status flag caching.
  - Durable disk RMS saves & desktop SF2/PCM audio: bounded SMF MIDI parser & tempo-accurate clock in `src/execution/media/midi.rs`, `audio/midi` / `Manager.playTone` / `Session::playing_midi()` support, new `kilox-audio` workspace crate (`rustysynth` SF2 MIDI synthesizer + linear PCM resampler/mixer), automatic `RecordSlot` persistence (`--save-dir` / `--no-save`), and `cpal` audio output (`--soundfont` / `KILOX_SOUNDFONT` / `--no-audio`) in `kilox-desktop`.
  - LCDUI Screen/Item, charset I/O, and verifier compatibility: `InputStream.read(byte[])` alongside `HttpConnection`, `Canvas.getKeyName`, `StringBuffer.insert(int, int)`, `System.exit` (`SecurityException`), `Thread(String)` / `Thread(Runnable, String)`, multi-charset `InputStreamReader(InputStream, String)` (ISO-8859-1 / UTF-8 / US-ASCII / UTF-16BE / UTF-16LE), `Image.createImage(Image)`, `Graphics.getDisplayColor`, `Displayable.setTitle`/`getTitle`/`setTicker`/`getTicker`, `Item` command hooks, clean-room `Gauge`, `ImageItem`, `ItemCommandListener`, and `TextBox` in `classlib/` with `UiState` command/render wiring, plus liveness-aware CLDC `StackMap` dead-local `Top` validation and forward exception-handler uninitialized-local verification.
  - Commercial compatibility & runtime reliability fixes (500-game stratified smoke sweep: 69.4% -> 87.8% passing 60 ticks, 62.8% -> 78.4% rendering frames, 0 regressions): synchronized root-activation & UI callback monitor acquisition (`pending_sync_entry`), post-`super()` subclass receivers in constructors (`monitorenter`/`monitorexit`, `Thread.start`, `TimerTask`, `Layer`/`Sprite`), uncaught UI callback retirement & `Display.callSerially` -> `Canvas.serviceRepaints()` waiter partitioning, runtime error diagnostics (`last_runtime_error_detail`), clean-room `classlib/` additions (JSR-120 WMA `MessageConnection`/`Message`/`TextMessage`/`BinaryMessage`/`MessageListener`, JSR-135 `GUIControl`/`VideoControl`/`RateControl`/`TempoControl`/`MIDIControl`/`ToneControl`, `SocketConnection`, `FileConnection`, `Spacer`, `CustomItem`, `Float`, `Double`, `OutputStreamWriter`), and VM methods (`AlertType.playSound`, `Form.append(Image)`, `Item.getLayout`/`setLayout`, `StringItem(String, String, int)`/`getAppearanceMode`, `StringBuffer.insert(int, Object/boolean)`/`reverse`, `Connector.open*Stream`, `Graphics.getGrayScale`, `Sprite.setImage`, `RecordStore.openRecordStore(4-arg)`, `*IndexOutOfBoundsException(int)`).
- **Next:**
  - Wire Nokia `com.nokia.mid.sound.Sound` synthesis/WAV hooks and additional MMAPI player control backends if needed by commercial games.
  - Build a clean C/FFI or Rust binding layer in `kilox-host` and bring up Android/iOS host frontends sharing the same core crates.
  - Revisit generic single-format save-state/rewind once gameplay is stable.
