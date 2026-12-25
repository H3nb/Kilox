# Kilox Rust embedding example

Run from the repository root or extracted source workspace with Rust 1.95 or newer. For the minimal archive select `--no-default-features`. The verification script requires the complete repository.

```sh
cargo run --locked --manifest-path examples/rust-sdk/Cargo.toml
cargo run --locked --manifest-path examples/rust-sdk/Cargo.toml --no-default-features
python tools/verify.py --only sdk2
```

This [independent Cargo project](Cargo.toml) uses a single local path dependency on `../../crates/kilox-ffi`. The [headless example](src/main.rs) drives a clean-room MIDlet with a simulated clock. The [integration test](tests/embedding.rs) checks input, pixels, PCM and checkpoints. The fixture belongs to this checkout. For a separate app, pass your own JAR bytes and adjust the dependency path. Registry distribution has not been tested.

## Run a session

1. Call `KiloxPackage::inspect(jar, jad)` for a library view. Missing standalone identity fields return `None`. Entries start at 1 and stop at the first gap. Inspection rejects malformed entries in that sequence. It checks metadata without preparing classes or proving playability. For custom archive budgets use `inspect_with_limits` and pass the same limits at startup. Request encoded icons with `read_icon(jar, number, max_bytes)`. Also bound image dimensions in your decoder.
2. Start with `EngineConfig::default()`, choose a device profile and install only permitted services. Pass it to `KiloxEngine::prepare_runtime` with the original bytes and selected number. Keep one owner. You can move the engine between threads and must serialize access. Keep UI and audio devices outside the engine. Use `capabilities()` to check the effective profile, codec features and current attachments. A transport may refuse a request even when installed.
3. Submit input in logical coordinates and call `advance(elapsed_ns)` once per host tick. Use elapsed monotonic time in a real host. During startup, constructor and first activation have separate budgets. `is_booting()` stays true through waits even when the MIDlet reports Active. Return to the host on `Quiescent` or `BudgetExhausted`. The tick finishing startup does not spend a frame budget. Hosts needing explicit phases may still use `boot` followed by `step_frame`. Never submit the same elapsed interval twice.
4. Use `logical_size()` or the tick dimensions for layout. With GPU residency, tick dimensions now remain logical while `framebuffer_dimensions()` can return (0, 0). Check `framebuffer_surface()` before uploading pixels. Borrowed row-major `0xAARRGGBB` words are valid until the next mutable call. Use a host renderer for resident frames.
5. Schedule stereo i16 pulls at `audio_sample_rate()`, default 44,100 Hz. Requests are clamped to 8,000–192,000 Hz, including a new upper bound. Preserve fractional sample credit when pacing video and audio at different rates. The return value counts stereo frames. Supply an even buffer length and queue the returned samples on the host. `has_active_audio` can be true during silence. The example uses a generated tone.
6. `pause()` suspends emulation. `request_midlet_pause()` and `request_midlet_start()` schedule guest hooks and need further ticks. To shut down, resume emulation if paused, finish any pending activation, request unconditional destruction and drive until `is_finished()` or a host deadline. A destroyed state can still have cleanup pending. Stop device delivery before dropping the engine.

## Devices and LCDUI

- Move the single `take_audio_puller()` result to the device thread. `pull_pcm` writes complete stereo frames, zeroing odd tails and returning silent frames under contention. Engine pulls return zero and silence during the lease. Stop callbacks and drop the puller before reacquiring. An orphaned puller writes silence. Use `EngineConfig::midi_config` to choose `MidiSynthConfig::low_spec()` before preparation.
- `set_sound_bank` preserves the renderer, stream cursors, MIDI position, queued messages and delivered sequences. Active and parked notes retrigger with the last tracked channel settings. Sample phase, release tails and effect history reset. Removal discards MIDI voices and acknowledges delivered messages. After reselecting a bank, advance to synchronize remaining inputs.
- Compare `frame_generation()` for inequality after each tick. A publication may have identical pixels. Restore and `invalidate_presentation()` force a refresh. `cpu_frame()` borrows tight logical rows without readback. For GPU residency use host presentation or request a potentially blocking `read_cpu_frame()`. ARGB words on little-endian hosts have BGRA byte order.
- Install `queue_device_feedback()`, `queue_clipboard()` and `queue_platform_requests(classifier)` only for supported services before boot. Keep classification synchronous and avoid reentry. Call `drain_events` after each advance including boot. It appends to a reusable vector. Handle overflow, clear the vector after processing and discard prior prompts on restore. The queue holds 64 ordinary events with separate control notices. Oversized clipboard copies above 8192 UTF-8 bytes report overflow. Concurrent requests are already submitted. Authorize external actions in the host. For a deferred request retain the latest ticket until cancellation or replacement and call `respond_platform_request` after exit.
- Fetch `ui_snapshot()` on demand and pass its revision to `activate_command`. Enumerate `text_input(slot)` from zero until None. Pass the selected target to `open_text_input`, then respond to `TextInputOpened` with `submit_text_input(request_id, Some(value))` or None to cancel. IDs and tickets belong to one engine. Drain close before reopening. Respect UTF-16 unit limits and never log private values. Invalid edits leave the prompt open. Retry after resume or earlier queued input has run if the same target is still active. Stale responses return false. Accepted edits take effect at the current virtual tick before later keys.

## Portable audio and diagnostics

Drop the previous device puller before `open_audio_device(rate, bank)`.
The new puller handles interleaved i16, u16 and f32 device buffers, including
mono output. A device change rebuilds audio at the guest position and retains
the configured MIDI synthesis settings. Use `set_sound_bank_bytes` for a bank
change alone. Neither operation requires Workbench.

Use `ErrorKind` for control flow and `FfiError::diagnostic` for sanitized user
messages. Low-level typed causes live under `kilox_ffi::diagnostics`. Previous
root imports and immediate-boot helpers remain available during the preview.

## Persistence and failures

Attach a `RecordStorage` before startup or import a package-bound RMS image into a fresh unattached engine. Export committed data using `export_rms_bytes()`. Use `package_digest()` as the JAR identity. Checkpoints from `save_state()` include guest execution and require compatible program layout and geometry. A rejected `load_state()` leaves the session and durable RMS unchanged. Successful restore replaces RMS too. Inspect `take_restore_audio_warning()` after success and discard any pre-restore PCM queued by the host.

Branch on `FfiError::kind()` and keep the original typed cause. Handle future variants with a fallback. Correct invalid input or lifecycle ordering before retrying. For a host or storage error check permissions, attachments and backend status. Reduce work on a limit error. Guest faults require restoring a valid checkpoint or replacing the engine. Audio reporting can fail after a tick made progress, so avoid replaying elapsed time blindly. See [recovery guidance by category](../../crates/kilox-ffi/src/error.rs).

## Verified scope

| Target | Features | Evidence |
|---|---|---|
| Windows x86-64 MSVC | Default and defaults disabled | Headless execution and external integration test |
| Android ARM64 | Default | Cargo cross-check only |
| wasm32-unknown-unknown | Defaults disabled | Cargo cross-check only |

Default features enable AAC and bundle a SoundFont. Neither configuration selects a MIDI bank automatically. Set `config.sound_bank` before preparation. `SoundBank::builtin()` requires the bundled feature and custom SF2 import requires unwind support. The example forwards the facade defaults through its own `default` feature. Mobile device behavior, browser presentation, foreign-language bindings and registry packaging are outside these checks.
