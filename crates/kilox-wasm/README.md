# Kilox Web SDK preview

Serve one extracted variant from an immutable same-origin subdirectory on HTTPS or localhost. Keep the files together. Use JavaScript module MIME types and `application/wasm`. Allow same-origin worker, script and connect sources and `'wasm-unsafe-eval'` for scripts. No bundler, COOP/COEP or runtime npm package is required. Serve only the runtime directory and example publicly, with separate access to notices and corresponding source. Never serve a different build over a cached path.

Open `example/index.html` for a local JAR picker. In an existing application import after mounting the canvas or load the module during SSR and call prepare in a secure browser window.

```js
import { createKilox } from './index.js'
const sdk = await createKilox({variant:'minimal'}) // match the selected ZIP
const suite = await sdk.inspect({jar:file})
const player = await sdk.prepare({jar:file,canvas,midlet:suite.entries[0].number})
player.onEvent(e => { status.textContent = e.type })
await player.start()
soundButton.onclick = () => player.enableAudio().catch(showError)
stopButton.onclick = () => player.close().catch(showError)
```

Use the accompanying index.d.ts as the public contract. Standard includes AAC and the built-in MIDI bank. Minimal omits both. Custom SF2, guest networking, OS files, clipboard, URL launches, haptics and lights are disabled. An icon is encoded untrusted data. Check type and decoded dimensions before displaying it. Never insert guest text as HTML.

- Supply File, Blob or Uint8Array. Limits are 16 MiB JAR, 64 KiB JAD, 512 KiB icon, 1,048,576 logical pixels, 8 MiB RMS and 64 MiB state. Library inspection uses a temporary Worker per call. Limit concurrent imports. Use AbortSignal for cancellation.
- start acknowledges scheduling. Wait for readyToPlay for startup. A call to pause freezes virtual time independently of requestMidlet. The SDK pauses on hiding the tab. Use refresh after resetting the canvas. Host controls must invert CSS transforms and letterboxing and map primary pointer to 0. Additional contacts require nokia-touch. nokia-s40 has no pointer. A true input result means queued. Watch inputRejected and inputOverflow.
- Read ui on demand. Only the newest revision is retained. Refresh stale controls. Use openText with the observed revision and slot, submitText with the returned ID and a string or null to cancel. Clear fields on textInputClosed or restored. Never log sensitive input or private save bytes.
- Call enableAudio directly from user activation. Failure allows muted play and retry. Sample rate follows the browser. Queued audio can underrun on a stalled Worker. Metrics describe rendered PCM and linear memory, not physical speaker output or total browser memory.
- Default storage is memory. Pass rms at prepare and persist exportRms yourself, or choose storage with mode indexeddb, stable namespace per user and slot per save. Automatic flush runs approximately every five active seconds and on pause, exit and close. Await flushStorage before navigation. Eviction or abrupt termination may lose data. Concurrent writers receive storageConflict. Export before discarding the losing session. A failed close permits retry or export followed by terminate. A failed Worker cannot be recovered.
- Save snapshots manually with saveState and record digest, profile, logical dimensions and build alongside each file. Preserve the previous snapshot until storage confirms success. After loadState check warning separately. Successful rewind protects the original IndexedDB slot until flushStorage({overwrite:true}) or close. Export to branch. Closing a protected session discards unsaved progress. Rejected snapshots preserve held input, active prompts and audio. A committed rewind discards old input and refreshes even a paused canvas. Check the returned booting flag. A rewind into startup emits readyToPlay again on completion. Restoring a playable state from finished leaves it paused until resume. Never retry an operation with unknown outcome automatically.

## Building from the repository

Install the Rust wasm32-unknown-unknown target and run `cargo install wasm-bindgen-cli --version 0.2.130 --locked --bin wasm-bindgen`. Run `python tools/build_web_sdk.py minimal` or substitute standard from the root. Test tools use Node 24, `npm ci --prefix tests/web` and `npx playwright install chromium firefox` from tests/web after installation. Run `python tools/verify.py --only web` from the root for the extracted consumer suite.
