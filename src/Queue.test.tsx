import type {ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {describe,it,expect} from 'vitest';
import {Queue} from './Queue';
// A transcription names its package in payload.model_id like a download does, and that package is installed, so `checking` alone says yes to both.
const row=(kind:string)=>renderToStaticMarkup(<Queue {...{title:'Hàng đợi',jobs:[{id:'j1',kind,status:'running',progress:.24,updated_at:new Date().toISOString(),payload:{model_id:'whisper-small'}}],models:[],checking:()=>true,waiting:0,failed:0} as unknown as ComponentProps<typeof Queue>}/>);

describe('queue rows',()=>{
 it('only a package job reads as a check; a running transcription shows its progress',()=>{
  expect(row('model_download')).toContain('Đang kiểm tra…');
  expect(row('stt')).toContain('24 %');expect(row('stt')).not.toContain('Đang kiểm tra…');
 });
});
