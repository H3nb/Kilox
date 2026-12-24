// SPDX-License-Identifier: MPL-2.0
import {check,build,KiloxWebError} from './protocol.js'

export class Producer {
  epoch = 0
  reset() {
    this.credit = 0
    this.sent = 0
    this.peak = this.missing = 0
    this.epoch++
    if (!this.port) return
    this.pool = Array.from({length:8},()=>new Float32Array(1024))
    this.port.postMessage({reset:true,epoch:this.epoch})
    return new Promise(resolve=>{
      const timer = setTimeout(()=>resolve(false),1000)
      this.port.onmessage = ({data})=>{
        if (data.ack===this.epoch) {
          clearTimeout(timer)
          this.credit = 1536
          resolve(true)
        } else if (data.epoch===this.epoch && this.sent>0) {
          this.pool.push(data.samples)
          this.sent--
          this.peak = data.peak
          this.missing = data.missing
        }
      }
    }).then(ok=>{if (!ok) this.disconnect(); return ok})
  }
  disconnect() {
    this.port?.close()
    this.port = null
    this.pool = null
    this.reset()
  }
  tick(engine,memory,ns) {
    this.credit = Math.min(4096,this.credit+ns*engine.audio_rate()/1e9)
    if (this.port && this.sent>2) return
    while (this.credit>=512 && (!this.port || this.sent<4)) {
      this.credit -= 512
      const offset = engine.pcm()
      check(offset!==undefined && offset<=memory.buffer.byteLength-4096,'audio','workerLost')
      if (!this.port) continue // Drain muted audio on the virtual clock.
      const samples = this.pool.pop()
      samples.set(new Float32Array(memory.buffer,offset,1024))
      this.port.postMessage({samples,epoch:this.epoch},[samples.buffer])
      this.sent++
    }
  }
}

async function bounded(promise) {
  let timer
  try {
    return await Promise.race([promise,new Promise((_,reject)=>{
      timer = setTimeout(()=>reject(new KiloxWebError('timeout','audio')),4000)
    })])
  } finally {clearTimeout(timer)}
}

export class Device {
  constructor(link,emit) {
    this.link = link
    this.emit = emit
  }
  async enable() {
    check(globalThis.AudioContext && globalThis.AudioWorkletNode,'audio','unsupported')
    check(!this.context && !this.link.dead,'audio','invalidState')
    let ctx
    try {
      ctx = this.context = new AudioContext()
      await bounded(ctx.resume())
      await bounded(ctx.audioWorklet.addModule(new URL('./audio-worklet.js',import.meta.url)))
      check(this.context===ctx,'audio','closed')
      const {port1,port2} = new MessageChannel()
      const node = this.node = new AudioWorkletNode(ctx,'kilox-output',{
        numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[2]
      })
      node.port.postMessage({port:port1,build},[port1])
      const ready = await bounded(new Promise(resolve=>{node.port.onmessage = e=>resolve(e.data)}))
      check(ready==='ready','audio','assetMismatch')
      check(this.context===ctx,'audio','closed')
      await this.link.send('audio',{port:port2,rate:ctx.sampleRate},[port2])
      check(this.context===ctx,'audio','closed')
      node.connect(ctx.destination)
      node.onprocessorerror = ctx.onstatechange = e=>{
        if (e.type==='processorerror' || ctx.state!=='running') this.disable().catch(()=>{})
      }
      this.emit({type:'audio',muted:false,rate:ctx.sampleRate})
      return ctx.sampleRate
    } catch (e) {
      if (this.context===ctx) await this.disable().catch(()=>{})
      throw e instanceof KiloxWebError ? e : new KiloxWebError('permissionDenied','audio')
    }
  }
  async disable() {
    const ctx = this.context
    if (!ctx) return
    this.context = null
    ctx.onstatechange = null
    if (this.node) {
      this.node.onprocessorerror = null
      this.node.disconnect()
      this.node.port.close()
      this.node = null
    }
    this.emit({type:'audio',muted:true})
    await Promise.all([bounded(ctx.close()),this.link.dead ? undefined : this.link.send('mute')])
  }
}
