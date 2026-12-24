// SPDX-License-Identifier: GPL-3.0-only
import {createKilox, KiloxWebError, type Variant} from './sdk/index.js'
export async function embed(variant:Variant, jar:File, canvas:HTMLCanvasElement) {
  const sdk = await createKilox({variant})
  const suite = await sdk.inspect({jar})
  const p = await sdk.prepare({jar,midlet:suite.entries[0].number,canvas})
  p.onEvent(e=>{
    if (e.type==='error' && e.error instanceof KiloxWebError) console.warn(e.error.code)
    if (e.type==='textInputOpened') void p.submitText(e.id,null)
  })
  await p.start()
  p.key(53,'press')
  p.pointer(0,3,4,'release')
  await p.loadState(await p.saveState())
  await p.close()
}
