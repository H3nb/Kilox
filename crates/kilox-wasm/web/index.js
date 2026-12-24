// SPDX-License-Identifier: MPL-2.0
import {Link,check,integer,profiles,bytes,build,variant,version,KiloxWebError} from './protocol.js'
import {Storage} from './storage.js'
import {Device} from './audio.js'
export {KiloxWebError}

export async function createKilox(options = {}) {
  check(build==='@BUILD@' && options?.variant === variant,'create','assetMismatch')
  return Object.freeze({
    inspect: p => open('inspect',p),
    readIcon: p => open('readIcon',p),
    prepare: p => open('prepare',p)
  })
}

async function open(op,params = {}) {
  check(params && typeof params==='object' && (!params.signal || params.signal instanceof AbortSignal),op)
  const {midlet=1,profile='generic',width=240,height=320,locale,clock=Date.now(),budget=0,maxBytes=524288,signal} = params
  check(integer(midlet,1,65535) && profiles.includes(profile) && integer(width,1) && integer(height,1)
    && width*height <= 1048576 && integer(maxBytes,1,524288) && Number.isSafeInteger(clock)
    && integer(budget,0,1000000) && (locale === undefined || typeof locale === 'string' && locale.length <= 128),op)
  check(!('soundBank' in params || 'sf2' in params),op,'unsupported')
  const jar = bytes(params.jar,16777216,op)
  const jad = params.jad === undefined ? undefined : bytes(params.jad,65536,op)
  const link = new Link(signal)
  let retained = false
  try {
    await link.send('hello',{version,build,variant})
    const value = await link.send(op,{jar,jad,midlet,profile:profiles.indexOf(profile),width,height,locale,clock,budget,maxBytes},
      [jar,jad].filter(x => x instanceof Uint8Array).map(x => x.buffer))
    if (op !== 'prepare') return value
    const storage = new Storage(link,value,params.storage)
    await storage.init(params.rms)
    const player = new Player(link,value,profile,width,height,params.canvas)
    player.storage = storage
    link.detach()
    retained = true
    return player.publicApi()
  } finally { if (!retained) link.stop() }
}

