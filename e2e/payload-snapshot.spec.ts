import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
// Locks every payload the UI hands the backend (every enqueue_job, clone_preview included, plus save_settings and save_voice) to
// e2e/fixtures/payloads-1.0.21.json. That file is owner-locked: a change to it can change spoken or rendered audio and needs owner
// listening. A UI change may rewrite the driver steps below, never the expected payloads. Each fixture entry is one test, and an entry no
// scenario drives fails, so a dropped or renamed scenario cannot pass silently. The payloads a run sent are written to its test output
// (payloads.json). A payload sent after a scenario's last UI signal is not recorded: each signal below comes after the last send today.
// Tauri is mocked like perf-budget.spec.ts, with the project in e2e/fixtures/payload-project.json; arguments are recorded as the backend
// gets them (JSON over IPC). A TTS job finishes at once and, like store.rs, adds a take that becomes the selected one when the segment has
// none; every other job stays queued until a test moves it on.
// The scenario names are the fixture's keys, so some still use a label the app has since renamed ("Mỗi chương một file", "Thành kịch bản").
const data=JSON.parse(readFileSync('e2e/fixtures/payload-project.json','utf8'));
const expected:Record<string,unknown[]>=JSON.parse(readFileSync('e2e/fixtures/payloads-1.0.21.json','utf8'));
const version=JSON.parse(readFileSync('package.json','utf8')).version;
const mock=(d:any)=>{
 localStorage.setItem('vang-careful','0'); // the quick way asks as 1.0.21 did; careful.spec.ts has the other one
 const w=window as any,ipc=(v:unknown)=>JSON.parse(JSON.stringify(v)),jobs:any[]=[];let project=d.project,settings=d.settings,voices=d.voices;w.isTauri=true;w.__sent=[];w.__jobs=jobs;
 const models=['vieneu-v3','whisper-small','whisper-turbo','diarization','htdemucs','separation-runtime'].map(id=>({id,name:id,engine:'x',kind:id==='separation-runtime'?'runtime':'model',installed:true,revision:'r',license:'',description:''}));
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{if(['enqueue_job','save_settings','save_voice'].includes(cmd))w.__sent.push({cmd,args:ipc(args)});switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return ipc(project);
   case 'save_project':project={...ipc(args.project),revision:args.project.revision+1};return ipc(project);
   case 'list_voices':return ipc(voices);case 'save_voice':voices=[...voices,ipc(args.voice)];return ipc(args.voice);
   case 'get_settings':return ipc(settings);case 'save_settings':settings=ipc(args.settings);return ipc(settings);
   case 'list_models':return ipc(models);case 'list_jobs':return ipc([...jobs].reverse());
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,message:''};
   case 'get_asset':return ipc(d.source);
   case 'plugin:dialog|open':return 'C:\\media\\phỏng vấn.wav';
   case 'import_asset':return {id:'a-picked',path:args.path,name:'phỏng vấn.wav',duration_ms:60000,sample_rate:16000};
   case 'enqueue_job':{const a=ipc(args),job:any={id:'j'+(jobs.length+1),kind:a.kind,project_id:a.projectId,payload:a.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date(Date.now()+jobs.length).toISOString(),updated_at:new Date().toISOString()};
    const s=a.kind==='tts'&&project.segments.find((x:any)=>x.id===a.payload.segment_id);
    if(s){const n=s.takes.length,take={id:`take-${s.id}-${n}`,asset_id:`asset-${s.id}-${n}`,path:`C:\\takes\\${s.id}-${n}.wav`,duration_ms:2000,sample_rate:48000,created_at:'2026-11-21T00:00:00Z'};
     project={...project,segments:project.segments.map((x:any)=>x===s?{...x,takes:[...x.takes,take],selected_take_id:x.selected_take_id??take.id}:x)};Object.assign(job,{status:'succeeded',progress:1,result:{asset_id:take.asset_id,take_id:take.id}});}
    jobs.push(job);return ipc(job);}
   case 'plugin:dialog|save':return 'C:/x/ban-xuat.wav';default:return null;}}};
};
const sorted=(v:any):any=>Array.isArray(v)?v.map(sorted):v&&typeof v==='object'?Object.fromEntries(Object.keys(v).sort().map(k=>[k,sorted(v[k])])):v;
// Canonical text: keys sorted; a random id (the chapter `batch`, the id of a segment or voice the app makes) named by its first appearance,
// so which payloads share one stays locked; the app version as a placeholder, so a release bump is not a payload change.
const canon=(sent:any[])=>{const ids=new Map<string,string>();
 return JSON.stringify(sorted(sent.map(s=>s.args.kind==='clone_preview'&&s.args.payload.version===version?{...s,args:{...s.args,payload:{...s.args.payload,version:'<version>'}}}:s)),null,1)
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g,m=>{if(!ids.has(m))ids.set(m,`<uuid ${ids.size+1}>`);return ids.get(m)!;});};
const open=async(page:Page,patch:object={})=>{
 await page.addInitScript(mock,{...data,project:{...data.project,...patch}});await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 7'})).toBeVisible();
};
const go=(page:Page,label:string)=>page.locator('.topbar').getByRole('button',{name:label,exact:true}).click();
const check=(page:Page,label:string)=>page.getByRole('checkbox',{name:label}).check();
// The format, "Cân âm lượng", "Theo mốc phụ đề", "Giữ nhạc nền" and "Mỗi chương một tệp" sit in the dock's "Tùy chọn lưu" group: open it first.
// The fixture's exports are WAV, the default when it was written; the default is MP3 now, so every export here chooses its format.
const exportOptions=async(page:Page,format='WAV')=>{await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();await page.getByRole('combobox',{name:'Định dạng âm thanh'}).selectOption({label:format});};
const row=(page:Page,n:number)=>page.locator('article.segment').nth(n-1);
const rest=async(page:Page)=>{if(!await page.getByLabel('Nghỉ sau (ms)').isVisible())await page.getByText('Chỉnh âm',{exact:true}).click();await type(page,'Nghỉ sau (ms)','300');};
const pick=async(page:Page,n:number)=>{await row(page,n).locator('.segment-index').click();await expect(row(page,n)).toHaveClass(/selected/);};
// A number field takes its value on Enter.
const type=async(page:Page,label:string,value:string)=>{const f=page.getByRole('spinbutton',{name:label,exact:true});await f.fill(value);await f.press('Enter');};
// What each action shows once it has sent everything it sends.
const idle=(page:Page)=>expect(page.locator('.busy-indicator')).toHaveCount(0); // up from the click until the action's last send has ended
const jobs=(page:Page,kind:string)=>page.evaluate(k=>(window as any).__jobs.filter((j:any)=>j.kind===k).length,kind);
const generated=async(page:Page,count:number)=>{await expect.poll(()=>jobs(page,'tts')).toBe(count);await idle(page);};
const exported=async(page:Page,chapters=false)=>{await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 // The export stays on the page: one render is in the mock's job list (its send is recorded first), or the chapters' notice has come after the last send.
 if(chapters)await expect(page.getByRole('status').filter({hasText:/Đang làm \d+ tệp, mỗi chương một tệp\./})).toBeVisible();
 else await expect.poll(()=>jobs(page,'render')).toBe(1);};
