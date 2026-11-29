import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// Round 1.0.31 lane A: "Thành kịch bản" focuses the first added segment, the status bar toggles the queue drawer, playback keys and take picks keep an alert, a search does not follow
// the reader into another project, and an export retried from the queue still gets saved. Tauri is mocked as in export-in-place.spec.ts: every command is answered and recorded in
// window.__calls; a job changes only when a test calls window.__finish() or window.__fail(); retry_job puts a job back to queued under the same id, as the store does.
type O={segs?:number;rows?:{speaker?:number;text:string}[];failedOld?:boolean};
// 5 s of a quiet 440 Hz tone, served for every take.
const tone=()=>{const rate=48000,n=rate*5,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);for(let i=0;i<n;i++)b.writeInt16LE(Math.round(Math.sin(2*Math.PI*440*i/rate)*2000),44+i*2);return b;};
const mock=(o:O)=>{
 const w=window as any,now='2026-11-27T00:00:00Z',calls:any[]=[];w.isTauri=true;w.__calls=calls;let tick=0;const stamp=()=>`2026-11-27T00:00:${String(++tick).padStart(2,'0')}Z`;
 const take=(id:string)=>({id,asset_id:'a'+id,path:'/tone.wav',duration_ms:5000,sample_rate:48000,created_at:now});
 const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+i+'a'),take('t'+i+'b')],selected_take_id:'t'+i+'a',trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 const project={id:'p1',name:'Trạng thái studio',updated_at:now,revision:1,segments:Array.from({length:o.segs??1},(_,i)=>seg(i+1)),transcript:(o.rows??[]).map((r,i)=>({id:'r'+i,start_ms:i*2000,end_ms:i*2000+1500,text:r.text,...(r.speaker===undefined?{}:{speaker:r.speaker})})),dictionary:{},source_asset_id:null};
 const job=(id:string,status:string,payload:object)=>({id,kind:'render',project_id:'p1',payload,status,progress:status==='succeeded'?1:0,error:status==='failed'?'WORKER_ERROR: disk full':null,result:status==='succeeded'?{asset_id:'r'+id}:null,created_at:now,updated_at:now});
 const jobs:any[]=o.failedOld?[job('old','failed',{format:'wav',name:'Bản cũ'})]:[];
 w.__finish=()=>{for(const j of jobs){j.status='succeeded';j.progress=1;j.result={asset_id:'r'+j.id};j.error=null;j.updated_at=stamp();}};
 w.__fail=()=>{for(const j of jobs){j.status='failed';j.error='WORKER_ERROR: disk full';j.updated_at=stamp();}};
 w.__busy=()=>{jobs.push(job('later','running',{}));}; // another job appears, so the app takes in a new job list
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:JSON.parse(JSON.stringify(args??{}))});switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:1}];case 'load_project':return JSON.parse(JSON.stringify(project));
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'list_jobs':return JSON.parse(JSON.stringify([...jobs].reverse())); // a copy, as IPC gives: the app skips a poll that equals the last one
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'enqueue_job':{const j=job('j'+(jobs.length+1),'queued',args.payload);jobs.push(j);return j;}
   case 'retry_job':{const j=jobs.find(x=>x.id===args.id);j.status='queued';j.progress=0;j.error=null;j.result=null;j.updated_at=stamp();return JSON.parse(JSON.stringify(j));}
   case 'plugin:dialog|save':return 'C:\\Xuất\\bản-xuất.wav';
   case 'export_asset':return null;
   default:return null;}}};
};
const open=async(page:Page,o:O={})=>{
 await page.route('**/tone.wav',r=>r.fulfill({body:tone(),contentType:'audio/wav'}));
 await page.addInitScript(mock,o);await page.goto('/');await page.getByRole('button',{name:'Dự án',exact:true}).click();await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
};
const calls=(page:Page)=>page.evaluate(()=>(window as any).__calls as {cmd:string;args:any}[]);
const of=async(page:Page,cmd:string)=>(await calls(page)).filter(c=>c.cmd===cmd).map(c=>c.args);
const act=(page:Page,fn:'__finish'|'__fail'|'__busy')=>page.evaluate(f=>(window as any)[f](),fn);
const exportAudio=(page:Page)=>page.getByRole('button',{name:'Xuất audio'});
const alert=(page:Page)=>page.getByRole('alert').filter({hasText:'Xuất audio không thành công'});
const nav=(page:Page)=>page.getByRole('navigation',{name:'Điều hướng chính'});
const queueNav=(page:Page)=>nav(page).getByRole('button',{name:/^Hàng đợi/});
const bar=(page:Page)=>page.locator('.status-bar');
const drawer=(page:Page)=>page.getByRole('complementary',{name:'Hàng đợi'});