class Player {
  state = 'ready'
  listeners = new Set()
  active = new Map()
  queue = []
  serial = 0
  metrics = {ticks:0, discardedMs:0, peakMemory:0}
  constructor(link,digest,profile,width,height,canvas) {
    Object.assign(this,{link,digest,width,height})
    this.capabilities = Object.freeze({profile,pointer:profile !== 'nokia-s40',multiTouch:profile === 'nokia-touch',
      aac:variant==='standard',builtinBank:variant==='standard',customBank:false,network:false,clipboard:false,haptics:false})
    const ctx = canvas?.getContext('2d')
    check(!canvas || ctx,'prepare','unsupported')
    if (ctx) { canvas.width = width; canvas.height = height }
    link.draw = buffer => {
      if (!ctx || buffer.byteLength!==width*height*4) return
      ctx.putImageData(new ImageData(new Uint8ClampedArray(buffer),width,height),0,0)
      this.metrics.frames = (this.metrics.frames || 0)+1
    }
    this.device = new Device(link,e=>this.emit(e))
    link.event = e => this.emit(e)
    window.addEventListener('blur',this.release)
    document.addEventListener('visibilitychange',this.visibility)
    link.onstop = code => {
      this.storage.abort()
      this.device.disable().catch(()=>{})
      this.state = code === 'closed'?'closed':'failed'
      cancelAnimationFrame(this.raf)
      window.removeEventListener('blur',this.release)
      document.removeEventListener('visibilitychange',this.visibility)
      if (code !== 'closed') this.report(new KiloxWebError(code,'worker'))
      this.listeners.clear()
    }
  }
  publicApi() {
    // Expose only the stable surface, never the Worker, request queue or audio ports.
    const api = {}
    for (const name of ['state','width','height','digest','capabilities','metrics'])
      Object.defineProperty(api,name,{enumerable:true,get:()=>this[name]})
    for (const method of ['start','pause','resume','requestMidlet','key','pointer','ui','activate',
      'openText','submitText','enableAudio','disableAudio','refresh','saveState','loadState',
      'exportRms','flushStorage','onEvent','close','terminate']) api[method] = this[method].bind(this)
    return Object.freeze(api)
  }
  exportRms() { return this.link.send('exportRms') }
  async flushStorage({overwrite=false}={}) {
    check(!this.restoring,'flushStorage','invalidState')
    return this.storage.flush(overwrite===true)
  }
  autoSave() {
    if (!this.storage.protected && !this.storage.unsaved && !this.restoring)
      this.storage.flush().catch(this.report)
  }
  saveState() {
    this.flushInput()
    return this.link.send('saveState')
  }
  async loadState(input) {
    check(['ready','running','paused','finished'].includes(this.state) && !this.restoring,'loadState','invalidState')
    const data = bytes(input,67108864,'loadState')
    const prior = this.state
    this.state = 'restoring'
    this.restoring = true
    cancelAnimationFrame(this.raf)
    // Keep unflushed input and held controls intact until the Worker commits.
    let result
    try {
      await this.storage.pending
      this.link.restore = this.link.send('loadState',{bytes:data,paused:prior==='paused' || prior==='finished'})
      result = await this.link.restore
      this.queue.length = 0
      this.active.clear()
      if (result.booting) this.ready = false
      if (this.storage.key) {
        this.storage.protected = true
        this.emit({type:'rewindProtected'})
      }
      if (result.muted) this.disableAudio().catch(this.report)
      this.link.restore = null
      await this.refresh().catch(this.report)
      return result
    } finally {
      this.link.restore = null
      this.restoring = false
      if (!this.link.dead) {
        this.state = result?.finished?'finished':prior==='finished' && result?'paused':prior
        if (this.state==='running') this.run()
        this.visibility()
      }
    }
  }
  async enableAudio() {
    check(['ready','running','paused'].includes(this.state),'audio','invalidState')
    return this.device.enable()
  }
  disableAudio() { return this.device.disable() }
  async refresh() { return this.link.send('refresh') }
  async ui() { return this.link.send('ui') }
  async activate(revision,slot) { return this.select('activate',revision,slot) }
  async openText(revision,slot) { return this.select('openText',revision,slot) }
  async select(op,revision,slot) {
    check(typeof revision==='string' && revision.length<=128 && integer(slot),op)
    this.flushInput()
    return this.link.send(op,{revision,slot})
  }
  async submitText(id,value) {
    check(typeof id==='string' && id.length<=128 && (value===null || typeof value==='string' && value.length<=65536),'submitText')
    return this.link.send('submitText',{id,value})
  }
  onEvent(fn) {
    this.listeners.add(fn)
    return () => this.listeners.delete(fn)
  }
  emit(event) {
    for (const fn of this.listeners) {
      try { fn(event) } catch { /* A host listener cannot interrupt cleanup. */ }
    }
  }
  report = error => this.emit({type:'error',error})
  visibility = () => {
    if (document.hidden && this.state === 'running') {
      this.pause().catch(this.report)
      this.auto = true
    } else if (!document.hidden && this.auto && this.state === 'paused') this.resume().catch(this.report)
  }
  async start() {
    check(this.state === 'ready','start','invalidState')
    this.run()
    this.visibility()
  }
  run() {
    this.state = 'running'
    this.last = null
    this.remainder = 0
    this.raf = requestAnimationFrame(this.tick)
  }
  tick = async time => {
    if (this.state !== 'running') return
    const elapsed = Math.max(0,time-(this.last ?? time))
    this.last = time
    this.metrics.discardedMs += Math.max(0,elapsed-100)
    const ns = Math.min(100,elapsed)*1e6 + this.remainder
    this.remainder = ns-Math.floor(ns)
    this.flushInput()
    try {
      const info = await this.link.send('tick',Math.floor(ns))
      this.metrics.ticks++
      Object.assign(this.metrics,info.audio)
      this.metrics.tickMs = info.ms
      this.metrics.peakMemory = Math.max(this.metrics.peakMemory,info.memory)
      if (!info.booting && !info.finished && !this.ready) {
        this.ready = true
        this.emit({type:'readyToPlay'})
      }
      if (time-(this.savedAt ??= time)>=5000) { this.savedAt = time; this.autoSave() }
      if (info.finished && !this.closing && !this.restoring) {
        this.state = 'finished'
        this.autoSave()
        this.emit({type:'finished'})
      }
      if (this.state === 'running') this.raf = requestAnimationFrame(this.tick)
    } catch (e) {
      if (!this.link.dead) {
        this.state = 'failed'
        this.disableAudio().catch(this.report)
        this.report(e)
      }
    }
  }
  async pause() {
    this.auto = false
    if (this.state === 'paused') return
    check(this.state === 'running','pause','invalidState')
    cancelAnimationFrame(this.raf)
    this.release()
    this.state = 'paused'
    if (await this.link.send('pause')===false) await this.disableAudio()
    this.autoSave()
  }
  async resume() {
    check(this.state === 'paused','resume','invalidState')
    this.auto = false
    await this.link.send('resume')
    await this.refresh()
    if (this.state === 'paused') {
      this.run()
      this.visibility()
    }
  }
  async requestMidlet(action) {
    const id = ['pause','start','destroy'].indexOf(action)
    check(id >= 0,'requestMidlet')
    this.flushInput()
    return this.link.send('requestMidlet',id)
  }
  key(code,action) {
    if (!integer(code,-2147483648)) return false
    return this.enqueue('key',code,[code],['press','release','repeat'].indexOf(action))
  }
  pointer(id,x,y,action) {
    if (!this.capabilities.pointer || !integer(id,0,this.capabilities.multiTouch?2147483647:0)
      || !integer(x,0,this.width-1) || !integer(y,0,this.height-1)) return false
    return this.enqueue('pointer',id,[id,x,y],['press','release','drag'].indexOf(action==='cancel'?'release':action))
  }
  enqueue(type,id,args,action) {
    if (this.state !== 'running' || action < 0) return false
    const key = type+id
    const tail = this.queue.at(-1)
    if (type==='pointer' && action===2 && tail?.key===key && tail.args.at(-1)===2) this.queue.pop()
    if (this.queue.length >= 256 || (this.active.size >= 256 && !this.active.has(key))) {
      this.release()
      this.emit({type:'inputOverflow'})
      return false
    }
    if (action===1) this.active.delete(key)
    else this.active.set(key,{type,args:[...args,1]})
    this.queue.push({type,key,args:[...args,action],seq:++this.serial})
    return true
  }
  release = () => {
    this.flushInput()
    for (const item of this.active.values()) this.queue.push({...item,seq:++this.serial})
    this.active.clear()
    this.flushInput()
  }
  flushInput() {
    if (!this.queue.length) return
    this.link.send('input',this.queue.splice(0)).then(errors => {
      for (const error of errors) this.emit({type:'inputRejected',...error})
    },this.report)
  }
  close() {
    if (this.link.dead) return Promise.resolve()
    if (this.restoring) return Promise.reject(new KiloxWebError('busy','close'))
    return this.closing ??= this.shutdown().catch(e=>{this.closing=null; throw e})
  }
  async shutdown() {
    this.state = 'closing'
    cancelAnimationFrame(this.raf)
    this.release()
    await this.disableAudio()
    await this.link.send('close')
    if (this.storage.protected) this.emit({type:'rewindProtected'})
    else await this.storage.flush()
    this.terminate()
  }
  terminate() { this.link.stop() }
}
