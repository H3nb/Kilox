// SPDX-License-Identifier: GPL-3.0-only
import assert from 'node:assert/strict'
let Processor
globalThis.AudioWorkletProcessor = class { port = {postMessage(){}} }
globalThis.registerProcessor = (_,type) => { Processor = type }
await import('../../crates/kilox-wasm/web/audio-worklet.js')
const p = new Processor()
const port = {postMessage(){}}
p.connect({port,build:'@BUILD@'})
const send = data => port.onmessage({data})
const fill = epoch => {
  for(let i=0;i<3;i++) send({epoch,samples:new Float32Array([1,-1,0.5,-0.5])})
}
send({reset:true,epoch:1})
fill(1)
const render = n => {
  const out = [new Float32Array(n).fill(9),new Float32Array(n).fill(9)]
  p.process([],[out])
  return out.map(a=>Array.from(a))
}
assert.deepEqual(render(3),[[1,.5,1],[-1,-.5,-1]])
assert.deepEqual(render(5),[[.5,1,.5,0,0],[-.5,-1,-.5,0,0]])
assert.equal(p.missing,2)
assert.deepEqual(render(4),[[0,0,0,0],[0,0,0,0]])
assert.equal(p.missing,6)
fill(1)
assert.deepEqual(render(1),[[1],[-1]])
send({reset:true,epoch:2})
fill(1)
assert.deepEqual(render(1),[[0],[0]])
assert.equal(p.missing,0)
