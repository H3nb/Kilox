// SPDX-License-Identifier: GPL-3.0-only
import {createServer} from 'node:http'
import {readFile} from 'node:fs/promises'
import {join,extname} from 'node:path'
import {once} from 'node:events'

export async function serve(root, fixtures, fault = () => undefined) {
  const server = createServer(async ({url},res) => {
    res.setHeader('Cache-Control','no-store')
    res.setHeader('Content-Security-Policy',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'")
    if (url === '/') return res.writeHead(200,{'Content-Type':'text/html'}).end('<!doctype html><canvas></canvas>')
    if (!/^\/(sdk|fixture)\/[\w./-]+$/.test(url) || url.includes('..')) return res.writeHead(404).end()
    try {
      const file = join(url.startsWith('/sdk/')?root:fixtures,url.split('/').slice(2).join('/'))
      res.setHeader('Content-Type',({'.js':'text/javascript','.wasm':'application/wasm','.html':'text/html','.css':'text/css'})[extname(url)] || 'application/octet-stream')
      if (fault()==='mime' && url.endsWith('.wasm')) res.setHeader('Content-Type','application/octet-stream')
      if (fault()==='missing' && url.endsWith('worker.js')) return res.writeHead(404).end()
      if (fault()==='cache' && url.endsWith('worker.js'))
        return res.end((await readFile(file,'utf8')).replace('p.build === build','false'))
      if (fault()==='trap' && url.endsWith('worker.js'))
        return res.end((await readFile(file,'utf8')).replace('engine.tick(BigInt(p))',
          'new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0,1,4,1,96,0,0,3,2,1,0,7,5,1,1,102,0,0,10,5,1,3,0,0,11]))).exports.f()'))
      res.end(await readFile(file))
    } catch { res.writeHead(404).end() }
  }).listen(0,'127.0.0.1')
  await once(server,'listening')
  const url = 'http://127.0.0.1:'+server.address().port
  return {server,url}
}