// Item 1: on a project that already has segments, the first added one takes focus and selection, not the old segment 1.
test('"Thành kịch bản" on a project with 2 segments focuses and selects the first added segment, 3',async({page})=>{
 await open(page,{segs:2,rows:[{speaker:0,text:'Một'},{speaker:1,text:'Hai'}]});await page.getByRole('button',{name:'Chép lời'}).click();
 await page.getByRole('button',{name:'Thành kịch bản'}).focus();await page.keyboard.press('Enter');
 await expect(page.locator('.alert.notice').filter({hasText:'Đã thêm 2 đoạn vào kịch bản'})).toBeVisible();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 3'})).toBeFocused();
 await expect(page.locator('article.segment.selected')).toHaveCount(1);await expect(page.locator('article.segment.selected').getByRole('textbox',{name:'Nội dung đoạn 3'})).toBeVisible();
});

// Item 2: the status bar announces aria-expanded, so a second click closes the drawer and keeps focus on the bar.
for(const width of [1440,1024])
 test(`at ${width} px the status bar toggles the queue drawer and keeps focus when it closes it`,async({page})=>{
  await page.setViewportSize({width,height:900});await open(page);
  await expect(drawer(page)).toBeHidden();await expect(bar(page)).toHaveAttribute('aria-expanded','false');
  await bar(page).click();await expect(drawer(page)).toBeVisible();await expect(bar(page)).toHaveAttribute('aria-expanded','true');
  await bar(page).click();await expect(drawer(page)).toBeHidden();await expect(bar(page)).toHaveAttribute('aria-expanded','false');await expect(bar(page)).toBeFocused();
 });

