// SPDX-License-Identifier: GPL-3.0-only
import {chromium, firefox} from 'playwright'
import {writeFile} from 'node:fs/promises'
import {join} from 'node:path'
import {serve} from './server.mjs'

const [, ,variant, name, root, fixtures] = process.argv
const {server,url} = await serve(root, fixtures)
let browser
try {
  browser = await ({chromium,firefox})[name].launch()
  console.error(name,browser.version(),variant)
  const page = await browser.newPage()
  await page.goto(url)
  const exchange = process.argv.includes('--exchange')
  const trace = await page.evaluate(async ({variant,exchange})=>{
    const sdk = await (await import('/sdk/index.js')).createKilox({variant})
    const canvas = document.querySelector('canvas')
    const ctx = canvas.getContext('2d',{willReadFrequently:true})
    const trace = []
    function check(ok,label) { if (!ok) throw Error(label) }
    async function jarFile(name) {
      const response = await fetch('/fixture/'+name+'.jar')
      check(response.ok,name)
      return response.blob()
    }
    async function wait(condition,label) {
      const until = performance.now()+15000
      while (!condition()) {
        check(performance.now()<until,label)
        await new Promise(resolve=>setTimeout(resolve,10))
      }
    }
    function frame() {
      check(canvas.width===16 && canvas.height===24,'logical size')
      const pixels = ctx.getImageData(0,0,16,24).data
      for (let i=4;i<pixels.length;i++) check(pixels[i]===pixels[i%4],'non-uniform frame')
      trace.push([3,0,1,2].map(i=>pixels[i].toString(16).padStart(2,'0')).join(''))
    }
    const jar = await jarFile('guest')
    const suite = await sdk.inspect({jar})
    check(suite.entries.length===1,'entry count')
    const entry = suite.entries[0]
    trace.push([suite.name,entry.number,entry.className,suite.digest].join(' '))
    for (const file of ['broken','boundary','overflow']) {
      const input = await jarFile(file)
      try { trace.push((await sdk.inspect({jar:input})).name) }
      catch (e) { check(e.code==='core',file); trace.push(e.kind) }
    }
    for (let cycle=0;cycle<2;cycle++) {
      const p = await sdk.prepare({jar,width:16,height:24,clock:0,canvas})
      let readyAt = 0
      let failure
      p.onEvent(event=>{
        if (event.type==='readyToPlay') readyAt = p.metrics.ticks
        if (event.type==='error') failure = event.error
      })
      check(p.digest===suite.digest,'digest')
      if (!cycle) await p.enableAudio()
      await p.start()
      await wait(()=>readyAt || failure,'startup')
      if (failure) throw failure
      check(readyAt>1,'budget did not yield')
      if (!cycle) {
        check(p.capabilities.aac===p.capabilities.builtinBank,'features')
        trace.push(p.capabilities.aac?'standard':'minimal','pending')
        await p.refresh()
        frame()
        await wait(()=>p.metrics.peak>0,'stereo PCM')
        trace.push('pcm')
        const state = await p.saveState()
        async function input(send) {
          const {frames,ticks} = p.metrics
          // Force an older presentation into flight, as can happen after loadState.
          // A frame count alone cannot establish that the input reached the VM.
          const stale = p.refresh()
          send()
          await stale
          const baseline = p.metrics.frames
          check(baseline>frames,'refresh missing')
          // At most one tick was already running. The next one flushes the batch.
          await wait(()=>p.metrics.ticks>=ticks+2 && p.metrics.frames>baseline,'input repaint')
          frame()
        }
        const keys = codes=>input(()=>{
          for (const code of codes) check(p.key(code,'press') && p.key(code,'release'),'key')
        })
        await keys([49,50])
        if (exchange) window.outbound = await p.saveState()
        await input(()=>check(p.pointer(0,3,5,'press') && p.pointer(0,9,7,'release'),'pointer'))
        try { await p.loadState(state.subarray(0,-1)); throw Error('accepted truncated state') }
        catch (e) { check(e.code==='core','restore status'); trace.push(e.kind) }
        // Repaint from the engine so stale canvas contents cannot mask a failed restore.
        await p.refresh()
        frame()
        const restored = await p.loadState(state)
        check(restored.stateCommitted && !restored.warning,'restore')
        await p.refresh()
        frame()
        await keys([50,49])
        // A rejected rewind must not synthesize a key release.
        check(p.key(49,'press'),'held key')
        await wait(()=>ctx.getImageData(0,0,1,1).data[2]===0x21,'key press')
        await p.loadState(new Uint8Array(3)).then(()=>check(false,'bad snapshot'),
          e=>check(e.kind==='Snapshot','rejection'))
        const start = p.metrics.ticks
        await wait(()=>p.metrics.ticks>=start+3,'held ticks')
        await p.refresh()
        check(ctx.getImageData(0,0,1,1).data[2]===0x21,'synthetic key release')
        check(p.key(49,'release'),'real release')
        await wait(()=>ctx.getImageData(0,0,1,1).data[2]===0x12,'key release')
        if (exchange) {
          for (const [producer,color] of [['native','ffa13412'],['rust','ffa11234']]) {
            const response = await fetch('/fixture/'+producer+'.bin')
            check(response.ok,producer)
            const loaded = await p.loadState(await response.blob())
            check(loaded.stateCommitted && !loaded.warning,producer+' restore')
            await p.refresh()
            frame()
            check(trace.pop()===color,producer+' frame')
          }
        }
      }
      await p.requestMidlet('destroy')
      await wait(()=>p.state==='finished','destroy')
      await Promise.all([p.close(),p.close()])
      check(!failure,'session error')
      trace.push(p.state)
    }
    return trace
  },{variant,exchange})
  if (exchange) await writeFile(join(fixtures,name+'.bin'),
    Buffer.from(await page.evaluate(()=>Array.from(window.outbound))))
  console.log(JSON.stringify(trace))
} finally {
  await browser?.close()
  server.close()
}
