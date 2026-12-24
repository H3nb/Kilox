// SPDX-License-Identifier: GPL-3.0-only
import assert from 'node:assert/strict'
import { Worker, isMainThread, parentPort } from 'node:worker_threads'
import { readFile } from 'node:fs/promises'
import { once } from 'node:events'
if (isMainThread) {
  const worker = new Worker(new URL(import.meta.url), {argv:[process.argv[2]]})
  try {
    const [flags] = await once(worker, 'message')
    assert.equal(flags, process.argv[2] === 'standard' ? 3 : 0)
  } finally { await worker.terminate() }
} else {
  const url = new URL('../../target/web/' + process.argv[2] + '/private/kilox_wasm', import.meta.url)
  const glue = await import(url.href + '.js')
  const module = await WebAssembly.compile(await readFile(new URL(url.href + '_bg.wasm')))
  for (const entry of WebAssembly.Module.imports(module)) assert.match(entry.module, /kilox_wasm|wbg/)
  const wasm = await glue.default({module_or_path: module})
  assert.match(glue.build_id(), /^[a-f0-9]{24}$/)
  assert.throws(() => wasm.memory.grow(8192), RangeError)
  parentPort.postMessage(glue.features())
}
