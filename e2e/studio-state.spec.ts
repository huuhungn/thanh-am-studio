import {test,expect,type Page} from '@playwright/test';
// Round 1.0.30, lane A2: the "Tải lại" button, the dictionary's open state, a speaker sample across a project switch, and a row that is not a hit.
// Tauri is mocked as in busy-focus: window.__disk holds both projects, window.__jobs is the queue the poll returns, window.__calls records every command.
const mock=()=>{
 const w=window as any,now=new Date().toISOString(),ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));w.isTauri=true;w.__calls=[];w.__jobs=[];w.__failSave=false;
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:now});
 const seg=(id:string)=>({id,text:'Câu '+id+'.',normalized_text:'Câu '+id+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+id)],selected_take_id:'t'+id,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 // One transcript row of 12 s by speaker 0 in both projects, so each has a "Người 1" with a 6 s sample.
 const mk=(id:string,name:string)=>({id,name,updated_at:now,revision:1,segments:[seg(id+'a')],transcript:[{id:'r1',start_ms:0,end_ms:12000,text:'Xin chào các bạn.',speaker:0}],dictionary:{},source_asset_id:'src'});
 w.__disk={p1:mk('p1','Dự án A'),p2:mk('p2','Dự án B')};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},invoke:async(cmd:string,args:any)=>{w.__calls.push({cmd,args:ipc(args??{})});switch(cmd){
  case 'list_projects':return Object.values<any>(w.__disk).map(p=>({id:p.id,name:p.name,updated_at:p.updated_at,revision:p.revision}));
  case 'load_project':return ipc(w.__disk[args.id]);
  case 'save_project':{if(w.__failSave)throw 'WORKER_ERROR: disk full';w.__disk[args.project.id]={...ipc(args.project),revision:args.project.revision+1};return ipc(w.__disk[args.project.id]);}
  case 'list_jobs':return ipc(w.__jobs);case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
  case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,total_memory_mb:7910,message:''};
  case 'get_asset':return {id:'src',path:'/tone.wav',name:'phong-van.wav',duration_ms:20000,sample_rate:8000};
  default:return null;}}};
};
const tone=()=>{const rate=8000,n=rate*20,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);return b;};
const start=async(page:Page)=>{await page.route('**/tone.wav',r=>r.fulfill({body:tone(),headers:{'content-type':'audio/wav'}}));await page.addInitScript(mock);await page.goto('/');};
const openProject=async(page:Page,name:string)=>{
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();
 await page.locator('.rows .row').filter({hasText:name}).locator('.row-open').click();
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).length as number,cmd);
const reload=(page:Page)=>page.getByRole('button',{name:'Tải lại',exact:true});
const finishTts=(page:Page)=>page.evaluate(()=>{const now=new Date().toISOString();(window as any).__jobs.push({id:'tts1',kind:'tts',project_id:'p1',payload:{segment_id:'p1a'},status:'succeeded',progress:1,error:null,result:null,created_at:now,updated_at:now});});

// Item 3: the button offers takes that are not loaded yet; it is not a permanent fixture of every project that ever made a take.
test('after a TTS job succeeds and the takes are loaded by themselves, the reload button is not shown',async({page})=>{
 await start(page);await openProject(page,'Dự án A');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
 const before=await calls(page,'load_project');
 await finishTts(page);
 await expect.poll(()=>calls(page,'load_project')).toBeGreaterThan(before); // the automatic reload ran
 await expect(reload(page)).toHaveCount(0);
});
test('with unsaved edits the automatic reload waits, the button is shown, and using it takes the button away',async({page})=>{
 await start(page);await openProject(page,'Dự án A');const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await expect(text).toBeVisible();
 await page.evaluate(()=>{(window as any).__failSave=true;}); // the edit stays unsaved
 await text.fill('Câu đang sửa.');
 await finishTts(page);
 await expect(reload(page)).toBeVisible();
 const before=await calls(page,'load_project');
 page.once('dialog',d=>void d.accept());await reload(page).click();
 await expect.poll(()=>calls(page,'load_project')).toBeGreaterThan(before);
 await expect(text).toHaveValue('Câu p1a.');await expect(reload(page)).toHaveCount(0);
});

// Item 4: the toggle says whether the editor under it is open (a native details does), and the editor is there only then.
test('"Từ điển phát âm" reports its state as an open or closed details',async({page})=>{
 await start(page);await openProject(page,'Dự án A');
 const toggle=page.locator('.inspector summary',{hasText:/^Từ điển phát âm$/}),details=page.locator('.inspector details',{has:page.locator('summary',{hasText:/^Từ điển phát âm$/})}),word=page.locator('.inspector').getByRole('textbox',{name:'Từ gốc'});
 await expect(details).toHaveJSProperty('open',false);await expect(word).toBeHidden();
 await toggle.click();await expect(details).toHaveJSProperty('open',true);await expect(word).toBeVisible();
 await toggle.click();await expect(details).toHaveJSProperty('open',false);await expect(word).toBeHidden();
});

// Item 5: a sample that is playing when another project is opened must not leave the new project's "Người 1" reading "Dừng mẫu".
test('a speaker sample that was playing in one project is not shown as playing in the next',async({page})=>{
 await start(page);await openProject(page,'Dự án A');await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await page.getByRole('button',{name:'Nghe mẫu Người 1',exact:true}).click();
 await expect(page.getByRole('button',{name:'Dừng mẫu Người 1',exact:true})).toBeVisible();
 await openProject(page,'Dự án B');await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await expect(page.locator('.transcript-row')).toHaveCount(1);
 await expect(page.getByRole('button',{name:'Nghe mẫu Người 1',exact:true})).toBeVisible();
 await expect(page.getByRole('button',{name:'Dừng mẫu Người 1',exact:true})).toHaveCount(0);
});

// Item 6: a row that does not match is kept only while focus is inside it (the row you are typing in), not for the rest of the session.
test('after editing a row, a search with no match lists no row',async({page})=>{
 await start(page);await openProject(page,'Dự án A');await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const field=page.locator('[data-row="r1"] textarea');await field.focus();await field.fill('Xin chào các bạn nhé.');
 const search=page.getByLabel('Tìm trong bản chép lời');await search.fill('zzz');
 await expect(page.locator('.search-count')).toHaveText('0 kết quả');
 await expect(page.locator('.transcript-row')).toHaveCount(0);
});
