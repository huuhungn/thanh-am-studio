import {test,expect,type Page} from '@playwright/test';
// The first page: one box, one button that says what it does on this machine now, and the ways in beside it. read.spec.ts has the plain path (paste, "Đọc", hear it to the end,
// and the same with the voice pack missing); this file has what happens around it: what is said while the pack downloads, what is kept when something fails, and the same for the transcribing page.
// Tauri is mocked. No job moves by itself: a test moves it with move(), as the backend would between two polls.
test.use({storageState:{cookies:[],origins:[]}});
test.describe.configure({mode:'parallel'});
type Job={id:string;kind:string;status:string;progress?:number;model?:string};
type Options={voice?:boolean;stt?:boolean;projects?:number;jobs?:Job[];pick?:string|null};
const wav=(()=>{const rate=8000,n=rate*2,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);return b;})();
const mock=({voice=false,stt=false,projects:count=0,jobs:first=[],pick=null}:Options)=>{
 const w=window as any,copy=(v:unknown)=>JSON.parse(JSON.stringify(v)),now=()=>new Date().toISOString();w.isTauri=true;w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const seg=(text:string)=>({id:'s1',text,normalized_text:text,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 const projects:any[]=Array.from({length:count},(_,i)=>({id:'p'+(i+1),name:'Dự án '+(i+1),updated_at:`2026-12-${20-i}T05:00:00Z`,revision:1,segments:[seg('Chữ của dự án '+(i+1)+'.')],transcript:[],dictionary:{},source_asset_id:null}));
 const models=[['vieneu-v3','Giọng đọc tiếng Việt','tts',voice],['whisper-small','Chép lời nhanh','stt',stt],['whisper-turbo','Chép lời kỹ','stt',false],['diarization','Phân biệt người nói','stt',false]].map(([id,name,engine,installed])=>({id,name,engine,installed,kind:'model',revision:'r1',license:'MIT',description:''}));
 const job=(id:string,kind:string,status:string,payload:object,project_id:string|null=null,progress=0)=>({id,kind,project_id,payload,status,progress,error:status==='failed'?'NETWORK: mất mạng':null,result:null,created_at:now(),updated_at:now()});
 const jobs:any[]=first.map(j=>job(j.id,j.kind,j.status,{model_id:j.model},null,j.progress));
 w.db={projects,jobs,models,calls:[] as [string,any][],failCreate:false};
 w.db.move=(id:string,status:string,progress=0)=>{const j=jobs.find(x=>x.id===id);Object.assign(j,{status,progress,error:status==='failed'?'NETWORK: mất mạng':null,updated_at:now()});if(status!=='succeeded')return;
  if(j.kind==='model_download'){models.find(m=>m.id===j.payload.model_id)!.installed=true;j.result={};}
  else if(j.kind==='tts'){const p=projects.find(x=>x.id===j.project_id),s=p.segments.find((x:any)=>x.id===j.payload.segment_id);s.takes.push({id:'t'+id,asset_id:'a'+id,path:'/tone.wav',duration_ms:2000,sample_rate:8000,created_at:now()});s.selected_take_id='t'+id;p.revision++;j.result={asset_id:'a'+id};}};
 const add=(kind:string,project_id:string|null,payload:object)=>{const j=job('j'+(jobs.length+1),kind,'queued',payload,project_id);jobs.unshift(j);return copy(j);};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{if(!/^(list_|plugin:event|runtime_status|get_)/.test(cmd))w.db.calls.push([cmd,copy(args??{})]);switch(cmd){
   case 'list_projects':return copy(projects.map(({id,name,updated_at,revision})=>({id,name,updated_at,revision})));
   case 'create_project':{if(w.db.failCreate)throw 'DATABASE_ERROR: disk full';const p={id:'n'+(projects.length+1),name:args.name,updated_at:now(),revision:1,segments:[],transcript:[],dictionary:{},source_asset_id:null};projects.unshift(p);return copy(p);}
   case 'load_project':return copy(projects.find(p=>p.id===args.id));
   case 'save_project':{const i=projects.findIndex(p=>p.id===args.project.id);projects[i]={...copy(args.project),revision:projects[i].revision+1};return copy(projects[i]);}
   case 'enqueue_job':return add(args.kind,args.projectId,args.payload);case 'download_model':return add('model_download',null,{model_id:args.id});
   case 'retry_job':w.db.move(args.id,'queued');return copy(jobs.find(j=>j.id===args.id));
   case 'list_jobs':return copy(jobs);case 'list_models':return copy(models);case 'list_voices':return [{id:'v1',name:'Trúc Ly',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'v1'}];
   case 'get_settings':return {dictionary:{}};case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return pick;case 'read_text_file':return 'Chữ trong tệp.\n\nĐoạn hai trong tệp.';
   default:return null;}}};
};
const start=async(page:Page,options:Options={})=>{await page.route('**/*.wav',r=>r.fulfill({body:wav,contentType:'audio/wav'}));await page.addInitScript(mock,options);await page.goto('/');await expect(box(page)).toBeVisible();};
const box=(page:Page)=>page.getByRole('textbox',{name:'Nội dung cần đọc'}),go=(page:Page)=>page.locator('.composer').getByRole('button'),segments=(page:Page)=>page.locator('article.segment');
const pack=(page:Page)=>page.locator('.need-model'),onPage=(page:Page,name:string)=>expect(page.locator('.topbar [aria-current=page]')).toHaveText(name);
const move=(page:Page,id:string,status:string,progress=0)=>page.evaluate(a=>(window as any).db.move(...a),[id,status,progress] as const);
const calls=(page:Page,...names:string[])=>page.evaluate(n=>(window as any).db.calls.filter((c:any)=>n.includes(c[0])),names) as Promise<[string,any][]>;
const asked=async(page:Page)=>(await calls(page,'enqueue_job')).map(c=>[c[1].kind,c[1].payload.text]);
const GET=/^Tải giọng rồi đọc \(\d+ MB\)$/,TEXT='Câu thứ nhất của bài.\n\nCâu thứ hai của bài.';

test('a fresh machine: the box has the focus, and the one button says what it gets first and how big that is, and why it waits',async({page})=>{
 await start(page);await expect(box(page)).toBeFocused();
 await expect(go(page)).toHaveAccessibleName(GET);await expect(go(page)).toBeDisabled();await expect(go(page)).toHaveAttribute('title','Dán hoặc gõ chữ trước đã');
 await expect(pack(page),'the button already says it').toHaveCount(0);await expect(page.getByText('Gần đây')).toHaveCount(0);
 await page.keyboard.type('Xin chào.');await expect(go(page)).toBeEnabled();expect(await calls(page,'download_model','create_project')).toEqual([]);
});
test('with the voice pack on the machine the button is just "Đọc" and nothing speaks of a download',async({page})=>{
 await start(page,{voice:true});await box(page).fill(TEXT);await expect(go(page)).toHaveText('Đọc');await expect(pack(page)).toHaveCount(0);await expect(page.locator('main')).not.toContainText('MB');
});
test('while the voice pack downloads the page says what comes next and how far it is; then the text is read with no other click',async({page})=>{
 await start(page);await box(page).fill(TEXT);await go(page).click();
 await expect(segments(page)).toHaveCount(2);await expect.poll(()=>calls(page,'download_model')).toEqual([['download_model',{id:'vieneu-v3'}]]);
 await expect(pack(page)).toContainText('Đang tải');await expect(pack(page)).toContainText('khi tải xong');
 await move(page,'j1','running',0.42);await expect(pack(page).getByRole('progressbar')).toHaveAttribute('value','0.42');expect(await asked(page),'nothing can be read yet').toEqual([]);
 await move(page,'j1','succeeded');await expect.poll(()=>asked(page)).toEqual([['tts','Câu thứ nhất của bài.'],['tts','Câu thứ hai của bài.']]);await expect(pack(page)).toHaveCount(0);
 await move(page,'j2','succeeded');await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Dừng'); // it is being heard
});
test('text written while the pack already downloads is read when that is done, with no second download',async({page})=>{
 await start(page,{jobs:[{id:'d1',kind:'model_download',status:'running',progress:0.2,model:'vieneu-v3'}]});
 await expect(pack(page)).toContainText('Đang tải');await box(page).fill('Một câu ngắn.');await expect(go(page)).toHaveText('Đọc khi tải xong');await go(page).click();
 await expect(segments(page)).toHaveCount(1);await move(page,'d1','succeeded');await expect.poll(()=>asked(page)).toEqual([['tts','Một câu ngắn.']]);expect(await calls(page,'download_model')).toEqual([]);
});
for(const status of ['failed','cancelled','interrupted'])test(`a ${status} download is offered again from where it stopped, on the bar and on the button`,async({page})=>{
 await start(page,{jobs:[{id:'d1',kind:'model_download',status,model:'vieneu-v3'}]});
 await expect(pack(page)).toContainText('Tải chưa xong');await expect(pack(page)).toContainText('Bấm để tải tiếp phần còn lại.');
 await pack(page).getByRole('button',{name:'Tải tiếp'}).click();await expect.poll(()=>calls(page,'retry_job','download_model')).toEqual([['retry_job',{id:'d1'}]]);await expect(pack(page)).toContainText('Đang tải');
 await move(page,'d1',status);await expect(pack(page)).toContainText('Tải chưa xong');
 await box(page).fill('Một câu ngắn.');await go(page).click();await expect.poll(()=>calls(page,'retry_job','download_model')).toEqual([['retry_job',{id:'d1'}],['retry_job',{id:'d1'}]]);
 await move(page,'d1','succeeded');await expect.poll(()=>asked(page)).toEqual([['tts','Một câu ngắn.']]);
});
test('a download that fails after the text was handed over loses nothing: the text stays, the page says so, and "Tải tiếp" goes on',async({page})=>{
 await start(page);await box(page).fill(TEXT);await go(page).click();await expect(segments(page)).toHaveCount(2);await expect(pack(page)).toContainText('Đang tải');
 await move(page,'j1','failed');await expect(pack(page)).toContainText('Tải chưa xong');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toHaveValue('Câu thứ nhất của bài.');
 await expect(page.locator('.play-button'),'nothing is on its way, so it does not say it waits').toHaveAttribute('aria-label','Nghe');await expect(page.getByRole('alert')).toContainText('mất mạng'); // why, and not only that the voice is missing
 await pack(page).getByRole('button',{name:'Tải tiếp'}).click();await expect.poll(()=>calls(page,'retry_job')).toEqual([['retry_job',{id:'j1'}]]);
 await move(page,'j1','succeeded');await expect(pack(page)).toHaveCount(0);
 await page.locator('.play-button').click();await expect.poll(async()=>(await asked(page))[0]).toEqual(['tts','Câu thứ nhất của bài.']);
});

test('text is kept when its project cannot be made, and the same button works once it can',async({page})=>{
 await start(page,{voice:true});await page.evaluate(()=>{(window as any).db.failCreate=true;});await box(page).fill(TEXT);await go(page).click();
 await expect(page.getByRole('alert')).toBeVisible();await expect(box(page)).toHaveValue(TEXT);await expect(segments(page)).toHaveCount(0);await expect(go(page)).toBeEnabled();
 await page.evaluate(()=>{(window as any).db.failCreate=false;});await go(page).click();await expect(segments(page)).toHaveCount(2);await expect(page.getByRole('alert')).toHaveCount(0);
});
test('text outlives a reload until it is read; a new project then starts with an empty box',async({page})=>{
 await start(page,{voice:true});await box(page).fill(TEXT);await page.reload();await expect(box(page)).toHaveValue(TEXT);
 await go(page).click();await expect(segments(page)).toHaveCount(2);
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.getByRole('button',{name:'Dự án mới',exact:true}).click();await expect(box(page)).toHaveValue('');await expect(box(page)).toBeFocused();
 await page.reload();await expect(box(page)).toHaveValue('');
});
test('text outlives a look at another page',async({page})=>{
 await start(page,{voice:true});await box(page).fill(TEXT);await page.getByRole('button',{name:'Chép lời từ âm thanh'}).click();await onPage(page,'Chép lời');
 await page.getByRole('button',{name:'Đọc',exact:true}).click();await expect(box(page)).toHaveValue(TEXT);
});

test('"Gần đây" lists the three newest projects by name and day; a click opens one',async({page})=>{
 await start(page,{voice:true,projects:5});const recent=page.locator('.recent').getByRole('button');
 await expect(recent).toHaveCount(3);await expect(recent).toContainText(['Dự án 1','Dự án 2','Dự án 3']);await expect(recent.first()).toContainText('20/12/2026');
 await recent.nth(1).click();await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue('Dự án 2');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toHaveValue('Chữ của dự án 2.');
});
test('"Mở tệp chữ" makes a project of the file; closing the file dialog leaves the page and its text alone',async({page})=>{
 await start(page,{voice:true,pick:null});await box(page).fill('Đang gõ dở.');await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect.poll(()=>calls(page,'plugin:dialog|open')).toHaveLength(1);await expect(box(page)).toHaveValue('Đang gõ dở.');expect(await calls(page,'create_project')).toEqual([]);
});
test('"Mở tệp chữ" names the project after the file and waits for "Nghe"',async({page})=>{
 await start(page,{voice:true,pick:'C:/x/Bến sông.txt'});await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(segments(page)).toHaveCount(2);await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue('Bến sông');await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Nghe');expect(await asked(page)).toEqual([]);
});
test('"Nghe bài mẫu" opens the sample and reads it',async({page})=>{
 await start(page,{voice:true});await page.getByRole('button',{name:'Nghe bài mẫu'}).click();await expect(segments(page).first()).toBeVisible();await expect.poll(async()=>(await asked(page))[0]?.[0]).toBe('tts');
});
test('with no voice pack the sample is "Mở bài mẫu": it opens at its text and offers the pack, and a download of that size starts only when asked for',async({page})=>{
 await start(page);await page.getByRole('button',{name:'Mở bài mẫu'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toBeFocused();
 await expect(pack(page).getByRole('button',{name:/^Tải \(\d+ MB\)$/})).toBeVisible();expect(await calls(page,'download_model')).toEqual([]);
});

const paste=(page:Page,text:string,on='body')=>page.evaluate(([t,s])=>{const d=new DataTransfer();d.setData('text/plain',t);document.querySelector(s)!.dispatchEvent(new ClipboardEvent('paste',{clipboardData:d,bubbles:true,cancelable:true}));},[text,on]);
test('text pasted anywhere on the page lands in the box, after what is there; one word or a paste over a dialog does not',async({page})=>{
 await start(page,{voice:true});await page.locator('main h2').click();await paste(page,'Câu dán\r\nở ngoài ô.');await expect(box(page)).toHaveValue('Câu dán\nở ngoài ô.');await expect(box(page)).toBeFocused();
 await paste(page,'Thêm nữa.');await expect(box(page)).toHaveValue('Câu dán\nở ngoài ô.\nThêm nữa.');
 await paste(page,'chữ');await page.keyboard.press('Control+k');await expect(page.getByRole('dialog')).toBeVisible();await paste(page,'Không vào đâu cả.');await page.keyboard.press('Escape');await expect(page.getByRole('dialog')).toHaveCount(0);
 await expect(box(page)).toHaveValue('Câu dán\nở ngoài ô.\nThêm nữa.');
});
test('the keyboard alone is enough: Ctrl+Enter reads, Tab goes through the page in its visual order, Enter opens a recent project at its text',async({page})=>{
 await start(page,{voice:true,projects:2});await expect(box(page)).toBeFocused();await page.keyboard.type('Xin chào.');
 for(const name of ['Đọc','Tốc độ đọc','Trúc Ly','Tất cả giọng','Mở tệp chữ','Chép lời từ âm thanh','Nghe bài mẫu','Mở Dự án 1','Mở Dự án 2']){await page.keyboard.press('Tab');await expect(page.locator('main').getByRole(name==='Tốc độ đọc'?'combobox':'button',{name,exact:true})).toBeFocused();}
 await page.keyboard.press('Enter');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toBeFocused();await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue('Dự án 2');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.getByRole('button',{name:'Dự án mới',exact:true}).click();await expect(box(page)).toHaveValue('Xin chào.');
 await page.keyboard.press('Control+Enter');await expect.poll(()=>asked(page)).toEqual([['tts','Xin chào.']]);await expect(page.locator('.play-button')).toBeFocused(); // Space stops it from here
});

test('the transcribing page without its pack: what is missing, its size, and the file button says why it waits; it is free when the pack is there',async({page})=>{
 await start(page);await page.getByRole('button',{name:'Chép lời từ âm thanh'}).click();const file=page.getByRole('button',{name:'Chọn tệp để chép lời'});
 await expect(pack(page)).toHaveAttribute('aria-label','Chép lời');await expect(pack(page)).toContainText(/Tải một lần, \d+ MB\. Sau đó dùng không cần mạng\./);await expect(file).toBeDisabled();await expect(file).toHaveAttribute('title',/^Chưa tải gói /);
 await pack(page).getByRole('button',{name:/^Tải \(\d+ MB\)$/}).click();await expect.poll(()=>calls(page,'download_model')).toEqual([['download_model',{id:'whisper-small'}]]);
 await expect(pack(page)).toContainText('Đang tải chép lời');await expect(file).toHaveAttribute('title',/^Đang tải gói /);await onPage(page,'Chép lời');
 await move(page,'j1','succeeded');await expect(pack(page)).toHaveCount(0);await expect(file).toBeEnabled();
});
for(const status of ['failed','cancelled','interrupted'])test(`a ${status} download of the transcribing pack is offered again from where it stopped`,async({page})=>{
 await start(page,{jobs:[{id:'d1',kind:'model_download',status,model:'whisper-small'}]});await page.getByRole('button',{name:'Chép lời từ âm thanh'}).click();
 await expect(pack(page)).toContainText('Tải chưa xong');await pack(page).getByRole('button',{name:'Tải tiếp'}).click();await expect.poll(()=>calls(page,'retry_job','download_model')).toEqual([['retry_job',{id:'d1'}]]);
});
test('telling the speakers apart asks for its own pack, only while that box is ticked',async({page})=>{
 await start(page,{stt:true});await page.getByRole('button',{name:'Chép lời từ âm thanh'}).click();const box=page.getByRole('checkbox',{name:'Phân biệt người nói'}),file=page.getByRole('button',{name:'Chọn tệp để chép lời'});
 await expect(file).toBeEnabled();await expect(pack(page)).toHaveCount(0);
 await box.check();await expect(pack(page)).toHaveAttribute('aria-label','Phân biệt người nói');await expect(file).toBeDisabled();
 await box.uncheck();await expect(pack(page)).toHaveCount(0);await expect(file).toBeEnabled();
 await box.check();await pack(page).getByRole('button',{name:/^Tải \(/}).click();await expect.poll(()=>calls(page,'download_model')).toEqual([['download_model',{id:'diarization'}]]);
});
test('a download started or taken up again with the keyboard does not drop the focus',async({page})=>{
 await start(page);await page.getByRole('button',{name:'Chép lời từ âm thanh'}).click();const lost=()=>page.evaluate(()=>document.activeElement===document.body);
 await pack(page).getByRole('button',{name:/^Tải \(/}).focus();await page.keyboard.press('Enter');await expect(pack(page)).toContainText('Đang tải');expect(await lost(),'after the button went away').toBe(false);
 await move(page,'j1','failed');await pack(page).getByRole('button',{name:'Tải tiếp'}).focus();await page.keyboard.press('Enter');await expect(pack(page)).toContainText('Đang tải');expect(await lost(),'after "Tải tiếp" went away').toBe(false);
 await move(page,'j1','succeeded');await expect(pack(page)).toHaveCount(0);await expect(page.getByRole('button',{name:'Chọn tệp để chép lời'})).toBeFocused();
});
for(const [width,height] of [[1440,900],[800,720],[640,720],[456,320]])for(const name of ['Đọc','Chép lời'])test(`at ${width}x${height} the ${name==='Đọc'?'start':'empty transcribing'} page does not scroll sideways and its buttons are whole`,async({page})=>{
 await page.setViewportSize({width,height});await start(page,{projects:3,jobs:[{id:'d1',kind:'model_download',status:'failed',model:'vieneu-v3'}]});await box(page).fill('Mai: Chào anh.\nNam: Chào em.');await page.getByRole('button',{name,exact:true}).first().click();await onPage(page,name);
 expect(await page.evaluate(()=>document.documentElement.scrollWidth-innerWidth)).toBeLessThanOrEqual(0);
 expect(await page.locator('main button:visible').evaluateAll(l=>l.filter(b=>{const r=b.getBoundingClientRect();return r.left<0||r.right>innerWidth||r.height<24||b.scrollWidth>b.clientWidth+1;}).map(b=>b.textContent))).toEqual([]);
});
