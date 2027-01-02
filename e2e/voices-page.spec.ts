import {test,expect,type Page} from '@playwright/test';
import {expectHeard,listen} from './heard';
import {readFileSync} from 'node:fs';
// The page of the voices, and the choice of a voice before the first reading. Tauri is mocked; play() records the source, and `read_speak` answers when the test lets it.
const presets=JSON.parse(readFileSync('worker/voices.json','utf8')).voices.map((v:any)=>({id:v.id,name:v.id,kind:'preset',reference_asset_id:null,consent:false,engine_voice_id:v.id}));
const project={id:'p1',name:'Bài mở',revision:1,created_at:'2026-01-01T00:00:00Z',updated_at:'2026-01-01T00:00:00Z',dictionary:{},transcript:[],segments:[{id:'s1',text:'Xin chào.',normalized_text:'',speaker:'',voice_id:null,emotion:'neutral',speed:1,pause_ms:200,gain_db:0,fade_in_ms:0,fade_out_ms:0,trim_start_ms:0,trim_end_ms:null,takes:[],selected_take_id:null}]};
const first:string=JSON.parse(readFileSync('worker/voices.json','utf8')).default_voice;
type World={ready?:boolean;hold?:boolean;project?:boolean;/** The project is a transcript nothing reads yet. */transcript?:boolean;refuse?:string};
const mock=({o,presets,project}:{o:World;presets:any[];project:any})=>{
 const w=window as any,calls:any[]=[],callbacks:any[]=[],jobs:any[]=[];let projects:any[]=o.transcript?[{...project,segments:[],transcript:[{id:'r1',start_ms:0,end_ms:2000,text:'Một câu đã chép'}]}]:o.project?[project]:[],voices=[...presets,{id:'own1',name:'Giọng mẹ',kind:'reference',reference_asset_id:'a9',consent:true,engine_voice_id:null}];
 w.isTauri=true;w.__calls=calls;w.__jobs=jobs;w.__played=[];w.__listeners={};
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.getAttribute('src'));return Promise.resolve();};
 w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:any)=>callbacks.push(f)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:cmd==='read_speak'?{texts:args.texts,voiceId:args.voiceId}:args});switch(cmd){
   case 'list_projects':return structuredClone(projects.map(p=>({id:p.id,name:p.name,revision:p.revision,updated_at:p.updated_at})));case 'load_project':return structuredClone(projects.find(p=>p.id===args.id));
   case 'create_project':{const p={...project,id:'new',name:args.name,segments:[]};projects.push(p);return structuredClone(p);}case 'save_project':{const p={...args.project,revision:args.project.revision+1};projects=projects.map(x=>x.id===p.id?p:x);return structuredClone(p);}
   case 'list_voices':return structuredClone(voices);case 'get_settings':return {dictionary:{VN:'Việt Nam'}};
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:o.ready!==false,revision:'r',license:'Apache-2.0',description:''}];
   case 'list_jobs':return structuredClone([...jobs].reverse());case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'get_asset':return {id:args.id,path:`C:\\assets\\${args.id}.m4a`,name:'',duration_ms:null,sample_rate:null};case 'import_asset':if(args.path.includes('hỏng'))throw 'FILE_IN_USE';return {id:args.path.includes('mẹ')?'a9':args.path,path:'C:\\assets\\d.m4a',name:args.path.split('\\').pop(),duration_ms:null,sample_rate:null};
   case 'enqueue_job':{const job={id:'j'+(jobs.length+1),kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date().toISOString(),updated_at:new Date().toISOString()};jobs.push(job);return job;}
   case 'save_voice':voices=voices.map(v=>v.id===args.voice.id?args.voice:v);return args.voice;
   case 'delete_voice':if(o.refuse)throw o.refuse;voices=voices.filter(v=>v.id!==args.id);return null;
   case 'plugin:event|listen':w.__listeners[args.event]=callbacks[args.handler];return 1;
   case 'read_speak':{const send=()=>callbacks[args.onAudio.id]({index:0,message:new Uint8Array(44).buffer});if(o.hold)return new Promise(r=>w.__speak=()=>{send();r(null);});send();return null;}
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const played=(page:Page)=>page.evaluate(()=>(window as any).__played as string[]);
const button=(page:Page,name:string|RegExp)=>typeof name==='string'?page.getByRole('button',{name,exact:true}):page.getByRole('button',{name});
const start=async(page:Page,o:World={})=>{page.on('dialog',d=>d.accept().catch(()=>{}));await page.addInitScript(mock,{o,presets,project});await page.goto('/');await expect(page.getByRole('textbox',{name:'Nội dung cần đọc'})).toBeVisible();};
const voices=async(page:Page,o:World={})=>{await start(page,o);await button(page,'Giọng').click();await expect(page.getByRole('heading',{level:1,name:'Giọng'})).toBeVisible();};
const stage=(page:Page)=>page.getByRole('region',{name:'Giọng đang xem'});

