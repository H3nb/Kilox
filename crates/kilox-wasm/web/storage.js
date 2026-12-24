// SPDX-License-Identifier: MPL-2.0
import {check,KiloxWebError,bytes} from './protocol.js'

function database() {
  return new Promise((resolve,reject)=>{
    const request = indexedDB.open('kilox-rms',1)
    let failed = false
    const fail = () => { failed = true; reject(new KiloxWebError('permissionDenied','storage')) }
    const timer = setTimeout(fail,8000)
    request.onblocked = request.onerror = () => { clearTimeout(timer); fail() }
    request.onupgradeneeded = () => request.result.createObjectStore('records')
    request.onsuccess = () => {
      clearTimeout(timer)
      if (failed) request.result.close()
      else resolve(request.result)
    }
  })
}

async function transaction(slot,data) {
  let db
  try {
    db = await database()
    check(!slot.link.dead,'storage','closed')
    return await new Promise((resolve,reject)=>{
      const tx = db.transaction('records',data?'readwrite':'readonly')
      slot.tx = tx
      const store = tx.objectStore('records')
      const request = store.get(slot.key)
      let result, failure
      const timer = setTimeout(()=>{
        failure = 'timeout'
        try { tx.abort() } catch { /* Completion already queued. */ }
      },8000)
      request.onsuccess = () => {
        result = request.result
        if (result!==undefined && (!Number.isSafeInteger(result?.revision) || result.revision<1
          || !(result.bytes instanceof Uint8Array) || result.bytes.length>8388608)) failure = 'storageCorrupt'
        else if (!data) return
        else if ((result?.revision ?? 0)!==slot.revision) failure = 'storageConflict'
        if (failure) { tx.abort(); return }
        result = {revision:slot.revision+1,bytes:data}
        try { store.put(result,slot.key) }
        catch (error) {
          failure = error.name==='QuotaExceededError'?'quota':'storageAborted'
          tx.abort()
        }
      }
      tx.oncomplete = () => { clearTimeout(timer); resolve(result) }
      tx.onabort = () => {
        clearTimeout(timer)
        reject(new KiloxWebError(failure ?? (tx.error?.name==='QuotaExceededError'?'quota':'storageAborted'),'storage'))
      }
    })
  } catch (e) {
    throw e instanceof KiloxWebError ? e : new KiloxWebError('permissionDenied','storage')
  } finally { slot.tx = null; db?.close() }
}

export class Storage {
  revision = 0
  constructor(link,digest,storage={mode:'memory'}) {
    this.link = link
    check(['indexeddb','memory'].includes(storage?.mode),'storage')
    if (storage.mode==='indexeddb') {
      const {namespace,slot} = storage
      check([namespace,slot].every(s=>typeof s==='string' && s.length && s.length<=128),'storage')
      this.key = [namespace,digest,slot,'rms']
    }
  }
  async init(rms) {
    if (this.key) {
      check(rms===undefined,'prepare')
      const record = await transaction(this)
      if (record) {
        this.revision = record.revision
        rms = this.last = record.bytes
      }
    }
    if (rms!==undefined) await this.link.send('importRms',bytes(rms,8388608,'prepare'))
    check(!this.link.dead,'prepare','closed')
  }
  async flush(overwrite=false) {
    if (!this.key) return
    check(!this.protected || overwrite,'flushStorage','rewindProtected')
    if (this.pending) { this.again = true; return this.pending }
    this.pending = this.write()
    try {
      await this.pending
      this.protected = this.unsaved = false
    } catch (e) { this.unsaved = true; throw e }
    finally { this.pending = null }
  }
  async write() {
    do {
      this.again = false
      const data = await this.link.send('exportRms')
      if (this.last?.length===data.length && data.every((n,i)=>this.last[i]===n)) continue
      const record = await transaction(this,data)
      this.revision = record.revision
      this.last = data
    } while (this.again)
  }
  abort() {
    try { this.tx?.abort() } catch { /* Transaction already completed. */ }
  }
}
