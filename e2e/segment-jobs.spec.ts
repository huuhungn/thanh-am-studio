import {test,expect,type Page} from '@playwright/test';
// A segment row shows what its newest tts job is doing: a few Vietnamese words in the place of its number, beside its voice's figure. A finished job is announced once.
// Tauri is mocked; the test moves jobs on through window hooks, and the app polls every 2.5 s.
type J={segment:string;status:string;progress?:number;created?:string};
const mock=(o:{jobs:J[];takes?:Record<string,number>})=>{
 const w=window as any;w.isTauri=true;w.__announced=[];
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:2000,sample_rate:24000,created_at:'2026-11-22T00:00:00Z'});
 const segment=(i:number)=>{const n=o.takes?.['s'+i]??0,takes=Array.from({length:n},(_,k)=>take(`t${i}-${k}`));return {id:'s'+i,text:`Câu số ${i}.`,normalized_text:`Câu số ${i}.`,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes,selected_take_id:takes[0]?.id??null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0};};
 const project:any={id:'p1',name:'Tiến trình',updated_at:'2026-11-22T00:00:00Z',revision:1,transcript:[],dictionary:{},source_asset_id:null,segments:[1,2,3,4,5,6,7].map(segment)};
 const mk=(j:J,i:number)=>({id:'j'+i,kind:'tts',project_id:'p1',payload:{segment_id:j.segment,text:`Câu số ${j.segment.slice(1)}.`,voice_id:null,speed:1},status:j.status,progress:j.progress??0,error:null,result:j.status==='succeeded'?{asset_id:'r'+i}:null,created_at:j.created??'2026-11-22T00:00:0'+(i%10)+'Z',updated_at:'2026-11-22T00:00:00Z'}),jobs:any[]=o.jobs.map(mk);
 const voices:any[]=[];w.__addVoice=()=>voices.push({id:'v1',name:'Giọng mới',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'v1'});
 w.__addJob=(j:J)=>jobs.push(mk(j,jobs.length));
 w.__setJob=(id:string,patch:object)=>Object.assign(jobs.find(j=>j.id===id),patch);
 // A finished job: succeeded, with the take it made.
 w.__finish=(id:string)=>{const j=jobs.find(x=>x.id===id),s=project.segments.find((x:any)=>x.id===j.payload.segment_id),t=take(`n${s.takes.length}-${s.id}`);Object.assign(j,{status:'succeeded',progress:1,result:{asset_id:t.asset_id}});s.takes.push(t);s.selected_take_id??=t.id;};
 new MutationObserver(l=>{for(const m of l)for(const n of m.addedNodes)if(n instanceof HTMLElement&&n.parentElement?.matches('.sr-only[aria-live=polite]')&&n.textContent?.startsWith('Đã tạo xong'))w.__announced.push(n.textContent!.trim());}).observe(document,{childList:true,subtree:true});
 const ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return ipc(project);
   case 'list_voices':return ipc(voices);
   case 'enqueue_job':if(w.__hold)await new Promise(r=>{w.__release=r;});return null;case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'list_jobs':return ipc(jobs);case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   default:return null;}}};
};
const open=async(page:Page,jobs:J[],width=1440,takes:Record<string,number>={})=>{
 await page.setViewportSize({width,height:900});await page.addInitScript(mock,{jobs,takes});await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 7'})).toBeVisible();
};
const ring=(page:Page,n:number)=>page.locator('.segment').nth(n-1).locator('.job-ring');
const region=(page:Page)=>page.locator('.sr-only[aria-live=polite]');
const addJob=(page:Page,j:object)=>page.evaluate(x=>(window as any).__addJob(x),j);
const announced=(page:Page)=>page.evaluate(()=>(window as any).__announced as string[]);
const set=(page:Page,id:string,patch:object)=>page.evaluate(([i,p])=>(window as any).__setJob(i,p),[id,patch] as [string,object]);
const finish=(page:Page,id:string)=>page.evaluate(i=>(window as any).__finish(i),id);
const ALL:J[]=[{segment:'s1',status:'queued'},{segment:'s2',status:'running',progress:0},{segment:'s3',status:'running',progress:0.424},{segment:'s4',status:'failed'},{segment:'s5',status:'cancelled'},{segment:'s6',status:'interrupted'}];