// Item 3: starting, stopping or switching audio does not dismiss an alert; any other action still does.
test('Space, the 1-9 keys and the take picks keep an export alert, and "Thêm đoạn" still clears it',async({page})=>{
 await open(page);await exportAudio(page).click();
 await expect.poll(async()=>(await of(page,'enqueue_job')).length).toBe(1);await act(page,'__fail');
 await expect(alert(page)).toBeVisible({timeout:15000});
 const play=page.locator('.play-button');
 await page.getByRole('heading',{level:1}).click();
 await page.keyboard.press('1');await expect(play).toHaveAccessibleName('Dừng nghe thử');await expect(alert(page),'key 1 starts a take').toBeVisible();
 await page.keyboard.press('Space');await expect(play).toHaveAccessibleName('Nghe thử đoạn');await expect(alert(page),'Space stops it').toBeVisible();
 await page.locator('.take-pick').nth(1).click();await expect(play).toHaveAccessibleName('Dừng nghe thử');await expect(alert(page),'a take pick switches it').toBeVisible();
 await page.getByRole('button',{name:'Thêm đoạn',exact:true}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toBeVisible();await expect(alert(page),'another action clears it').toHaveCount(0);
});

// Item 5: the path chosen for "Xuất audio" outlives a failed render, so the retried render is saved there.
test('a retried export that fails again shows its alert again',async({page})=>{
 await open(page);await exportAudio(page).click();
 await expect.poll(async()=>(await of(page,'enqueue_job')).length).toBe(1);await act(page,'__fail');
 await expect(alert(page)).toBeVisible({timeout:15000});
 await queueNav(page).click();await page.getByRole('button',{name:'Thử lại'}).click();await expect(alert(page)).toHaveCount(0);
 await act(page,'__fail');await expect(alert(page),'the second failure is a new alert').toBeVisible({timeout:15000});
});

test('an export retried from the queue is saved to the path chosen the first time, and the failure alert is shown once',async({page})=>{
 await open(page);await exportAudio(page).click();
 await expect.poll(async()=>(await of(page,'enqueue_job')).length).toBe(1);await act(page,'__fail');
 await expect(alert(page)).toBeVisible({timeout:15000});
 await alert(page).getByRole('button',{name:'Đóng lỗi'}).click();await expect(alert(page)).toHaveCount(0);
 await act(page,'__busy');await page.waitForTimeout(6000); // more than two polls, the last ones with a new job list
 await expect(alert(page),'not shown again by a later poll').toHaveCount(0);
 await queueNav(page).click();await page.getByRole('button',{name:'Thử lại'}).click();
 await expect.poll(async()=>(await of(page,'retry_job')).length).toBe(1);await act(page,'__finish');
 await expect.poll(async()=>await of(page,'export_asset'),{timeout:15000}).toEqual([{assetId:'rj1',path:'C:\\Xuất\\bản-xuất.wav'}]);
 await expect(page.getByRole('status').filter({hasText:'Đã lưu bản-xuất.wav'})).toBeVisible();
});

test('a failed export from before this session, retried from the queue, says where to save it when it succeeds',async({page})=>{
 await open(page,{failedOld:true});await page.waitForTimeout(3000);expect(await of(page,'export_asset')).toEqual([]);
 await queueNav(page).click();await page.getByRole('button',{name:'Thử lại'}).click();
 await expect.poll(async()=>(await of(page,'retry_job')).length).toBe(1);await act(page,'__finish');
 await expect(page.getByRole('status').filter({hasText:'Đã xuất xong. Dùng “Lưu audio” trong Hàng đợi để lưu tệp.'})).toBeVisible({timeout:15000});
 expect(await of(page,'export_asset')).toEqual([]);expect(await of(page,'plugin:dialog|save')).toEqual([]);
});

// Item 4: the search belongs to the project it was typed in. The preview store (no Tauri) is seeded with two projects.
test('opening another project clears the search, the replacement text, the hit count and the suspicious-rows filter',async({page})=>{
 const KEY='thanh-am-preview-projects-v1',row=(i:number,text:string)=>({id:'r'+i,start_ms:i*2000,end_ms:i*2000+1000,text});
 const proj=(id:string,name:string,at:string)=>({id,name,updated_at:at,revision:1,segments:[],transcript:[row(0,'Mua cá thu tươi.'),row(1,'Cảm ơn các bạn đã xem.'),row(2,'Cảm ơn các bạn đã xem.')],dictionary:{},source_asset_id:null});
 await page.goto('/');await page.evaluate(([k,p])=>localStorage.setItem(k,JSON.stringify(p)),[KEY,[proj('a','Dự án A','2026-11-22T10:00:00Z'),proj('b','Dự án B','2026-11-21T10:00:00Z')]] as const);await page.reload();
 const card=(name:string)=>page.locator('article.project-card').filter({hasText:name}),search=page.getByLabel('Tìm trong bản chép lời'),toggle=page.getByRole('button',{name:/dòng đáng ngờ/});
 await page.getByRole('button',{name:'Dự án',exact:true}).click();await card('Dự án A').getByRole('button',{name:'Mở dự án',exact:true}).click();await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await search.fill('thu');await expect(page.locator('.search-count')).toHaveText('1/1 kết quả');await page.getByLabel('Thay bằng').fill('tôm');await toggle.click();await expect(toggle).toHaveAttribute('aria-pressed','true');
 await page.getByRole('button',{name:'Dự án',exact:true}).click();await card('Dự án B').getByRole('button',{name:'Mở dự án',exact:true}).click();await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await expect(page.locator('.transcript-row')).toHaveCount(3);
 await expect(search).toHaveValue('');await expect(page.getByLabel('Thay bằng')).toHaveCount(0);await expect(page.locator('.search-count')).toHaveText('');await expect(page.getByText(/\d kết quả/)).toHaveCount(0);
 await expect(toggle).toHaveAttribute('aria-pressed','false');
});
