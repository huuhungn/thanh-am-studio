import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// A take keeps the words it was made from: after an edit the row says so. Without the voice pack both exports ask first; with it, saving makes a new take instead.
// Tauri is mocked; the job that made each take is in the queue.
/** `states`: what the takes of the segments read with the user's own voice were read with; the voice reads with `abab…` now. */
const NOW='ab'.repeat(8),open=async(page:Page,installed=false,states:string[]=[])=>{
 await page.addInitScript(([installed,states])=>{
  const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;w.__asked=[];w.__accept=false;w.confirm=async(m:string)=>{w.__asked.push(m);return w.__accept;}; // async, as the dialog plugin makes it
  const seg=(n:number)=>({id:'s'+n,text:`Câu số ${n}.`,normalized_text:`Câu số ${n}.`,voice_id:states[n-1]?'me':null,speaker:'Người dẫn',gap_ms:300,takes:[{id:'t'+n,asset_id:'a'+n,path:n+'.wav',duration_ms:3000,sample_rate:48000,created_at:''}],selected_take_id:'t'+n,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
  let project:any={id:'p1',name:'Lời cũ',updated_at:'2026-12-01T00:00:00Z',revision:1,segments:[seg(1),seg(2)],transcript:[],dictionary:{},source_asset_id:null};
  const jobs:any[]=[1,2].map(n=>({id:'j'+n,kind:'tts',project_id:'p1',payload:{segment_id:'s'+n,text:`Câu số ${n}.`,...states[n-1]&&{voice_id:'me'}},status:'succeeded',progress:1,error:null,result:{asset_id:'a'+n,...states[n-1]&&{voice_state:states[n-1]}},created_at:'2026-12-01T00:00:00Z',updated_at:'2026-12-01T00:00:00Z'}));
  w.__jobs=jobs;w.__voice={id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'r1',consent:true,engine_voice_id:null,fitted:{from:['r1'],data:'ab'.repeat(40),recordings:[]}};
  w.__project=()=>project;w.__finish=(segment:string)=>{const j=jobs.find(j=>j.kind==='tts'&&j.status==='queued'&&j.payload.segment_id===segment),asset_id='new-'+segment;j.status='succeeded';j.result={asset_id,voice_state:'ab'.repeat(8)}; // as the store does: one more take, and none chosen; it was read once, which is no doubt
   project={...project,revision:project.revision+1,segments:project.segments.map((s:any)=>s.id===segment?{...s,takes:[...s.takes,{...s.takes[0],id:asset_id,asset_id,path:asset_id+'.wav',careful:false,reading_check:'missing'}]}:s)};};
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return [project];case 'load_project':return project;case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
    case 'list_voices':return states.length?[structuredClone(w.__voice)]:[];case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed,revision:'r',license:'Apache-2.0',description:''}];case 'get_settings':return {dictionary:{}};case 'list_jobs':return structuredClone(jobs);
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'enqueue_job':{const job={id:'r'+jobs.length,kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date().toISOString(),updated_at:new Date().toISOString()};jobs.unshift(job);return job;}
    case 'plugin:dialog|save':return args.options?.defaultPath?.endsWith('.srt')?'C:/x/loi-cu.srt':'C:/x/loi-cu.wav';default:return null;}}};
 },[installed,states] as const);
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
test('takes read before their voice changed are read again together, and every new one is taken into use',async({page})=>{
 await open(page,true,['r1','r1']);const note=page.locator('.older-voice'),save=page.getByRole('button',{name:'Lưu âm thanh',exact:true});await expect(note).toContainText('Có đoạn đọc bằng giọng trước khi thay đổi.');await expect(badge(page),'its words are right').toHaveCount(0);
 await expect(page.locator('[aria-live=polite].sr-only'),'said by the region that is always there').toHaveText('Có đoạn đọc bằng giọng trước khi thay đổi.');await expect(note.getByRole('status')).toHaveCount(0);
 const readings=()=>page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job'&&x.args.kind==='tts').map((x:any)=>[x.args.payload.segment_id,x.args.payload.voice_id])),used=()=>page.evaluate(()=>(window as any).__project().segments.map((s:any)=>s.selected_take_id)),finish=(s:string)=>page.evaluate(s=>(window as any).__finish(s),s);
 expect(await readings(),'nothing is read again by itself').toEqual([]);
 await note.getByRole('button',{name:'Đọc lại 2 đoạn'}).click();await expect.poll(readings).toEqual([['s1','me'],['s2','me']]);
 const again=note.getByRole('button',{name:'Đang đọc lại 2 đoạn'});await expect(again).toHaveAttribute('aria-disabled','true');await again.press('Enter');expect(await readings(),'not twice').toHaveLength(2);
 await finish('s1');await expect.poll(used).toEqual(['new-s1','t2']);await expect(note.getByRole('button',{name:'Đang đọc lại 1 đoạn'})).toBeFocused();
 // one of each now: that can be heard, so a save asks
 await save.click();await expect.poll(()=>asked(page)).toEqual(['1 đoạn đọc bằng giọng trước khi thay đổi nên có thể nghe khác các đoạn còn lại.\nVẫn lưu?']);
 await note.getByRole('button').focus();await finish('s2');await expect.poll(used).toEqual(['new-s1','new-s2']);await expect(note).toHaveCount(0);await expect(page.locator('.play-button'),'the focus is not lost with the note').toBeFocused();
 await expect(page.getByRole('status').filter({hasText:'Đã dùng bản đọc mới cho 2 đoạn.'})).toBeVisible();
 await save.click();await expect.poll(()=>page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job'&&x.args.kind==='render').length)).toBe(1);expect(await asked(page)).toHaveLength(1);
});
test('a reading that ended without a take can be asked for again, and one that is there already is only taken into use',async({page})=>{
 await open(page,true,['r1','r1']);const note=page.locator('.older-voice'),button=(name:string)=>note.getByRole('button',{name,exact:true}),used=()=>page.evaluate(()=>(window as any).__project().segments.map((s:any)=>s.selected_take_id));
 await button('Đọc lại 2 đoạn').click();await expect(button('Đang đọc lại 2 đoạn')).toBeVisible();
 await page.evaluate(()=>{const w=window as any;w.__jobs.find((j:any)=>j.status==='queued'&&j.payload.segment_id==='s2').status='failed';w.__finish('s1');});
 await expect.poll(used).toEqual(['new-s1','t2']);await expect(page.getByRole('status').filter({hasText:'Đã dùng bản đọc mới cho 1 đoạn.'})).toBeVisible();await expect(button('Đọc lại 1 đoạn')).toBeVisible();
 // the same reading, tried again in the queue: its take comes without the page waiting for it
 await page.evaluate(()=>{const w=window as any;w.__jobs.find((j:any)=>j.status==='failed').status='queued';});await expect(button('Đang đọc lại 1 đoạn')).toBeVisible();await page.evaluate(()=>(window as any).__finish('s2'));
 const before=await count(page,'enqueue_job');await button('Đọc lại 1 đoạn').click();await expect.poll(used).toEqual(['new-s1','new-s2']);expect(await count(page,'enqueue_job')).toBe(before);await expect(note).toHaveCount(0);
});
test('a book read with one state of the voice throughout is saved without a question',async({page})=>{
 await open(page,true,['r1','r1']);await expect(page.locator('.older-voice')).toBeVisible();await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 await expect.poll(()=>page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job').map((x:any)=>x.args.kind))).toEqual(['render']);expect(await asked(page)).toEqual([]);
});
test('while the voice is being made, or waits for it, its takes are not called older',async({page})=>{
 await open(page,true,['r1',NOW]);const note=page.locator('.older-voice');await expect(note.getByRole('button',{name:'Đọc lại 1 đoạn'})).toBeVisible();
 await page.evaluate(()=>{(window as any).__voice.fit_due=true;});await expect(note).toHaveCount(0);
 await page.evaluate(()=>{delete (window as any).__voice.fit_due;});await expect(note).toBeVisible();
 await page.evaluate(()=>{(window as any).__jobs.unshift({id:'f',kind:'voice_fit',project_id:null,payload:{voice_id:'me',name:'Mẹ'},status:'running',progress:0,error:null,result:null,created_at:'',updated_at:''});});await expect(note).toHaveCount(0);
});
