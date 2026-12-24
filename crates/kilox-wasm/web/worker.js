// SPDX-License-Identifier: MPL-2.0
import init, {glueBuild, build_id, features, Package, Session, Failure} from './private/kilox_wasm.js'
import {build,variant,version,check,KiloxWebError} from './protocol.js'

import {Frames,snapshot,events} from './present.js'
import {Producer} from './audio.js'
const audio = new Producer()
audio.reset()
let frames,revision,editor
const prefix = () => sessionId+'/'+epoch+'/'
let sessionId, last = 0, epoch = 0, engine, wasm, chain = Promise.resolve()
const hex = bytes => Array.from(bytes, n => n.toString(16).padStart(2,'0')).join('')
async function read(file,limit) {
  if (file == null) return
  check((file.size ?? file.byteLength) <= limit,'read')
  return file instanceof Blob ? new Uint8Array(await file.arrayBuffer()) : file
}
function failure(e) {
  if (e instanceof Failure) {
    try { return {code:'core',kind:e.kind(),message:e.message()} }
    finally { e.free() }
  }
  return {code:e instanceof KiloxWebError ? e.code : 'workerLost'}
}
async function execute({op,payload:p,sessionId:id}) {
  if (op === 'hello') {
    check(glueBuild===build && build==='@BUILD@' && !sessionId && p.version === version && p.build === build && p.variant === variant,op,'assetMismatch')
    const response = await fetch(new URL('./private/kilox_wasm_bg.wasm',import.meta.url))
    check(response.ok && response.headers.get('content-type')?.split(';')[0] === 'application/wasm',op,'assetMismatch')
    wasm = await init({module_or_path:response})
    check(build_id() === build && features() === (variant === 'standard'?3:0),op,'assetMismatch')
    sessionId = id
    return
  }
  check(sessionId === id,op,'invalidState')
  if (['prepare','inspect','readIcon'].includes(op)) {
    const jar = await read(p.jar,16777216), jad = await read(p.jad,65536)
    if (op === 'prepare') {
      frames = new Frames(p.width,p.height)
      engine = Session.prepare(jar,jad,p.midlet,p.width,p.height,p.profile,p.locale,BigInt(p.clock),p.budget)
      return hex(engine.digest())
    }
    const pkg = Package.inspect(jar,jad)
    try {
      if (op === 'readIcon') return pkg.read(jar,p.midlet,p.maxBytes)
      const entries = Array.from({length:pkg.count()},(_,i) => ({
        name:pkg.label(i), number:pkg.number(i), className:pkg.class_name(i), icon:pkg.icon(i)
      }))
      return {digest:hex(pkg.digest()),name:pkg.name(),vendor:pkg.vendor(),version:pkg.version(),icon:pkg.suite_icon(),entries}
    } finally { pkg.free() }
  }
  switch (op) {
    case 'exportRms':
    case 'saveState': {
      const data = op==='exportRms'?engine.export_rms():engine.save()
      check(data.length <= (op==='exportRms'?8388608:67108864),op,'limit')
      return data
    }
    case 'importRms': return engine.import_rms(await read(p,8388608))
    case 'loadState': {
      const data = await read(p.bytes,67108864)
      const warning = engine.restore(data)
      // Reset only committed audio. A disconnected device must not turn a
      // committed rewind into a rejected operation.
      let connected
      try { connected = await audio.reset() }
      catch { audio.disconnect(); connected = false }
      epoch++
      editor = revision = frames.sent = undefined
      if (p.paused) engine.pause()
      else engine.resume()
      return {stateCommitted:true,booting:engine.booting(),warning,muted:connected===false,finished:engine.finished()}
    }
    case 'recycle': return frames.recycle(p)
    case 'refresh': frames.sent = undefined; return
    case 'ui':
      revision = prefix()+crypto.randomUUID()
      return snapshot(engine,revision)
    case 'activate':
    case 'openText': {
      check(revision && p.revision===revision,op,'invalidState')
      if (op==='activate') return engine.activate(p.slot)
      const id = engine.open_text(p.slot)
      check(id!==undefined,op,'invalidState')
      editor = id
      return prefix()+id
    }
    case 'submitText':
      check(editor!==undefined && p.id===prefix()+editor,op,'invalidState')
      return engine.submit(editor,p.value)
    case 'audio':
      audio.disconnect()
      engine.device(p.rate)
      audio.port = p.port
      check(await audio.reset(),op,'timeout')
      return
    case 'mute': return audio.disconnect()
    case 'tick': {
      const start = performance.now()
      engine.tick(BigInt(p))
      if (!engine.finished()) audio.tick(engine,wasm.memory,p)
      return {audio:{peak:audio.peak,underrunFrames:audio.missing,queued:audio.sent},booting:engine.booting(),finished:engine.finished(),ms:performance.now()-start,memory:wasm.memory.buffer.byteLength}
    }
    case 'pause': engine.pause(); return audio.reset()
    case 'resume': return engine.resume()
    case 'requestMidlet': return engine.request(p)
    case 'input': {
      const errors = []
      for (const {type,args,seq} of p) {
        try { engine[type](...args) }
        catch (e) {
          if (!(e instanceof Failure)) throw e
          errors.push({seq,...failure(e)})
        }
      }
      return errors
    }
    case 'close':
      if (!engine.finished() && !engine.booting()) {
        engine.resume()
        engine.request(2)
        for (let i=0;i<8 && !engine.finished();i++) engine.tick(16666667n)
        check(engine.finished(),op,'timeout')
      }
      return
    default: check(false,op,'unsupported')
  }
}

async function dispatch(m) {
  const {sessionId,epoch:previous,seq,op} = m
  const reply = {sessionId,epoch:previous,seq,op}
  try {
    check(previous === epoch && seq > last,op,'invalidState')
    last = seq
    reply.value = await execute(m)
    if (engine && op!=='recycle') {
      reply.events = events(engine,prefix())
      if (op==='tick' || op==='refresh') frames.publish(engine,wasm.memory,sessionId,epoch)
    }
  } catch (e) { reply.error = failure(e) }
  postMessage(reply,reply.value instanceof Uint8Array ? [reply.value.buffer] : [])
  if (reply.error?.code === 'workerLost') self.close()
}
onmessage = ({data}) => { chain = chain.then(() => dispatch(data)) }
