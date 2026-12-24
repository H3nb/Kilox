// SPDX-License-Identifier: MPL-2.0
export type Variant = 'minimal' | 'standard'
export type Profile = 'generic' | 'k800i' | 'nokia-s40' | 'nokia-touch' | 'siemens'
export type Bytes = Uint8Array | Blob
export interface Source { jar:Bytes; jad?:Bytes; signal?:AbortSignal }
export interface Suite {
  name?:string; vendor?:string; version?:string; digest:string; icon?:string
  entries:Array<{number:number;name:string;className:string;icon?:string}>
}
export interface Options extends Source {
  midlet?:number; profile?:Profile; width?:number; height?:number; locale?:string
  clock?:number; budget?:number; canvas?:HTMLCanvasElement; rms?:Bytes
  storage?:{mode:'memory'} | {mode:'indexeddb';namespace:string;slot:string}
}
export class KiloxWebError extends Error {
  constructor(code:string, operation:string, details?:Partial<KiloxWebError>)
  code:string; operation:string; kind?:string; stateCommitted?:boolean; retryable?:boolean
}
export interface Screen {
  revision:string; title?:string; kind:string
  commands:Array<{slot:number;label:string;longLabel?:string;commandType:number;priority:number}>
  fields:Array<{slot:number;label?:string;initialText?:string;maxSize:number;constraints:number;editable:boolean;sensitive:boolean}>
}
export type KiloxEvent =
  | {type:'readyToPlay'|'finished'|'inputOverflow'|'restored'|'rewindProtected'}
  | {type:'audio';muted:boolean;rate?:number}
  | {type:'textInputOpened';id:string;slot:number}
  | {type:'textInputClosed';id:string}
  | {type:'inputRejected';seq:number;kind:string;message:string}
  | {type:'overflow';dropped:number}
  | {type:'error';error:KiloxWebError}
export interface Player {
  readonly digest:string
  readonly width:number
  readonly height:number
  readonly state:'ready'|'running'|'paused'|'finished'|'restoring'|'closing'|'closed'|'failed'
  readonly capabilities:Readonly<{profile:Profile;pointer:boolean;multiTouch:boolean;aac:boolean;builtinBank:boolean;customBank:false;network:false;clipboard:false;haptics:false}>
  readonly metrics:Readonly<{ticks:number;discardedMs:number;peakMemory:number;tickMs?:number;frames?:number;peak?:number;underrunFrames?:number;queued?:number}>
  onEvent(fn:(event:KiloxEvent)=>void):()=>void
  start():Promise<void>
  pause():Promise<void>
  resume():Promise<void>
  requestMidlet(action:'start'|'pause'|'destroy'):Promise<void>
  key(code:number,action:'press'|'release'|'repeat'):boolean
  pointer(id:number,x:number,y:number,action:'press'|'release'|'cancel'|'drag'):boolean
  refresh():Promise<void>
  ui():Promise<Screen>
  activate(revision:string,slot:number):Promise<boolean>
  openText(revision:string,slot:number):Promise<string>
  submitText(id:string,value:string|null):Promise<boolean>
  enableAudio():Promise<number>
  disableAudio():Promise<void>
  saveState():Promise<Uint8Array>
  loadState(input:Bytes):Promise<{stateCommitted:true;booting:boolean;warning?:string;muted:boolean;finished:boolean}>
  exportRms():Promise<Uint8Array>
  flushStorage(options?:{overwrite?:boolean}):Promise<void>
  close():Promise<void>
  terminate():void
}
export interface Kilox {
  inspect(source:Source):Promise<Suite>
  readIcon(source:Source & {midlet?:number;maxBytes?:number}):Promise<Uint8Array|undefined>
  prepare(options:Options):Promise<Player>
}
export function createKilox(options:{variant:Variant}):Promise<Kilox>
