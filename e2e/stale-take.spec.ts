import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// A take keeps the words it was made from: after an edit the row says so. Without the voice pack both exports ask first; with it, saving makes a new take instead.
// Tauri is mocked; the job that made each take is in the queue.
const open=async(page:Page,installed=false,upgraded=false)=>{
 await page.addInitScript(([installed,upgraded])=>{
  const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;w.__asked=[];w.__accept=false;w.confirm=async(m:string)=>{w.__asked.push(m);return w.__accept;}; // async, as the dialog plugin makes it
  const seg=(n:number)=>({id:'s'+n,text:`Câu số ${n}.`,normalized_text:`Câu số ${n}.`,voice_id:upgraded&&n===1?'me':null,speaker:'Người dẫn',gap_ms:300,takes:[{id:'t'+n,asset_id:'a'+n,path:n+'.wav',duration_ms:3000,sample_rate:48000,created_at:''}],selected_take_id:'t'+n,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
  let project:any={id:'p1',name:'Lời cũ',updated_at:'2026-12-01T00:00:00Z',revision:1,segments:[seg(1),seg(2)],transcript:[],dictionary:{},source_asset_id:null};
  const jobs:any[]=[1,2].map(n=>({id:'j'+n,kind:'tts',project_id:'p1',payload:{segment_id:'s'+n,text:`Câu số ${n}.`,...upgraded&&n===1&&{voice_id:'me'}},status:'succeeded',progress:1,error:null,result:{asset_id:'a'+n,...upgraded&&n===1&&{voice_state:'r1'}},created_at:'2026-12-01T00:00:00Z',updated_at:'2026-12-01T00:00:00Z'}));
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return [project];case 'load_project':return project;case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
    case 'list_voices':return upgraded?[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'r1',consent:true,engine_voice_id:null,fitted:{from:['r1'],data:'ab'.repeat(40),recordings:[]}}]:[];case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed,revision:'r',license:'Apache-2.0',description:''}];case 'get_settings':return {dictionary:{}};case 'list_jobs':return [...jobs];
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'enqueue_job':{const job={id:'r'+jobs.length,kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date().toISOString(),updated_at:new Date().toISOString()};jobs.unshift(job);return job;}
    case 'plugin:dialog|save':return args.options?.defaultPath?.endsWith('.srt')?'C:/x/loi-cu.srt':'C:/x/loi-cu.wav';default:return null;}}};
 },[installed,upgraded]);
 await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Câu số 2.');
};
const count=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).length,cmd);
const asked=(page:Page):Promise<string[]>=>page.evaluate(()=>(window as any).__asked),accept=(page:Page)=>page.evaluate(()=>{(window as any).__accept=true;});
// What marks a row whose take reads older words: its figure is no longer filled and its title says why; a screen reader gets it as text.
const badge=(page:Page)=>page.locator('.segment-voice[title$="· bản đọc cũ"]:has(.voice-mark:not(.ready))');
test('an edited segment is marked as having an old take until its words are back',async({page})=>{
 await open(page);const text=page.getByRole('textbox',{name:'Nội dung đoạn 2'});await expect(badge(page)).toHaveCount(0);
 await text.fill('Câu số hai đã sửa.');await expect(badge(page)).toHaveCount(1);const row=page.locator('article.segment').nth(1);await expect(row.locator(badge(page))).toBeVisible();await expect(row.getByText('Bản đọc cũ: chữ, giọng hoặc tốc độ đã đổi')).toHaveCount(1);
 await text.fill('Câu số 2!');await expect(badge(page)).toHaveCount(0);
});
test('without the voice pack the audio export asks before it uses a take of older words, and goes on only when accepted',async({page})=>{
 await open(page);await page.getByRole('textbox',{name:'Nội dung đoạn 2'}).fill('Câu số hai đã sửa.');await expect(badge(page)).toHaveCount(1);
 const button=page.getByRole('button',{name:'Lưu âm thanh',exact:true});await button.click();await expect.poll(async()=>(await asked(page)).length).toBe(1);expect((await asked(page))[0]).toContain('Đoạn 2: bản đọc đang dùng khác với chữ, giọng hoặc tốc độ hiện tại');
 await expect(button).toBeEnabled();expect(await count(page,'enqueue_job')).toBe(0);
 await accept(page);await button.click();await expect.poll(()=>count(page,'enqueue_job')).toBe(1);expect(await asked(page)).toHaveLength(2);
});
test('the subtitle export asks too',async({page})=>{
 await open(page);await page.getByRole('textbox',{name:'Nội dung đoạn 2'}).fill('Câu số hai đã sửa.');await expect(badge(page)).toHaveCount(1);
 await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();const button=page.getByRole('button',{name:'Lưu phụ đề (SRT)',exact:true});await button.click();await expect.poll(async()=>(await asked(page)).length).toBe(1);
 await expect(button).toBeEnabled();expect(await count(page,'export_text')).toBe(0);
 await accept(page);await button.click();await expect.poll(()=>count(page,'export_text')).toBe(1);expect(await asked(page)).toHaveLength(2);
});
test('an export of takes that match asks nothing',async({page})=>{
 await open(page);
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(()=>count(page,'enqueue_job')).toBe(1);expect(await asked(page)).toEqual([]);
});
test('with the voice pack saving asks nothing: it makes a new take of the changed segment first',async({page})=>{
 await open(page,true);await page.getByRole('textbox',{name:'Nội dung đoạn 2'}).fill('Câu số hai đã sửa.');await expect(badge(page)).toHaveCount(1);
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(()=>count(page,'enqueue_job')).toBe(1);
 expect(await page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job').map((x:any)=>[x.args.kind,x.args.payload.segment_id,x.args.payload.text]))).toEqual([['tts','s2','Câu số hai đã sửa.']]);
 expect(await asked(page)).toEqual([]);
});
test('a take read before its voice was made better is named and asked about, and read again only when told to',async({page})=>{
 await open(page,true,true);const note=page.locator('.older-voice');await expect(note).toContainText('1 đoạn đọc từ trước khi giọng được nâng cấp.');await expect(badge(page),'its words are right').toHaveCount(0);
 expect(await count(page,'enqueue_job'),'nothing is read again by itself').toBe(0);
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(()=>asked(page)).toEqual(['1 đoạn đọc từ trước khi giọng được nâng cấp nên có thể nghe khác các đoạn mới.\nVẫn lưu?']);expect(await count(page,'enqueue_job')).toBe(0);
 await note.getByRole('button',{name:'Đọc lại 1 đoạn'}).click();
 await expect.poll(()=>page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job').map((x:any)=>[x.args.kind,x.args.payload.segment_id,x.args.payload.voice_id]))).toEqual([['tts','s1','me']]);
});
