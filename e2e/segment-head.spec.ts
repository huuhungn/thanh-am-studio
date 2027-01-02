import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
// A segment's row keeps its height while a job waits or runs (the job's words take the place of the segment number), and what is under its text, the toolbar and the
// take-check chip, is reached by Tab where it is seen. Tauri is mocked; the script is the 12-segment fixture, whose segment 2 has a checked take and segment 3 has no take.
// The app polls jobs every 2.5 s.
const FIXTURE:string=readFileSync('e2e/fixtures/script-12.json','utf8');
const mock=(project:string):void=>{
 const w=window as any;w.isTauri=true;w.__jobs=[];
 const p:any=JSON.parse(project);
 const ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));
 w.__TAURI_INTERNALS__={convertFileSrc:(x:string)=>x,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:p.id,name:p.name,updated_at:p.updated_at,revision:p.revision}];case 'load_project':return ipc(p);
   case 'list_voices':return [];case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'list_jobs':return ipc(w.__jobs);case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   default:return null;}}};
};
// Opens the fixture and selects segment 2 (segment 1 is selected by default).
const open=async(page:Page,width:number,height:number)=>{
 await page.setViewportSize({width,height});await page.addInitScript(mock,FIXTURE);await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await page.getByRole('textbox',{name:'Nội dung đoạn 2',exact:true}).click();await expect(page.locator('.segment').nth(1)).toHaveClass(/selected/);
};
const ring=(page:Page,n:number)=>page.locator('.segment').nth(n-1).locator('.job-ring');
const rowHeight=(page:Page,n:number)=>page.locator('.segment').nth(n-1).evaluate(e=>e.getBoundingClientRect().height);
// The jobs the next poll returns, one per segment, all in the same state.
const jobs=(page:Page,segments:string[],status:string,progress=0)=>page.evaluate(([s,st,pr])=>{(window as any).__jobs=(s as string[]).map(id=>({id:'j'+id,kind:'tts',project_id:'p1',payload:{segment_id:id,text:'x'},status:st,progress:pr,error:null,result:null,created_at:'2026-11-22T00:00:00Z',updated_at:'2026-11-22T00:00:00Z'}));},[segments,status,progress] as const);

for(const [width,height] of [[800,720],[921,720],[1024,720],[1152,720],[1280,720],[1366,768],[1440,960]])test(`at ${width}x${height} a waiting or running job leaves the rows of segments 2 and 3 as tall as they were, and nothing scrolls sideways`,async({page})=>{
 await open(page,width,height);const segments=[2,3];
 const idle=new Map<number,number>();for(const n of segments)idle.set(n,await rowHeight(page,n));
 for(const [status,progress,label] of [['queued',0,'Đang chờ'],['running',0.42,'Đang tạo 36 %']] as const){
  await jobs(page,segments.map(n=>'s'+n),status,progress);
  for(const n of segments){await expect(ring(page,n)).toHaveText(label);expect(Math.abs(await rowHeight(page,n)-idle.get(n)!),`segment ${n} with "${label}", idle ${idle.get(n)} px`).toBeLessThanOrEqual(1);}
 }
 expect(await page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
});

for(const [status,label,todo] of [['failed','Lỗi','Xem lý do trong Hàng đợi'],['cancelled','Đã hủy','Thử lại trong Hàng đợi'],['interrupted','Gián đoạn','Thử lại trong Hàng đợi']] as const)test(`a ${status} job says so in one short uncut line, with what to do about it in its title, and the row keeps its height`,async({page})=>{
 await open(page,1280,960);const idle=await rowHeight(page,2);
 await jobs(page,['s2'],status);
 await expect(ring(page,2)).toHaveText(label);await expect(ring(page,2)).toHaveAttribute('title',todo);
 expect(Math.abs(await rowHeight(page,2)-idle),`idle ${idle} px`).toBeLessThanOrEqual(1);
 const m=await ring(page,2).evaluate(e=>({cut:e.scrollWidth-e.clientWidth,h:e.getBoundingClientRect().height,line:parseFloat(getComputedStyle(e).lineHeight)}));
 expect(m.cut,'not cut').toBeLessThanOrEqual(0);expect(m.h,'on one line').toBeLessThan(2*m.line);
});

// Beside the panel the toolbar is under the text at 1024 px and to its right at 1920 px.
for(const [width,height] of [[1024,720],[1920,1080]])test(`at ${width}x${height}, Tab walks the row of segment 2 in reading order: down a line or right along it`,async({page})=>{
 await open(page,width,height);await page.getByRole('textbox',{name:'Nhân vật đoạn 2',exact:true}).focus();
 const stops:{name:string;top:number;bottom:number;left:number}[]=[];
 for(let i=0;i<12;i++){
  await page.keyboard.press('Tab');
  const s=await page.evaluate(()=>{const a=document.activeElement as HTMLElement;if(a.closest('.segment')!==document.querySelectorAll('.segment')[1])return null;const r=a.getBoundingClientRect();return {name:a.getAttribute('aria-label')??a.textContent??'',top:r.top,bottom:r.bottom,left:r.left};});
  if(!s)break;stops.push(s);
 }
 expect(stops.map(s=>s.name)).toEqual(['Nội dung đoạn 2','Tạo bản đọc mới','Khớp với bài']);
 for(let i=1;i<stops.length;i++){
  const a=stops[i-1],b=stops[i],sameLine=b.top<a.bottom&&a.top<b.bottom;
  if(sameLine)expect(b.left,`${b.name} is right of ${a.name}`).toBeGreaterThan(a.left);else expect(b.top,`${b.name} is on a line below ${a.name}`).toBeGreaterThanOrEqual(a.bottom-1);
 }
});