test('each state reads in the row of its own segment only, in words of its own, so colour is not the only signal',async({page})=>{
 await open(page,ALL);
 const texts=['Đang chờ','Chờ tới lượt','Đang tạo 36 %','Lỗi','Đã hủy','Gián đoạn'];expect(new Set(texts).size).toBe(6);
 for(const [i,t] of texts.entries())await expect(ring(page,i+1)).toHaveText(t);
 for(const [n,todo] of [[4,'Xem lý do trong Hàng đợi'],[5,'Thử lại trong Hàng đợi'],[6,'Thử lại trong Hàng đợi']] as const)await expect(ring(page,n)).toHaveAttribute('title',todo);
 await expect(ring(page,7)).toHaveCount(0);await expect(page.locator('.segment .job-ring')).toHaveCount(6);
 await expect(page.locator('.segment').nth(2).locator('.job-ring')).toHaveClass(/running/);await expect(page.locator('.segment').nth(3).locator('.job-ring')).toHaveClass(/failed/);
});

test('a segment whose newest job succeeded shows no ring, and a newer job replaces an older failed one',async({page})=>{
 await open(page,[{segment:'s1',status:'failed',created:'2026-11-22T00:00:01Z'},{segment:'s1',status:'queued',created:'2026-11-22T00:00:05Z'},{segment:'s2',status:'failed',created:'2026-11-22T00:00:01Z'},{segment:'s2',status:'succeeded',created:'2026-11-22T00:00:05Z'}]);
 await expect(ring(page,1)).toHaveText('Đang chờ');await expect(ring(page,2)).toHaveCount(0);
});

test('the ring follows its job live: queued, then running with a percentage, then gone when it succeeds',async({page})=>{
 await open(page,[{segment:'s3',status:'queued'}]);await expect(ring(page,3)).toHaveText('Đang chờ');
 await set(page,'j0',{status:'running',progress:0.5});await expect(ring(page,3)).toHaveText('Đang tạo 44 %',{timeout:8000});
 await finish(page,'j0');await expect(ring(page,3)).toHaveCount(0,{timeout:8000});
});

test('a finished job is announced once, with its segment number, and opening a project announces nothing',async({page})=>{
 await open(page,[{segment:'s3',status:'running',progress:0.4},{segment:'s5',status:'succeeded'}]);
 await page.waitForTimeout(3000);expect(await announced(page)).toEqual([]);
 await finish(page,'j0');await expect(region(page).filter({hasText:'Đã tạo xong đoạn 3'})).toHaveCount(1,{timeout:8000});
 await page.waitForTimeout(7000); // the line clears after 6 s
 await set(page,'j1',{status:'running',progress:0.6}); // a later poll that changes the list must not announce the old job again
 await expect(ring(page,5)).toHaveText('Đang tạo 56 %',{timeout:8000});await page.waitForTimeout(3000);
 expect(await announced(page)).toEqual(['Đã tạo xong đoạn 3']);
});

test('the live region is in the page before its text, polite and atomic, and has no status role',async({page})=>{
 await open(page,[{segment:'s2',status:'queued'},{segment:'s7',status:'succeeded'}]);
 await expect(region(page)).toHaveCount(1);await expect(region(page)).toBeEmpty();await expect(region(page)).toHaveAttribute('aria-atomic','true');await expect(region(page)).not.toHaveAttribute('role','status');await expect(region(page)).toHaveClass(/sr-only/);
 await set(page,'j0',{status:'running',progress:0.2});await page.waitForTimeout(3000);await finish(page,'j0');
 await expect(region(page)).toHaveText('Đã tạo xong đoạn 2',{timeout:8000});await expect(region(page)).toBeEmpty({timeout:8000});expect((await announced(page)).length).toBe(1);
});

test('the same segment finishing twice within 6 s is announced twice, not swallowed as unchanged text',async({page})=>{
 await open(page,[{segment:'s3',status:'running',progress:0.3},{segment:'s7',status:'succeeded'}]);
 await finish(page,'j0');await expect.poll(()=>announced(page),{timeout:8000}).toHaveLength(1);
 await addJob(page,{segment:'s3',status:'running',progress:0.2,created:'2026-11-22T00:00:09Z'});await expect(ring(page,3)).toHaveText('Đang tạo 11 %',{timeout:8000});
 await finish(page,'j2');await expect.poll(()=>announced(page),{timeout:8000}).toHaveLength(2);
 expect(await announced(page)).toEqual(['Đã tạo xong đoạn 3','Đã tạo xong đoạn 3']);
});

test('a take that arrives is counted in its row, and opening a project or coming back to it changes no count',async({page})=>{
 await open(page,[{segment:'s3',status:'running',progress:0.4}],1440,{s1:1,s2:2});
 const said=(n:number)=>page.locator('.segment').nth(n-1).locator('.sr-only').first();
 const counts=async(third:string)=>{for(const [n,t] of [[1,'1 bản đọc'],[2,'2 bản đọc'],[3,third],[4,'Chưa có âm thanh']] as const)await expect(said(n),`segment ${n}`).toHaveText(t,{timeout:10000});};
 await counts('Chưa có âm thanh');
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Đọc',exact:true}).click();await counts('Chưa có âm thanh');
 await finish(page,'j0');await counts('1 bản đọc');
});

