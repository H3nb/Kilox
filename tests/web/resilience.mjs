// SPDX-License-Identifier: GPL-3.0-only
// Serialized by Playwright. Only the public SDK is available in the document.
export async function resilience() {
  const suite = await fixture('embedding-budget-48_0')
  assert((await sdk.inspect({jar:suite})).entries.length===2,'suite')
  const slow = await play({jar:suite,budget:8192})
  assert(slow.metrics.ticks>1,'budget')
  await slow.close()
  const broken = await sdk.prepare({jar:suite,midlet:2})
  let fault
  broken.onEvent(e=>{ if (e.type==='error') fault=e.error })
  await broken.start()
  await wait(()=>broken.state==='failed')
  assert(fault.kind==='GuestFault','startup fault '+fault?.kind)
  broken.terminate()
  const phone = await play({profile:'nokia-s40'})
  assert(!phone.pointer(0,10,10,'press'),'key-only')
  const saved = await phone.saveState()
  const request = phone.ui()
  phone.terminate()
  await rejects(request,'closed')
  const other = await play({jar:suite})
  await rejects(other.loadState(saved),'core')
  await other.close()
  const touch = await play({profile:'nokia-touch'})
  assert(touch.pointer(1,10,10,'press'),'multitouch')
  for(let i=0;i<400;i++) assert(touch.pointer(1,i%80,10,'drag'),'drag coalescing')
  window.dispatchEvent(new Event('blur'))
  let overflow = 0
  touch.onEvent(e=>{ if (e.type==='inputOverflow') overflow++ })
  for (let i=0;i<256;i++) assert(touch.key(53,i%2?'release':'press'),'input capacity')
  assert(!touch.key(53,'press') && overflow===1,'overload')
  await touch.close()
  const resume = AudioContext.prototype.resume
  AudioContext.prototype.resume = ()=>Promise.reject(new DOMException('blocked','NotAllowedError'))
  const muted = await sdk.prepare({jar})
  try { await rejects(muted.enableAudio(),'permissionDenied') }
  finally { AudioContext.prototype.resume = resume }
  await muted.start()
  await wait(()=>muted.metrics.ticks>2)
  await muted.close()

  const storage = {mode:'indexeddb',namespace:'test',slot:'failure'}
  const open = IDBFactory.prototype.open
  IDBFactory.prototype.open = ()=>{throw new DOMException('blocked','SecurityError')}
  try { await rejects(sdk.prepare({jar,storage}),'permissionDenied') }
  finally { IDBFactory.prototype.open = open }
  const db = await play({storage})
  const put = IDBObjectStore.prototype.put
  IDBObjectStore.prototype.put = function() { this.transaction.abort() }
  try { await rejects(db.flushStorage(),'storageAborted') }
  finally { IDBObjectStore.prototype.put = put }
  IDBObjectStore.prototype.put = function() { throw new DOMException('full','QuotaExceededError') }
  try { await rejects(db.flushStorage(),'quota') }
  finally { IDBObjectStore.prototype.put = put }
  await db.flushStorage()
  await db.close()

  const Original = window.Worker
  let active = 0
  window.Worker = class extends Original {
    constructor(...args){ super(...args); active++ }
    terminate(){ active--; super.terminate() }
  }
  try {
    for(let i=0;i<30;i++) {
      const p = await play()
      await p.close()
      assert(active===0 && p.state==='closed','worker leak')
    }
  } finally { window.Worker = Original }
}
