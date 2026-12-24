// SPDX-License-Identifier: GPL-3.0-only
import {resilience} from './resilience.mjs'
import {chromium, firefox} from 'playwright'
import {createServer} from 'node:http'
import {readFile} from 'node:fs/promises'
import {join,extname} from 'node:path'
import {once} from 'node:events'
const [, , variant='minimal', browser='chrome', root='target/web/'+variant] = process.argv
let fault
const server = createServer(async ({url},res) => {
  res.setHeader('Cache-Control','no-store')
  res.setHeader('Content-Security-Policy',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'")
  if (url === '/') return res.writeHead(200,{'Content-Type':'text/html'}).end('<!doctype html><canvas></canvas>')
  if (!/^\/(sdk|fixture)\/[\w./-]+$/.test(url) || url.includes('..')) return res.writeHead(404).end()
  try {
    const file = join(url.startsWith('/sdk/')?root:'tests/fixtures',url.split('/').slice(2).join('/'))
    res.setHeader('Content-Type',({'.js':'text/javascript','.wasm':'application/wasm','.html':'text/html','.css':'text/css'})[extname(url)] || 'application/octet-stream')
    if (fault==='mime' && url.endsWith('.wasm')) res.setHeader('Content-Type','application/octet-stream')
    if (fault==='missing' && url.endsWith('worker.js')) return res.writeHead(404).end()
    if (fault==='cache' && url.endsWith('worker.js'))
      return res.end((await readFile(file,'utf8')).replace('p.build === build','false'))
    if (fault==='trap' && url.endsWith('worker.js'))
      return res.end((await readFile(file,'utf8')).replace('engine.tick(BigInt(p))',
        'new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0,1,4,1,96,0,0,3,2,1,0,7,5,1,1,102,0,0,10,5,1,3,0,0,11]))).exports.f()'))
    res.end(await readFile(file))
  } catch { res.writeHead(404).end() }
}).listen(0,'127.0.0.1')
await once(server,'listening')
const url = 'http://127.0.0.1:'+server.address().port
let app
try {
  const launch = () => (browser==='firefox'?firefox:chromium).launchPersistentContext(process.argv[5] || '',browser==='chrome'?{channel:'chrome'}:{})
  app = await launch()
  console.log(variant,browser,app.browser().version())
  let page = app.pages()[0] ?? await app.newPage()
  page.on('pageerror',console.error)
  page.on('console',msg=>console.log(msg.text()))
  await page.goto(url)
  if (process.env.KILOX_WEB_BENCH) {
    await page.evaluate(async variant=>{
      const sdk = await (await import('/sdk/index.js')).createKilox({variant})
      const jar = await (await fetch('/fixture/embedding-budget-48_0.jar')).blob()
      const canvas = document.querySelector('canvas')
      const raf = () => new Promise(requestAnimationFrame)
      const percentiles = values => {
        values.sort((a,b)=>a-b)
        return [0.5,0.95,0.99].map(q=>values[Math.floor(q*values.length)])
      }
      for (const width of [240,480]) for (const animate of [false,true]) {
        const begin = performance.now()
        const p = await sdk.prepare({jar,canvas,width,height:width*4/3})
        const prepare = performance.now()-begin
        await p.start()
        while (!p.metrics.frames && performance.now()-begin<10000) await raf()
        const first = performance.now()-begin
        await new Promise(r=>setTimeout(r,1500))
        const start = performance.now(), ticks = [], latency = []
        let last = p.metrics.ticks, frames = p.metrics.frames, at = 0, code = 49
        while (performance.now()-start<60000) {
          await raf()
          if (last!==p.metrics.ticks) ticks.push(p.metrics.tickMs)
          last = p.metrics.ticks
          if (frames!==p.metrics.frames) {
            frames = p.metrics.frames
            if (at) latency.push(performance.now()-at)
            at = 0
          }
          if (animate && !at) {
            at = performance.now()
            p.key(code,'press')
            p.key(code,'release')
            code = 99-code
          }
        }
        console.log(JSON.stringify({width,animate,first,prepare,ticks:ticks.length,tick:percentiles(ticks),
          inputToPresentation:percentiles(latency),metrics:p.metrics}))
        await p.close()
      }
    },variant)
  }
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
      let started = false
      p.onEvent(e=>{ if(e.type==='readyToPlay') started = true })
      await p.start()
      await wait(()=>started)
      return p
    }
    const pkg = await sdk.inspect({jar})
    const raw = new Uint8Array(await jar.arrayBuffer())
    const container = new Uint8Array(raw.length+8)
    container.set(raw,4)
    assert((await sdk.inspect({jar:container.subarray(4,-4)})).digest===pkg.digest && container.byteLength>0,'slice')
    await rejects(sdk.readIcon({jar,maxBytes:524289}),'invalidInput')
    const icon = await sdk.readIcon({jar})
    assert(icon===undefined || icon instanceof Uint8Array,'icon')
    const invalid = new Uint8Array(1)
    structuredClone(invalid,{transfer:[invalid.buffer]})
    await rejects(sdk.inspect({jar:invalid}),'invalidInput')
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
    const mask = next.commands.find(c=>c.label==='Mask')
    const before = widgets.metrics.ticks
    assert(await widgets.activate(next.revision,mask.slot),'mask')
    await wait(()=>widgets.metrics.ticks>before+1)
    const masked = await widgets.ui()
    assert(masked.fields[0].sensitive && masked.fields[0].initialText===undefined,'password')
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
  await page.evaluate(resilience)
  if (process.argv[5]) {
    await app.close()
    app = await launch()
    page = app.pages()[0] ?? await app.newPage()
    await page.goto(url)
  } else await page.reload()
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
  await page.goto(url+'/sdk/example/index.html')
  await page.setInputFiles('#jar','tests/fixtures/android-embedding.jar')
  await page.waitForFunction(()=>document.querySelector('#entry').value==='1')
  await page.click('#start')
  await page.waitForFunction(()=>document.querySelector('p').textContent==='readyToPlay')
  await page.click('#stop')
  await page.waitForFunction(()=>document.querySelector('p').textContent==='Stopped')
  await page.goto(url)
  for (fault of ['mime','cache','missing','trap']) {
    await page.evaluate(async ([variant,fault])=>{
      const api = await (await import('/sdk/index.js')).createKilox({variant})
      const jar = await (await fetch('/fixture/android-embedding.jar')).blob()
      if (fault==='trap') {
        const p = await api.prepare({jar})
        await p.start()
        for (let i=0;i<100 && p.state!=='failed';i++) await new Promise(r=>setTimeout(r,30))
        if (p.state!=='failed') throw Error('trap not contained')
      } else {
        try {await api.inspect({jar})} catch(e) {
          if (e.code===(fault==='missing'?'workerLost':'assetMismatch')) return
          throw e
        }
        throw Error('accepted '+fault)
      }
    },[variant,fault])
  }
  console.log('PASS')
} finally {
  await app?.close()
  server.close()
}
