// SPDX-License-Identifier: MPL-2.0
import {check} from './protocol.js'

export class Frames {
  constructor(width,height) {
    this.size = width*height*4
    this.free = [new ArrayBuffer(this.size),new ArrayBuffer(this.size)]
  }
  publish(engine,memory,sessionId,epoch) {
    if (!this.free.length) return
    const generation = engine.generation()
    if (generation === this.sent) return
    const offset = engine.rgba(this.size)
    if (offset === undefined) return
    const source = memory.buffer
    check(offset <= source.byteLength-this.size,'video','workerLost')
    const buffer = this.free.pop()
    new Uint8Array(buffer).set(new Uint8Array(source,offset,this.size))
    postMessage({sessionId,epoch,frame:buffer},[buffer])
    this.sent = generation
  }
  recycle(buffer) {
    if (this.free.length<2 && buffer.byteLength===this.size) this.free.push(buffer)
  }
}

export function snapshot(e,revision) {
  const kind = e.refresh()
  check(e.command_count()<=4096 && e.field_count()<=4096,'ui','limit')
  const commands = Array.from({length:e.command_count()},(_,slot)=>{
    const [commandType,priority] = e.command_info(slot)
    return {slot,commandType,priority,label:e.command_label(slot),longLabel:e.long_label(slot)}
  })
  const fields = Array.from({length:e.field_count()},(_,slot)=>{
    const [constraints,maxSize,editable,sensitive] = e.field_info(slot)
    return {slot,constraints,maxSize,editable:!!editable,sensitive:!!sensitive,label:e.field_label(slot),initialText:e.field_text(slot)}
  })
  return {kind,revision,title:e.title(),commands,fields}
}

export function events(e,prefix) {
  const result = []
  const count = e.drain()
  for (let i=0;i<count;i++) {
    const item = e.event(i)
    if (!item) continue
    const [type,id,slot] = item
    if (type===0n) result.push({type:'textInputOpened',id:prefix+id,slot:Number(slot)})
    if (type===1n) result.push({type:'textInputClosed',id:prefix+id})
    if (type===2n) result.push({type:'restored'})
    if (type===3n) result.push({type:'overflow',dropped:Number(id)})
  }
  return result
}