test('a press on a voice puts it on stage and lets it speak; search and filter narrow the list',async({page})=>{
 await voices(page);await expect(stage(page).getByRole('heading')).toHaveText(first);await expect(stage(page).getByText('Dùng cho bài mới')).toBeVisible();
 await button(page,/^Minh Đức/).click();await expect(stage(page).getByRole('heading')).toHaveText('Minh Đức');await expect(button(page,/^Minh Đức/)).toHaveAttribute('aria-pressed','true');await expect(stage(page).getByText('Dùng cho bài mới')).toHaveCount(0);
 expect((await played(page)).at(-1)).toMatch(/^\/voices\//);await expect(button(page,'Dừng')).toBeVisible();await button(page,/^Minh Đức/).click();await expect(button(page,'Nghe')).toBeVisible(); // the same voice again stops it
 const cards=page.locator('.voice-card:not(.voice-new)'),all=await cards.count();expect(all).toBe(presets.length+1);
 await page.getByRole('searchbox',{name:'Tìm giọng'}).fill('mien trung');expect(await cards.count()).toBeLessThan(6);await expect(page.getByRole('status').filter({hasText:/^\d+ giọng$/})).toHaveText(`${await cards.count()} giọng`);
 await page.keyboard.press('Escape');await expect(cards).toHaveCount(all);await button(page,'Nữ').click();expect(await cards.locator('small').allTextContents()).toEqual(expect.not.arrayContaining([expect.stringMatching(/^Nam/)]));
 await page.getByRole('searchbox',{name:'Tìm giọng'}).fill('khong co ai');await expect(page.getByText('Không có giọng nào khớp.')).toBeVisible();await button(page,'Xem tất cả giọng').click();await expect(cards).toHaveCount(all);
});
test('the voice on stage reads a sentence of the user, once per sentence, and a reading given up stays silent',async({page})=>{
 await voices(page,{hold:true});const field=page.getByLabel('Cho giọng này đọc thử câu của bạn');await field.fill('Chào VN');await field.press('Enter');
 await expect(button(page,'Đang đọc thử… Bỏ')).toBeVisible();expect(await calls(page,'read_speak')).toEqual([{texts:['Chào Việt Nam'],voiceId:first}]);expect(await calls(page,'enqueue_job')).toEqual([]);
 await button(page,'Đang đọc thử… Bỏ').click();await page.evaluate(()=>(window as any).__speak());await page.waitForTimeout(150);expect(await played(page)).toEqual([]);
 await button(page,'Đọc thử').click();await expect(button(page,'Đang đọc thử… Bỏ')).toBeFocused();await page.evaluate(()=>(window as any).__speak());await expect.poll(()=>played(page)).toEqual([expect.stringMatching(/^blob:/)]);await expect(page.locator('.trial').getByRole('button',{name:'Dừng'})).toBeFocused();
 await page.locator('.trial').getByRole('button',{name:'Dừng'}).click();await button(page,'Đọc thử').click();await expect.poll(async()=>(await played(page)).length).toBe(2);expect(await calls(page,'read_speak')).toHaveLength(2); // heard again, not made again
 await field.fill('Câu khác');await field.press('Enter');await expect.poll(async()=>(await calls(page,'read_speak')).length).toBe(3); // while the first is still heard, a changed sentence is read at once
 await page.evaluate(()=>(window as any).__speak());await expect.poll(async()=>(await played(page)).length).toBe(3);
 await field.fill('Chào VN');await field.press('Enter');await expect.poll(async()=>(await played(page)).length,'one made before is heard at once too').toBe(4);expect(await calls(page,'read_speak')).toHaveLength(3);
 await field.fill('...');await expect(button(page,'Đọc thử')).toHaveAttribute('aria-disabled','true');
});
test('without the voice pack a sentence cannot be tried, and the page says why and offers the pack',async({page})=>{
 await voices(page,{ready:false});await expect(button(page,'Đọc thử')).toHaveAccessibleDescription('Chưa tải giọng đọc');await expect(page.getByRole('region',{name:'Giọng đọc'})).toBeVisible();
 await button(page,'Nghe').click();await expect.poll(async()=>(await played(page)).length).toBe(1); // its own clip ships with the app
});
test('one of your own voices is renamed in place and deleted after a question',async({page})=>{
 await listen(page);await voices(page);await button(page,/^Giọng mẹ/).click();await button(page,'Đổi tên giọng Giọng mẹ').click();const field=page.getByLabel('Tên mới của giọng');await expect(field).toBeFocused();
 await field.fill('Bỏ');await field.press('Escape');await expect(stage(page).getByRole('heading')).toHaveText('Giọng mẹ');expect(await calls(page,'save_voice')).toEqual([]);await expect(button(page,'Đổi tên giọng Giọng mẹ')).toBeFocused();
 await page.keyboard.press('Enter');await field.fill('Giọng bà');await field.press('Enter');await expect(stage(page).getByRole('heading')).toHaveText('Giọng bà');expect(await calls(page,'save_voice')).toMatchObject([{voice:{id:'own1',name:'Giọng bà',reference_asset_id:'a9'}}]);
 await button(page,'Xóa giọng Giọng bà').click();await expect(page.getByRole('main').getByText('Đã xóa giọng Giọng bà.')).toBeVisible();await expectHeard(page,'Đã xóa giọng Giọng bà.');await expect(stage(page).getByRole('heading')).toHaveText(first);expect(await calls(page,'delete_voice')).toEqual([{id:'own1'}]);await expect(button(page,/^Giọng bà/)).toHaveCount(0);await expect(button(page,/^Tạo giọng của chính bạn/)).toBeVisible();
 await button(page,'Chép lời').click();await expect(page.getByRole('main').getByText('Đã xóa giọng Giọng bà.'),'it was said where it was done').toHaveCount(0);
});
test('a voice stays when the question is answered no, or when a job still needs it',async({page})=>{
 await voices(page,{refuse:'VOICE_BUSY'});await page.evaluate(()=>{window.confirm=()=>false;});await button(page,/^Giọng mẹ/).click();await button(page,'Xóa giọng Giọng mẹ').click();await page.waitForTimeout(200);expect(await calls(page,'delete_voice')).toEqual([]);
 await page.evaluate(()=>{window.confirm=()=>true;});
 await button(page,'Xóa giọng Giọng mẹ').click();await expect(page.getByRole('alert')).toContainText('Giọng này đang được dùng trong Hàng đợi');await expect(button(page,/^Giọng mẹ/)).toBeVisible();
});
test('a file dropped on this page becomes a sample; on the other pages it is still transcribed or read',async({page})=>{
 await voices(page);const drop=(type:string)=>page.evaluate(t=>{const f=(window as any).__listeners;const payload={type:t,paths:['C:\\AN222.m4a'],position:{x:1,y:1}};f[`tauri://drag-${t}`]?.({event:`tauri://drag-${t}`,id:1,payload});},type);
 await drop('enter');await expect(page.getByText('Thả để tạo giọng')).toBeVisible();await drop('drop');
 await expect(page.getByRole('heading',{level:1,name:'Tạo giọng'})).toBeVisible();await expect(page.getByLabel('Tên giọng')).toHaveValue('AN222');await expect(page.getByText('AN222.m4a')).toBeVisible();expect(await calls(page,'import_asset')).toEqual([{path:'C:\\AN222.m4a'}]);
});
const drop=(page:Page,...paths:string[])=>page.evaluate(paths=>(window as any).__listeners['tauri://drag-drop']({event:'tauri://drag-drop',id:1,payload:{type:'drop',paths,position:{x:1,y:1}}}),paths);
test('of several files the one that cannot be taken is named, and the others are in',async({page})=>{
 await voices(page);await drop(page,'C:\\hỏng.m4a','C:\\AN222.m4a');await expect(page.getByLabel('Tên giọng')).toHaveValue('AN222');await expect(page.getByRole('alert')).toContainText('tệp đang mở trong chương trình khác');
});
test('recordings with long names without a space stay inside the page',async({page})=>{
 const inside=()=>page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth);
 await voices(page);await drop(page,...['a','b','c'].map(x=>`C:\\${'668ec9bd-949f-42bb-9fa2-'.repeat(5)}${x}.m4a`));await expect(page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem')).toHaveCount(3);
 for(const width of [1280,360]){await page.setViewportSize({width,height:800});expect(await inside(),`${width} px`).toBeLessThanOrEqual(0);}
});
test('a file that arrives while the name is about to be typed leaves the field alone',async({page})=>{
 await voices(page);await page.locator('.voice-new').click();const name=page.getByLabel('Tên giọng');await name.focus();await drop(page,'C:\\AN222.m4a');await expect(page.getByText('AN222.m4a')).toBeVisible();await expect(name).toHaveValue('');
});
test('a voice being made waits while another page is open, without the recordings that were deleted meanwhile',async({page})=>{
 await voices(page);const again=()=>page.locator('.voice-new').click(),name=page.getByLabel('Tên giọng');
 await drop(page,'C:\\mẹ.m4a');await name.fill('Giọng dì');await page.getByRole('checkbox',{name:/^Tôi có quyền/}).check();await button(page,'Tất cả giọng').click();
 await button(page,'Chép lời').click();await button(page,'Giọng').click();await again();await expect(name).toHaveValue('Giọng dì');await expect(page.getByText('mẹ.m4a')).toBeVisible();
 await button(page,'Tất cả giọng').click();await button(page,/^Giọng mẹ/).click();await button(page,'Xóa giọng Giọng mẹ').click();await expect(page.getByRole('main').getByText('Đã xóa giọng Giọng mẹ.')).toBeVisible();
 await again();await expect(name).toHaveValue('Giọng dì');await expect(button(page,'Chọn tệp có sẵn')).toBeVisible();await expect(page.getByRole('checkbox',{name:/^Tôi có quyền/})).not.toBeChecked();
});
test('a file that arrives during a trial silences it, and files for a voice that waits are counted with those it has',async({page})=>{
 await voices(page,{hold:true});await page.getByLabel('Cho giọng này đọc thử câu của bạn').press('Enter');await expect(button(page,'Đang đọc thử… Bỏ')).toBeVisible();
 const list=page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem');await drop(page,...'abcd'.split('').map(x=>`C:\\${x}.m4a`));await expect(list).toHaveCount(4);
 await page.evaluate(()=>(window as any).__speak());await page.waitForTimeout(150);expect(await played(page)).toEqual([]);
 await button(page,'Tất cả giọng').click();await drop(page,...Array.from({length:17},(_,i)=>`C:\\e${i}.m4a`));await expect(list).toHaveCount(20);await expect(page.getByRole('main').getByText('Một giọng nhận nhiều nhất 20 bản thu, phần còn lại được bỏ qua.')).toBeVisible();
});
test('a voice that waits goes back to the form of one recording when the others were deleted',async({page})=>{
 await voices(page);await drop(page,'C:\\mẹ.m4a','C:\\AN222.m4a');await expect(page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem')).toHaveCount(2);await button(page,'Tất cả giọng').click();
 await button(page,/^Giọng mẹ/).click();await button(page,'Xóa giọng Giọng mẹ').click();await expect(page.getByRole('main').getByText('Đã xóa giọng Giọng mẹ.')).toBeVisible();
 await page.locator('.voice-new').click();await expect(page.getByText('AN222.m4a')).toBeVisible();await expect(button(page,'Chọn tệp khác')).toBeVisible();
});
test('a voice put to work leaves an open transcript open',async({page})=>{
 await start(page,{transcript:true});await button(page,'Mở Bài mở').click();await button(page,'Giọng').click();await button(page,/^Minh Đức/).click();await button(page,'Đọc bằng giọng này').click();
 await expect(page.getByRole('textbox',{name:'Nội dung cần đọc'})).toBeFocused();await expect(page.getByRole('region',{name:'Giọng đọc'}).getByRole('button',{name:'Minh Đức'})).toHaveAttribute('aria-pressed','true');
 await button(page,'Chép lời').click();await expect(page.getByText('Một câu đã chép')).toBeVisible();
});
test('a voice is chosen before the first reading, heard at once, and reads what is typed next at the chosen speed',async({page})=>{
 await start(page);const rail=page.getByRole('region',{name:'Giọng đọc'}),pick=rail.getByRole('button');await expect(pick).toHaveCount(7);await expect(rail.getByRole('button',{name:first})).toHaveAttribute('aria-pressed','true');
 await rail.getByRole('button',{name:'Giọng mẹ'}).click();await expect(rail.getByRole('button',{name:'Giọng mẹ'})).toHaveAttribute('aria-pressed','true');await expect.poll(()=>played(page)).toEqual(['C:\\assets\\a9.m4a']);
 await rail.getByRole('combobox',{name:'Tốc độ đọc'}).selectOption('1.2');
 await page.getByRole('textbox',{name:'Nội dung cần đọc'}).fill('Xin chào.\nHẹn gặp lại.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>[a.kind,a.payload.voice_id??a.payload.voice?.id,a.payload.speed])).toContainEqual(['tts','own1',1.2]);
 await page.reload();await expect(rail.getByRole('button',{name:'Giọng mẹ'})).toHaveAttribute('aria-pressed','true');await expect(rail.getByRole('combobox',{name:'Tốc độ đọc'})).toHaveValue('1.2');
});
test('all the voices are one press away on the start page, and one from there joins the few shown',async({page})=>{
 await start(page);await button(page,'Tất cả giọng').click();const dialog=page.getByRole('dialog',{name:'Chọn giọng'});await dialog.getByRole('button',{name:/^Ngọc Trân/}).click();await dialog.getByRole('button',{name:'Xong'}).click();
 const rail=page.getByRole('region',{name:'Giọng đọc'});await expect(rail.getByRole('button',{name:'Ngọc Trân'})).toHaveAttribute('aria-pressed','true');await expect(rail.getByRole('button')).toHaveCount(7);await expect(button(page,'Tất cả giọng')).toBeFocused();
 await button(page,'Tất cả giọng').click();await dialog.getByRole('button',{name:'Thêm giọng của bạn…'}).click();await expect(page.getByRole('heading',{level:1,name:'Tạo giọng'})).toBeFocused();
});
test('from the page a voice goes to the open project or to a new reading',async({page})=>{
 await start(page,{project:true});await button(page,'Giọng').click();await button(page,/^Minh Đức/).click();await expect(button(page,'Đọc bằng giọng này')).toBeVisible();
 await button(page,'Đọc').click();await button(page,'Mở Bài mở').click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();await button(page,'Giọng').click();await button(page,/^Minh Đức/).click();await button(page,'Dùng cho bài đang mở').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();await expect(page.locator('.voice-chip')).toContainText('Minh Đức');
 await button(page,'Giọng').click();await button(page,/^Giọng mẹ/).click();await button(page,'Đọc bài mới').click();await expect(page.getByRole('textbox',{name:'Nội dung cần đọc'})).toBeFocused();await expect(page.getByRole('region',{name:'Giọng đọc'}).getByRole('button',{name:'Giọng mẹ'})).toHaveAttribute('aria-pressed','true');
});
test('a name of 170 letters without a space stays inside its card, the stage and the start page',async({page})=>{
 await voices(page);await button(page,/^Giọng mẹ/).click();await button(page,'Đổi tên giọng Giọng mẹ').click();const field=page.getByLabel('Tên mới của giọng');await field.fill('ệ'.repeat(170));await field.press('Enter');await expect(stage(page).getByRole('heading')).toHaveText('ệ'.repeat(170));
 const wide=()=>page.evaluate(()=>document.documentElement.scrollWidth-innerWidth);for(const width of [1440,760,320]){await page.setViewportSize({width,height:800});expect(await wide()).toBeLessThanOrEqual(0);}
 await button(page,'Đọc').click();await expect(page.getByRole('region',{name:'Giọng đọc'})).toBeVisible();expect(await wide()).toBeLessThanOrEqual(0);
});
for(const [width,height] of [[1440,900],[1024,720],[683,480],[456,320],[320,480]])test(`the page and the making of a voice fit ${width}x${height}`,async({page})=>{
 await page.setViewportSize({width,height});await voices(page);const fits=()=>page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth);expect(await fits()).toBe(true);
 await button(page,/^Giọng mẹ/).click();expect(await fits()).toBe(true);await expect(button(page,'Dừng')).toBeInViewport(); // wherever the list is scrolled to, the voice can be stopped and used
 await button(page,/^Tạo giọng/).click();expect(await fits()).toBe(true);
});
