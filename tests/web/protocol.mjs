// SPDX-License-Identifier: GPL-3.0-only
import assert from 'node:assert/strict'
import {Link} from '../../crates/kilox-wasm/web/protocol.js'
import {Frames,events} from '../../crates/kilox-wasm/web/present.js'

globalThis.isSecureContext = true
globalThis.Worker = class {
  postMessage(message) { this.sent = message }
  terminate() {}
  reply(extra) { this.onmessage({data:{...this.sent,...extra}}) }
}
const link = new Link()
const job = link.send('loadState')
link.worker.reply({epoch:1})
assert.equal(link.pending.size,1)
link.worker.reply({value:1})
link.worker.reply({value:2})
assert.equal(await job,1)
assert.equal(link.epoch,1)
const next = link.send('ui')
link.worker.reply({epoch:0})
assert.equal(link.pending.size,1)
link.worker.onerror()
await assert.rejects(next,{code:'workerLost'})

const sent = []
globalThis.postMessage = (message,transfer)=>sent.push(structuredClone(message,{transfer}))
let gen = 1n, calls = 0
const engine = {generation:()=>gen,rgba:()=>{calls++;return 0}}
const frames = new Frames(1,1)
const memory = new WebAssembly.Memory({initial:1})
const present = ()=>frames.publish(engine,memory,'test',2)
present()
present()
assert.equal(calls,1)
gen++
present()
gen++
present()
assert.equal(calls,2)
frames.recycle(sent[0].frame)
memory.grow(1)
new Uint8Array(memory.buffer).set([0,255,0,128])
present()
assert.deepEqual([...new Uint8Array(sent[2].frame)],[0,255,0,128])
assert.equal(calls,3)
assert.deepEqual(events({drain:()=>1,event:()=>[3n,5n]},'test/'),[{type:'overflow',dropped:5}])