// It makes what has no audio yet, so its scenarios open the project without takes (UNREAD).
const generateAll=async(page:Page)=>{await page.getByRole('button',{name:'Tạo giọng tất cả'}).click();await generated(page,7);};
const addEntry=async(page:Page,scope:string,key:string,value:string)=>{const d=page.locator(scope);await d.getByRole('textbox',{name:'Từ gốc'}).fill(key);await d.getByRole('textbox',{name:'Cách đọc'}).fill(value);
 await d.getByRole('button',{name:'Thêm cách đọc'}).click();await expect(d.getByText(`${key} → ${value}`)).toBeVisible();};
const transcribe=async(page:Page)=>{await page.getByRole('button',{name:'Chọn tệp để chép lời'}).click();await expect.poll(()=>jobs(page,'stt')).toBe(1);await idle(page);};
const NO_SOURCE='"Giữ nhạc nền" in a project without a source: the picked file is separated';
const scenarios:Record<string,(page:Page)=>Promise<void>>={
 'generate all, "Đọc từ tiếng Anh" off':generateAll,
 'generate all, "Đọc từ tiếng Anh" on':async page=>{await check(page,'Đọc từ tiếng Anh');await generateAll(page);},
 'generate the selected segment from the command palette':async page=>{
  await pick(page,5);await page.keyboard.press('Control+k');await page.getByRole('dialog',{name:'Bảng lệnh'}).getByRole('option',{name:'Tạo thêm một bản đọc cho đoạn đang chọn'}).click();await generated(page,1);
 },
 'export audio, plain':async page=>{await exportOptions(page);await exported(page);},
 'export audio, "Theo mốc phụ đề"':async page=>{await exportOptions(page);await check(page,'Theo mốc phụ đề');await exported(page);},
 'export audio, "Theo mốc phụ đề" and "Giữ nhạc nền"':async page=>{
  await exportOptions(page);await check(page,'Theo mốc phụ đề');
  const keep=page.getByRole('checkbox',{name:'Giữ nhạc nền'});await expect(page.locator('label',{has:keep})).toHaveAttribute('title',/nguồn có nhạc\.mp4/); // the source is loaded
  await keep.click();await expect(keep).toBeChecked();await expect.poll(()=>jobs(page,'separate')).toBe(1);
  await page.evaluate(()=>Object.assign((window as any).__jobs.find((j:any)=>j.kind==='separate'),{status:'succeeded',progress:1,result:{asset_id:'bg-stem',path:'C:\\assets\\bg-stem.flac'}}));
  await exported(page);
 },
 [NO_SOURCE]:async page=>{
  await exportOptions(page);await check(page,'Theo mốc phụ đề');const keep=page.getByRole('checkbox',{name:'Giữ nhạc nền'});await keep.click();await expect(keep).toBeChecked();
  await expect(page.getByRole('status').filter({hasText:'Đang tách nhạc nền từ phỏng vấn.wav'})).toBeVisible();
 },
 'export audio, "Mỗi chương một file"':async page=>{await exportOptions(page);await check(page,'Mỗi chương một tệp');await exported(page,true);},
 'edit (a): take 2 chosen in the inspector, then export':async page=>{
  await page.getByRole('combobox',{name:'Bản đọc đang dùng'}).selectOption('t1b');await exportOptions(page);await exported(page);
 },
 'edit (b): a row\'s voice and speed changed, then generate with "Tự kiểm bằng Whisper" on':async page=>{
  await pick(page,3); // the voice and speed selects are in the inspector, which shows the selected segment
  await page.getByRole('combobox',{name:'Giọng đoạn 3'}).selectOption('v-ref');await page.getByRole('combobox',{name:'Tốc độ đọc đoạn 3'}).selectOption('1.15');await check(page,'Tự nghe kiểm');
  await row(page,3).getByRole('button',{name:'Tạo bản đọc mới'}).click();await generated(page,1);
 },
 'edit (c): a project dictionary entry added, then generate all':async page=>{
  await page.getByText('Từ điển phát âm',{exact:true}).click();await addEntry(page,'.inspector','sách nói','sách đọc thành tiếng');await generateAll(page);
 },
 'edit (d): a transcript end time edited, "Thành kịch bản", generate, then export by subtitle cues':async page=>{
  // Rows 1 and 2 share a speaker, so they become one line whose cue ends where row 2 now ends.
  await go(page,'Chép lời');await page.locator('.tr-time').nth(1).click();const end=page.getByRole('textbox',{name:'Kết thúc'});await end.fill('0:05,000');await end.press('Enter');await expect(page.locator('.tr-time').nth(1)).toHaveAccessibleName(/– 0:05,000$/);
  await page.getByRole('button',{name:'Đọc bản này'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 9'})).toBeVisible();
  // Since 2.8 a new segment rests as long as a person would; the fixture's rest 300 ms, which `rest` types for them (an export by cues uses no rest).
  // Since 2.0 each speaker gets a voice of their own; the fixture's segments have the default one, so it is chosen for them here.
  await pick(page,7);await rest(page); // since 2.8 the old last passage rests anew once others follow it
  for(const n of [8,9]){await pick(page,n);await page.getByRole('combobox',{name:`Giọng đoạn ${n}`}).selectOption('');await rest(page);await row(page,n).hover();await row(page,n).getByRole('button',{name:'Tạo giọng'}).click();await expect(row(page,n).getByRole('button',{name:'Tạo bản đọc mới'})).toBeVisible();}
  await exportOptions(page);await check(page,'Theo mốc phụ đề');await exported(page);
 },
 'edit (e): every inspector field of a segment, then export as MP3 without "Chuẩn hóa"':async page=>{
  await pick(page,2); // its trim end is unset
  await page.getByText('Chỉnh âm',{exact:true}).click();
  await page.getByRole('textbox',{name:'Chương',exact:true}).fill('Chương 1b');
  for(const [label,value] of [['Nghỉ sau (ms)','750'],['Âm lượng (dB)','-4.5'],['Cắt đầu (ms)','120'],['Cắt cuối (ms)','0'],['To dần (ms)','35'],['Nhỏ dần (ms)','90']])await type(page,label,value);
  await pick(page,4);await page.getByRole('textbox',{name:'Chương',exact:true}).fill(''); // a cleared chapter is null, not ''
  await pick(page,6);await type(page,'Cắt cuối (ms)','1600');
  await exportOptions(page,'MP3');await page.getByRole('checkbox',{name:'Cân âm lượng'}).uncheck();await exported(page);
 },
 // The caret is not where a split without one would cut (the sentence end nearest the middle, after TP.HCM.).
 'edit (f): split at the caret, merge with the next segment, move down, then generate all and export by subtitle cues':async page=>{
  const more=async(n:number,item:string)=>{await row(page,n).hover();await row(page,n).getByRole('button',{name:`Thao tác khác cho đoạn ${n}`,exact:true}).click();await row(page,n).getByRole('menuitem',{name:item}).click();};
  const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await text.click();await text.press('Control+Home');for(let i=0;i<'Chào mừng đến TP.HCM. [nghỉ 0.5s]'.length;i++)await text.press('ArrowRight');
  await more(1,'Chia đoạn tại con trỏ');await expect(text).toHaveValue('Chào mừng đến TP.HCM. [nghỉ 0.5s]');await rest(page); // since 2.8 nothing is added after a pause mark
  await more(4,'Gộp với đoạn sau');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 4'})).toHaveValue('Trí tuệ AI giúp làm sách nói. Tôi đã đọc 3 chương.');
  await more(6,'Đưa đoạn xuống');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 6'})).toHaveValue('Hết.');
  // Most segments keep a take, which the render payload lists, so each one is generated from its own row, in order.
  for(let n=1;n<=7;n++){await row(page,n).hover();await row(page,n).getByRole('button',{name:/^Tạo (giọng|bản đọc mới)$/}).click();await generated(page,n);}
  await exportOptions(page);await check(page,'Theo mốc phụ đề');await exported(page);
 },
 'stt: model, language, diarization and a speaker range':async page=>{
  await go(page,'Chép lời');await check(page,'Phân biệt người nói');await page.getByRole('button',{name:'Tùy chọn',exact:true}).click();
  await page.getByRole('combobox',{name:'Độ chính xác chép lời'}).selectOption('whisper-turbo');await page.getByRole('combobox',{name:'Ngôn ngữ chép lời'}).selectOption('auto');await page.getByRole('combobox',{name:'Số người nói'}).selectOption('3-4');await transcribe(page);
 },
 'stt: the defaults, without diarization':async page=>{await go(page,'Chép lời');await transcribe(page);},
 'voice library: clone_preview of a picked sample, then save it as a voice':async page=>{
  await go(page,'Giọng');await page.getByRole('button',{name:/^Tạo giọng/}).click();await page.getByRole('button',{name:'Chọn tệp có sẵn'}).click();await expect(page.getByText('phỏng vấn.wav')).toBeVisible();
  await expect(page.getByText('Đang chờ đến lượt làm sạch…')).toBeVisible();
  await page.getByRole('textbox',{name:'Tên giọng'}).fill('Giọng phỏng vấn');await check(page,'Tôi có quyền dùng giọng trong mẫu này.');
  await page.getByRole('button',{name:'Thêm giọng'}).click();await expect(page.getByRole('status').filter({hasText:'Đã thêm giọng Giọng phỏng vấn.'})).toBeVisible();
 },
 'models: the app dictionary gets two entries, then generate all':async page=>{
  // TP.HCM is in the project dictionary too, which wins.
  await go(page,'Cài đặt');await page.getByText('Từ điển phát âm chung',{exact:true}).click();await addEntry(page,'.app-dictionary','TP.HCM','tê pê hát xê em');await addEntry(page,'.app-dictionary','weekend','cuối tuần');
  await go(page,'Đọc');await generateAll(page);
 },
 'models: "Bộ xử lý" set to Python for TTS, STT, export and the cloned-voice preview':async page=>{
  await go(page,'Cài đặt');await page.getByText('Nâng cao',{exact:true}).click(); // the processor panel is folded away
  for(const label of [/^Đọc/,'Chép lời','Lưu tệp','Làm sạch mẫu giọng']){const s=page.locator('.engine-rows label').filter({hasText:label}).locator('select');await s.selectOption('python');await expect(s).toHaveValue('python');}
 },
};

const UNREAD={segments:data.project.segments.map((s:any)=>({...s,takes:[],selected_take_id:null}))};
for(const name of new Set([...Object.keys(expected),...Object.keys(scenarios)]))test(name,async({page})=>{
 expect(scenarios[name],'a fixture entry that no scenario drives').toBeDefined();
 await open(page,name===NO_SOURCE?{source_asset_id:null}:/generate all\b/.test(name)&&!name.startsWith('edit (f)')?UNREAD:{});await scenarios[name](page);
 const sent=canon(await page.evaluate(()=>(window as any).__sent)),file=test.info().outputPath('payloads.json');writeFileSync(file,sent);await test.info().attach('payloads',{path:file});
 expect(expected[name],'a scenario without a fixture entry').toBeDefined();
 expect(sent).toBe(canon(expected[name]));
});
