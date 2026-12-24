// SPDX-License-Identifier: MIT
import { createKilox } from '../index.js'
const api = await createKilox({variant:'@VARIANT@'})
const $ = s => document.querySelector(s)
const canvas = $('canvas'), entries = $('#entry'), form = $('form'), field = $('form input')
let player, editor, jar
const show = message => { $('p').textContent = message }
const action = fn => event => {
  event.preventDefault()
  Promise.resolve(fn(event)).catch(e=>show(e.message))
}
const click = (id,fn) => { $('#'+id).onclick = action(fn) }
function hide() { editor = null; field.value = ''; form.hidden = true }
async function stop() {
  await player?.close()
  player = null
  hide()
  $('#commands').replaceChildren()
  show('Stopped')
}
$('#jar').onchange = action(async e=>{
  entries.replaceChildren()
  jar = e.target.files[0]
  const suite = await api.inspect({jar})
  for (const item of suite.entries) entries.add(new Option(item.name,item.number))
  show(suite.name ?? suite.digest)
})
click('start',async()=>{
  if (!entries.value) return
  $('#start').disabled = true
  try {
    await stop()
    player = await api.prepare({jar,canvas,midlet:Number(entries.value),
      storage:{mode:'indexeddb',namespace:'kilox-demo',slot:'main'}})
    player.onEvent(e=>{
      if (e.type==='textInputClosed' || e.type==='restored') hide()
      show(e.error?.message ?? e.type)
    })
    await player.start()
  } finally { $('#start').disabled = false }
})
click('stop',stop)
click('audio',async()=>player?.enableAudio())
click('pause',async()=>player?.state==='paused'?player.resume():player?.pause())
for (const label of '123456789*0#') {
  const button = document.createElement('button')
  button.textContent = label
  button.onpointerdown = e=>{
    button.setPointerCapture(e.pointerId)
    player?.key(label.charCodeAt(0),'press')
  }
  button.onlostpointercapture = ()=>player?.key(label.charCodeAt(0),'release')
  $('#keys').append(button)
}
for (const [name,type] of Object.entries({pointerdown:'press',pointermove:'drag',pointerup:'release',pointercancel:'cancel'})) {
  canvas.addEventListener(name,e=>{
    if (!e.isPrimary) return
    if (type==='press') canvas.setPointerCapture(e.pointerId)
    if (!canvas.hasPointerCapture(e.pointerId)) return
    const r = canvas.getBoundingClientRect()
    const pos = (v,w,n)=>Math.min(n-1,Math.max(0,Math.floor(v*n/w)))
    player?.pointer(0,pos(e.clientX-r.left,r.width,canvas.width),pos(e.clientY-r.top,r.height,canvas.height),type)
  })
}
click('ui',async()=>{
  if (!player) return
  const ui = await player.ui()
  $('#commands').replaceChildren()
  const add = (name,fn)=>{
    const b = document.createElement('button')
    b.textContent = name
    b.onclick = action(fn)
    $('#commands').append(b)
  }
  for (const c of ui.commands) add(c.label,async()=>player.activate(ui.revision,c.slot))
  for (const f of ui.fields) if (f.editable) add(f.label || 'Edit',async()=>{
    editor = await player.openText(ui.revision,f.slot)
    field.type = f.sensitive?'password':'text'
    field.maxLength = f.maxSize
    field.value = f.initialText ?? ''
    form.hidden = false
    field.focus()
  })
})
form.onsubmit = action(async()=>player.submitText(editor,field.value))
click('cancel',async()=>player.submitText(editor,null))
function download(name,data) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([data]))
  a.download = name
  a.click()
  setTimeout(()=>URL.revokeObjectURL(a.href),1000)
}
click('export',async()=>download(player.digest+'.rms',await player.exportRms()))
click('save',async()=>download(player.digest+'.state',await player.saveState()))
$('#restore').onchange = action(async e=>{
  const result = await player.loadState(e.target.files[0])
  show(result.warning ?? 'Restored. Automatic saving suspended. Export RMS to keep progress.')
})