for(const width of [1440,800,640])test(`the job's words fit at ${width} px: no sideways scroll, inside the row, on no other control`,async({page})=>{
 await open(page,[{segment:'s6',status:'interrupted'},{segment:'s2',status:'failed'}],width,{s6:1});await expect(ring(page,6)).toHaveText('Gián đoạn');
 for(const n of [2,6]){
  await page.getByRole('textbox',{name:`Nội dung đoạn ${n}`}).click(); // the selected row shows everything it has
  const m=await page.evaluate(i=>{const d=document.documentElement,row=document.querySelectorAll('.segment')[i-1],box=(e:Element)=>e.getBoundingClientRect(),r=box(row.querySelector('.job-ring')!),w=box(row);
   const on=[...row.querySelectorAll('.speaker-input,.segment-voice,textarea,.segment-toolbar')].filter(e=>{const b=box(e);return r.left<b.right-.5&&b.left<r.right-.5&&r.top<b.bottom-.5&&b.top<r.bottom-.5;}).map(e=>e.className||e.tagName);
   return {over:d.scrollWidth-d.clientWidth,on,left:r.left-w.left,right:w.right-r.right,bottom:w.bottom-r.bottom};},n);
  expect(m.over).toBeLessThanOrEqual(0);expect(m.on,`segment ${n}: what the words cover`).toEqual([]);
  expect(m.left).toBeGreaterThanOrEqual(0);expect(m.right).toBeGreaterThanOrEqual(0);expect(m.bottom).toBeGreaterThanOrEqual(-0.5);
 }
});

for(const theme of ['light','dark'])test(`every state's label has AA contrast against the row in ${theme} mode`,async({page})=>{
 await page.emulateMedia({colorScheme:theme as 'light'|'dark'});await open(page,ALL);
 const lum=(c:string)=>{const [r,g,b]=(c.match(/[\d.]+/g)??[]).slice(0,3).map(Number).map(v=>{v/=255;return v<=.03928?v/12.92:((v+.055)/1.055)**2.4;});return .2126*r+.7152*g+.0722*b;};
 const rows=await page.locator('.segment').evaluateAll(l=>l.slice(0,6).map(s=>{const j=getComputedStyle(s.querySelector('.job-ring')!);let bg='',e:Element|null=s;while(e&&(!bg||bg==='rgba(0, 0, 0, 0)')){bg=getComputedStyle(e).backgroundColor;e=e.parentElement;}return {fg:j.color,bg,theme:document.documentElement.dataset.theme};}));
 for(const r of rows){expect(r.theme).toBe(theme);const a=lum(r.fg),b=lum(r.bg),ratio=(Math.max(a,b)+.05)/(Math.min(a,b)+.05);expect(ratio,`${r.fg} on ${r.bg}`).toBeGreaterThanOrEqual(4.5);}
});

test('a segment that is running one job keeps showing it when another is queued, and the first one finishing is still announced',async({page})=>{
 await open(page,[{segment:'s3',status:'running',progress:0.4,created:'2026-11-22T00:00:01Z'},{segment:'s3',status:'queued',created:'2026-11-22T00:00:05Z'},{segment:'s7',status:'succeeded'}]);
 await expect(ring(page,3)).toHaveText('Đang tạo 33 %');
 await finish(page,'j0');await expect.poll(()=>announced(page),{timeout:8000}).toEqual(['Đã tạo xong đoạn 3']);await expect(ring(page,3)).toHaveText('Đang chờ');
});

// The row list is memoized, so these pin what it must be rebuilt for.
test('the generate button of every row is disabled while the app is busy, and enabled again after',async({page})=>{
 await open(page,[]);await page.evaluate(()=>{(window as any).__hold=true;});
 const buttons=page.locator('.segment .segment-toolbar').getByRole('button',{name:'Tạo giọng',exact:true});await expect(buttons.nth(1)).toBeEnabled();
 await buttons.nth(0).click();await expect(buttons.nth(1)).toBeDisabled();await expect(buttons.nth(6)).toBeDisabled();
 await page.evaluate(()=>(window as any).__release());await expect(buttons.nth(1)).toBeEnabled();await expect(buttons.nth(6)).toBeEnabled();
});

test('a voice added while the page is open appears in the voice select of the inspector',async({page})=>{
 await open(page,[]);await page.getByRole('textbox',{name:'Nội dung đoạn 3'}).click();const select=page.getByRole('combobox',{name:'Giọng đoạn 3'}); // the voice select is in the inspector, which shows the selected segment
 await expect(select.locator('option')).toHaveCount(1);
 await page.evaluate(()=>(window as any).__addVoice());
 await expect(select.locator('option')).toHaveCount(2,{timeout:8000});await expect(select).toContainText('Giọng mới');
});
