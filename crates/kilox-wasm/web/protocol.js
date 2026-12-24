// SPDX-License-Identifier: MPL-2.0
export class KiloxWebError extends Error {
  constructor(code, operation, details = {}) {
    super(details.message || code)
    this.name = 'KiloxWebError'
    Object.assign(this, details, {code, operation})
  }
}
export function check(ok, op, code = 'invalidInput') {
  if (!ok) throw new KiloxWebError(code, op)
}
export const profiles = ['generic', 'k800i', 'nokia-s40', 'nokia-touch', 'siemens']
export function integer(x, lo = 0, hi = 2147483647) {
  return Number.isInteger(x) && x >= lo && x <= hi
}
export function bytes(input, max, op) {
  if (input instanceof Blob) {
    check(input.size <= max, op)
    return input
  }
  check(input instanceof Uint8Array && input.buffer instanceof ArrayBuffer && input.byteLength <= max, op)
  try { return new Uint8Array(input) } catch { throw new KiloxWebError('invalidInput', op) }
}
export const build = '@BUILD@'
export const variant = '@VARIANT@'
export const version = 1

export class Link {
  pending = new Map()
  sessionId = crypto.randomUUID()
  seq = 0
  epoch = 0
  constructor(signal) {
    check(typeof Worker === 'function' && globalThis.isSecureContext, 'create', 'unsupported')
    check(!signal?.aborted, 'create', 'closed')
    try { this.worker = new Worker(new URL('./worker.js', import.meta.url), {type:'module'}) }
    catch { throw new KiloxWebError('unsupported','create') }
    this.worker.onerror = this.worker.onmessageerror = () => this.stop('workerLost')
    this.worker.onmessage = ({data:m}) => {
      if (this.dead) return
      if (m.frame && m.sessionId === this.sessionId) {
        try { if (m.epoch === this.epoch) this.draw(m.frame) }
        finally { this.send('recycle',m.frame,[m.frame]).catch(()=>{}) }
        return
      }
      const item = this.pending.get(m.seq)
      if (!item || m.sessionId !== this.sessionId || m.epoch !== this.epoch || m.op !== item.op) return
      clearTimeout(item.timer)
      this.pending.delete(m.seq)
      if (m.error) {
        item.reject(new KiloxWebError(m.error.code,m.op,m.error))
        if (m.error.code === 'workerLost') this.stop('workerLost')
      } else {
        if (m.op === 'loadState') this.epoch++
        for (const event of m.events ?? []) this.event(event)
        item.resolve(m.value)
      }
    }
    const abort = () => this.stop('closed')
    signal?.addEventListener('abort',abort,{once:true})
    this.detach = () => signal?.removeEventListener('abort',abort)
  }
  async send(op, payload, transfer = []) {
    check(!this.dead,op,'closed')
    if (this.restore && op!=='loadState') {
      await this.restore.catch(()=>{})
      check(!this.dead,op,'closed')
    }
    // Frame credit must be returned even if all control slots are occupied.
    check(op==='recycle' || this.pending.size < 64,op,'busy')
    const seq = ++this.seq
    return new Promise((resolve,reject) => {
      const watch = () => {
        if (!document.hidden) this.stop('timeout')
        else item.timer = setTimeout(watch,10000)
      }
      const item = {op,resolve,reject,timer:setTimeout(watch,['hello','prepare','inspect'].includes(op)?60000:10000)}
      this.pending.set(seq,item)
      try { this.worker.postMessage({sessionId:this.sessionId,epoch:this.epoch,seq,op,payload},transfer) }
      catch { this.stop('workerLost') }
    })
  }
  stop(code = 'closed') {
    if (this.dead) return
    this.dead = true
    this.detach()
    this.worker.terminate()
    for (const item of this.pending.values()) {
      clearTimeout(item.timer)
      item.reject(new KiloxWebError(code,item.op))
    }
    this.pending.clear()
    this.onstop?.(code)
  }
}
