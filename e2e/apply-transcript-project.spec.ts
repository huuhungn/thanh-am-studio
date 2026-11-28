import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// Round 1.0.29 A2: "Áp dụng transcript" on a finished transcription of another project opens that project and fills its transcript, leaving the open one as it was.
// A job whose project is gone says so and changes nothing. Tauri is mocked; every command is recorded in window.__calls and the stored projects are read back through window.__db.
const mock=()=>{
 const w=window as any,calls:any[]=[],now='2026-11-29T00:00:00Z';w.isTauri=true;w.__calls=calls;
 const mk=(id:string,name:string,rows:string[])=>({id,name,updated_at:now,revision:1,segments:[],transcript:rows.map((text,i)=>({id:id+'r'+i,start_ms:i*1000,end_ms:i*1000+900,text})),dictionary:{},source_asset_id:null});
 const db:Record<string,any>={pA:mk('pA','Dự án A',[]),pB:mk('pB','Dự án B',['Dòng của B'])};w.__db=db;
 const job=(id:string,project_id:string,name:string,rows:string[])=>({id,kind:'stt',project_id,payload:{asset_id:'A'+id,name,model_id:'whisper-small'},status:'succeeded',progress:1,error:null,result:{segments:rows.map((text,i)=>({start:i,end:i+1,text}))},created_at:now,updated_at:now});
 const jobs=[job('j1','pA','cuoc-hop-a',['Dòng một','Dòng hai']),job('j2','pGone','da-xoa',['Không áp dụng được'])];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:JSON.parse(JSON.stringify(args??{}))});switch(cmd){
   case 'list_projects':return Object.values(db).map((p:any)=>({id:p.id,name:p.name,updated_at:p.updated_at,revision:p.revision}));
   case 'load_project':if(!db[args.id])throw 'PROJECT_NOT_FOUND';return JSON.parse(JSON.stringify(db[args.id]));
   case 'save_project':db[args.project.id]={...args.project,revision:args.project.revision+1};return JSON.parse(JSON.stringify(db[args.project.id]));
   case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'get_asset':return {id:args.id,path:args.id+'.wav',name:args.id+'.wav',duration_ms:5000,sample_rate:16000};
   case 'list_jobs':return JSON.parse(JSON.stringify([...jobs].reverse()));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   default:return null;}}};
};
const open=async(page:Page)=>{
 await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Dự án',exact:true}).click();
 await page.locator('.project-card',{hasText:'Dự án B'}).getByRole('button',{name:'Mở dự án',exact:true}).click();
 await expect.poll(()=>loads(page)).toContain('pB');
 await page.getByRole('navigation',{name:'Điều hướng chính'}).getByRole('button',{name:/^Hàng đợi/}).click();
};
const apply=(page:Page,name:string)=>page.locator('.job-row',{hasText:name}).getByRole('button',{name:'Áp dụng transcript'}).click();
const stored=(page:Page,id:string)=>page.evaluate(x=>((window as any).__db[x].transcript as {text:string}[]).map(t=>t.text),id);
const loads=(page:Page)=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='load_project').map((c:any)=>c.args.id as string));

test('"Áp dụng transcript" on a job of another project opens that project and fills its transcript, leaving the open one alone',async({page})=>{
 await open(page);
 await apply(page,'cuoc-hop-a');
 await expect.poll(()=>loads(page)).toContain('pA');
 await expect(page.locator('main h1')).toContainText('Chép lời');
 const rows=page.getByLabel(/^Lời nói tại/);
 await expect(rows).toHaveCount(2);await expect(rows.nth(0)).toHaveValue('Dòng một');await expect(rows.nth(1)).toHaveValue('Dòng hai');
 await expect.poll(()=>stored(page,'pA')).toEqual(['Dòng một','Dòng hai']);
 expect(await stored(page,'pB')).toEqual(['Dòng của B']);
});

test('applying a job of another project does not carry the open project\'s undo history into it',async({page})=>{
 await open(page);
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await page.getByLabel(/^Lời nói tại/).fill('Dòng của B đã sửa');
 const undo=page.getByRole('button',{name:'Hoàn tác (Ctrl+Z)'});await expect(undo).toBeEnabled();
 await apply(page,'cuoc-hop-a');
 await expect(page.getByLabel(/^Lời nói tại/)).toHaveCount(2);
 await expect.poll(()=>stored(page,'pB')).toEqual(['Dòng của B đã sửa']); // the unsaved edit was saved to its own project before the switch
 await page.keyboard.press('Control+z');
 await expect(page.getByLabel(/^Lời nói tại/)).toHaveCount(0); // undo only takes back the apply in A: nothing of B's history is left to restore
 expect(await stored(page,'pB')).toEqual(['Dòng của B đã sửa']);
});

test('a job whose project was deleted says so and changes nothing',async({page})=>{
 await open(page);
 await apply(page,'da-xoa');
 await expect(page.getByRole('alert').filter({hasText:'Dự án của bản chép lời này đã bị xóa nên không áp dụng được.'})).toBeVisible();
 expect(await loads(page)).not.toContain('pGone');
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const rows=page.getByLabel(/^Lời nói tại/);await expect(rows).toHaveCount(1);await expect(rows.first()).toHaveValue('Dòng của B');
 expect(await stored(page,'pB')).toEqual(['Dòng của B']);
});
