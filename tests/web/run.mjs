// SPDX-License-Identifier: GPL-3.0-only
import {chromium, firefox} from 'playwright'
import {createServer} from 'node:http'
import {readFile} from 'node:fs/promises'
import {join,extname} from 'node:path'
import {once} from 'node:events'
const [, , variant='minimal', browser='chrome', root='target/web/'+variant] = process.argv
const server = createServer(async ({url},res) => {
  res.setHeader('Content-Security-Policy',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'")
  if (url === '/') return res.writeHead(200,{'Content-Type':'text/html'}).end('<canvas></canvas>')
  if (!/^\/(sdk|fixture)\/[\w./-]+$/.test(url) || url.includes('..')) return res.writeHead(404).end()
  try {
    const file = join(url.startsWith('/sdk/')?root:'tests/fixtures',url.split('/').slice(2).join('/'))
    res.setHeader('Content-Type',({'.js':'text/javascript','.wasm':'application/wasm','.html':'text/html'})[extname(url)] || 'application/octet-stream')
    res.end(await readFile(file))
  } catch { res.writeHead(404).end() }
}).listen(0,'127.0.0.1')
await once(server,'listening')
const url = 'http://127.0.0.1:'+server.address().port
let app
try {
  app = await (browser==='firefox'?firefox:chromium).launch(browser==='chrome'?{channel:'chrome'}:{})
  console.log(variant,browser,app.version())
  const page = await app.newPage()
  page.on('pageerror',console.error)
  page.on('console',msg=>console.log(msg.text()))
  await page.goto(url)
  await page.evaluate(async variant => {
    window.assert = (ok,label) => {if (!ok) throw Error(label)}
    window.rejects = async (job,code) => {
      try { await job } catch(e) {assert(e.code===code,'expected '+code+' got '+e);return}
      throw Error('expected rejection '+code)
    }
    window.fixture = async name => (await fetch('/fixture/'+name+'.jar')).blob()
    window.wait = async fn => {
      const end = performance.now()+10000
      while (!fn()) {
        if (performance.now()>end) throw Error('timeout '+fn)
        await new Promise(resolve=>setTimeout(resolve,16))
      }
    }
    window.sdk = await (await import('/sdk/index.js')).createKilox({variant})
    window.jar = await fixture('android-embedding')
    window.canvas = document.querySelector('canvas')
    window.play = async (options={}) => {
      const p = await sdk.prepare({jar,canvas,...options})
      p.onEvent(e=>{if(e.type==='error') console.error(e.error.message)})
      await p.start()
      await wait(()=>p.ready)
      return p
    }
    const pkg = await sdk.inspect({jar})
    assert(pkg.entries[0].number===1 && pkg.digest.length===64,'metadata')
    await rejects(sdk.inspect({jar:new Uint8Array(5)}),'core')
    await rejects(sdk.prepare({jar,width:9999999}),'invalidInput')
    await rejects(sdk.prepare({jar,sf2:new Uint8Array()}),'unsupported')
    const controller = new AbortController()
    const job = sdk.inspect({jar,signal:controller.signal})
    controller.abort()
    await rejects(job,'closed')
    const p = await play()
    window.pixel = (x,y) => [...canvas.getContext('2d').getImageData(x,y,1,1).data].join(',')
    await wait(()=>pixel(130,20)==='144,32,1,255')
    assert(pixel(20,100)==='25,48,73,255','canvas')
    await p.pause()
    const ticks = p.metrics.ticks
    await new Promise(resolve=>setTimeout(resolve,64))
    assert(ticks===p.metrics.ticks && !p.key(53,'press'),'pause')
    await p.resume()
    assert(p.key(53,'press') && p.key(53,'release'),'key')
    await wait(()=>p.metrics.ticks>ticks)
    await wait(()=>pixel(20,100)==='234,190,51,255')
    assert(p.pointer(0,120,160,'press') && p.pointer(0,120,160,'cancel'),'pointer')
    await wait(()=>pixel(130,100)==='67,199,128,255')
    await Promise.all([p.close(),p.close()])
    assert(p.state==='closed','close')
    const form = await play({jar:await fixture('lcdui-form-command-48_0')})
    const old = await form.ui(), current = await form.ui()
    assert(current.commands[0].label==='Apply','command')
    await rejects(form.activate(old.revision,0),'invalidState')
    assert(await form.activate(current.revision,0),'activate')
    await form.close()
    const widgets = await play({jar:await fixture('lcdui-widgets-48_0')})
    const ui = await widgets.ui()
    assert(ui.fields[0].initialText==='A','text')
    const events = []
    widgets.onEvent(e=>events.push(e))
    const id = await widgets.openText(ui.revision,0)
    assert(events.some(e=>e.id===id && e.type==='textInputOpened'),'open')
    await rejects(widgets.submitText(id,'12345\uD83D\uDE80'),'core')
    assert(await widgets.submitText(id,'1234\uD83D\uDE80'),'submit')
    const next = await widgets.ui()
    assert(next.fields[0].initialText==='1234\uD83D\uDE80','utf16')
    assert(await widgets.submitText(await widgets.openText(next.revision,0),null),'cancel')
    await widgets.close()
    const audio = await sdk.prepare({jar})
    const rate = await audio.enableAudio()
    assert(rate>=8000,'rate')
    await audio.start()
    await wait(()=>audio.metrics.peak>0)
    console.log('worklet PCM',rate,audio.metrics.peak)
    await audio.pause()
    await audio.resume()
    await audio.disableAudio()
    await audio.close()
    if (variant==='standard') {
      const midi = await sdk.prepare({jar:await fixture('live-midi-burst-48_0')})
      await midi.enableAudio()
      await midi.start()
      await wait(()=>midi.metrics.peak>0)
      console.log('MIDI PCM',midi.metrics.peak)
      await midi.close()
    }
  },variant)
  await page.evaluate(async ()=>{
    const storage = {mode:'indexeddb',namespace:'test',slot:'one'}
    const p = await play({storage})
    const q = await play({storage,canvas:undefined})
    await p.flushStorage()
    await rejects(q.flushStorage(),'storageConflict')
    assert((await q.exportRms()).length>0,'conflict recovery')
    q.terminate()
    const state = await p.saveState()
    await rejects(p.loadState(state.slice(1)),'core')
    const ticks = p.metrics.ticks
    await wait(()=>p.metrics.ticks>ticks)
    await p.loadState(state)
    await rejects(p.flushStorage(),'rewindProtected')
    await p.close()
    const r = await play({storage})
    await wait(()=>pixel(130,20)==='144,32,2,255')
    await r.close()
    await rejects(sdk.prepare({jar,rms:new Uint8Array(10)}),'core')
  })
  await page.reload()
  await page.evaluate(async variant=>{
    const api = await (await import('/sdk/index.js')).createKilox({variant})
    const canvas = document.querySelector('canvas')
    const jar = await (await fetch('/fixture/android-embedding.jar')).blob()
    const p = await api.prepare({jar,canvas,storage:{mode:'indexeddb',namespace:'test',slot:'one'}})
    await p.start()
    for(let i=0;i<150;i++) {
      if (canvas.getContext('2d').getImageData(130,20,1,1).data[2]===3) return p.close()
      await new Promise(r=>setTimeout(r,20))
    }
    throw Error('RMS reload')
  },variant)
  console.log('PASS')
} finally {
  await app?.close()
  server.close()
}
