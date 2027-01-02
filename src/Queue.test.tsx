import type {ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {describe,it,expect} from 'vitest';
import {Queue} from './Queue';
// A transcription names its package in payload.model_id like a download does, and that package is installed, so `checking` alone says yes to both.
const row=(kind:string)=>renderToStaticMarkup(<Queue {...{title:'Hàng đợi',jobs:[{id:'j1',kind,status:'running',progress:.24,updated_at:new Date().toISOString(),payload:{model_id:'whisper-small'}}],models:[],checking:()=>true,waiting:0,failed:0} as unknown as ComponentProps<typeof Queue>}/>);

describe('a voice being made better',()=>{
 const fit=(status:string,error:string|null=null)=>renderToStaticMarkup(<Queue {...{title:'Hàng đợi',jobs:[{id:'t1',kind:'tts',status:'queued',payload:{voice_id:'me',text:'một'}},{id:'t2',kind:'tts',status:'queued',payload:{voice_id:'An',text:'hai'}},{id:'f',kind:'voice_fit',status,error,progress:0,updated_at:'',payload:{voice_id:'me',name:'Mẹ'}}],models:[],checking:()=>false,waiting:0,failed:0} as unknown as ComponentProps<typeof Queue>}/>);
 const count=(html:string,s:string)=>html.split(s).length-1;
 it('the readings that wait for it say so, and a failed or cancelled making says what is read with',()=>{
  for(const s of ['queued','running']){expect(count(fit(s),'Chờ nâng cấp giọng xong rồi đọc.')).toBe(1);expect(fit(s)).not.toContain('giọng đang có');}
  expect(count(fit('cancelled'),'Chờ nâng cấp')).toBe(0);expect(fit('cancelled')).toContain('Vang đọc bằng giọng đang có.');
  expect(renderToStaticMarkup(<Queue {...{title:'Hàng đợi',jobs:['queued','cancelled'].map(status=>({id:status,kind:'voice_fit',status,error:null,progress:0,updated_at:'',payload:{voice_id:'me',name:'Mẹ'}})),models:[],checking:()=>false,waiting:0,failed:0} as unknown as Parameters<typeof Queue>[0]}/>),'a newer one took its place').not.toContain('giọng đang có');
  const failed=fit('failed','INVALID_AUDIO: x');expect(failed).toContain('Không bản thu nào nghe được. Hãy thêm bản thu khác.');expect(failed).toContain('Vang đọc bằng giọng đang có.');
 });
});
describe('queue rows',()=>{
 it('only a package job reads as a check; a running transcription shows its progress',()=>{
  expect(row('model_download')).toContain('Đang kiểm tra…');
  expect(row('stt')).toContain('24 %');expect(row('stt')).not.toContain('Đang kiểm tra…');
 });
});
