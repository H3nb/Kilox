// SPDX-License-Identifier: MPL-2.0
// Message objects and transfer lists are prepared outside process().
class Output extends AudioWorkletProcessor {
  constructor() {
    super()
    this.port.onmessage = ({data})=>this.connect(data)
  }
  connect({port,build}) {
    this.source = port
    this.blocks = new Array(8)
    this.clear()
    port.onmessage = ({data}) => {
      if (data.reset) {
        this.clear()
        this.epoch = data.epoch
        port.postMessage({ack:this.epoch})
      } else if (data.epoch===this.epoch && this.count<8) {
        data.transfer = [data.samples.buffer]
        this.blocks[(this.head+this.count)%8] = data
        this.count++
        if (this.count>=3) this.ready = true
      }
    }
    this.port.postMessage(build==='@BUILD@'?'ready':'assetMismatch')
  }
  clear() {
    this.head = this.count = this.offset = this.missing = this.peak = 0
    this.ready = false
    this.blocks.fill(null)
  }
  process(_,outputs) {
    const left = outputs[0][0], right = outputs[0][1]
    if (!left) return true
    left.fill(0)
    if (right) right.fill(0)
    if (!this.ready) {
      // Count all silent quanta during recovery, excluding initial prefill.
      if (this.missing>0) this.missing += left.length
      return true
    }
    for (let i=0;i<left.length;i++) {
      if (!this.count) {
        this.missing += left.length-i
        this.ready = false
        break
      }
      const block = this.blocks[this.head]
      const l = block.samples[this.offset++], r = block.samples[this.offset++]
      this.peak = Math.max(this.peak,Math.abs(l),Math.abs(r))
      left[i] = right ? l : (l+r)*0.5
      if (right) right[i] = r
      if (this.offset===block.samples.length) {
        this.count--
        this.offset = 0
        this.blocks[this.head] = null
        this.head = (this.head+1)%8
        block.missing = this.missing
        block.peak = this.peak
        this.source.postMessage(block,block.transfer)
      }
    }
    return true
  }
}
registerProcessor('kilox-output',Output)
