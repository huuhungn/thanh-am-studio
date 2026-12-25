import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// In the desktop app the dialog plugin replaces window.confirm with an async one (tauri-plugin-dialog, init-iife.js), copied here: a prompt that is not awaited always says yes. Tauri is mocked.
type Answer='Ok'|'Cancel'|'fails';
const open=async(page:Page,answer:Answer,saveFails=false)=>{
 await page.addInitScript(({answer,saveFails})=>{
  const w=window as any,calls:any[]=[],callbacks:any[]=[],listening=new Map<number,string>();w.isTauri=true;w.__calls=calls;w.__jobs=[];
  w.__fire=(event:string)=>{for(const [id,e] of [...listening])if(e===event)callbacks[id]({event,id,payload:null});};
  w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:(_:string,id:number)=>listening.delete(id)}; // StrictMode listens twice and drops the first
  const project={id:'p1',name:'Hỏi trước',updated_at:'2026-12-01T00:00:00Z',revision:1,segments:[{id:'s1',text:'Câu một.',normalized_text:'Câu một.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null};
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(cb:any)=>callbacks.push(cb)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'plugin:dialog|message':if(answer==='fails')throw 'dialog.message not allowed';return answer;case 'plugin:event|listen':listening.set(args.handler,args.event);return args.handler;
    case 'list_projects':return [project];case 'load_project':return project;case 'save_project':if(saveFails)throw 'Đĩa đầy';return {...args.project,revision:args.project.revision+1};
    case 'list_voices':case 'list_models':return [];case 'list_jobs':return JSON.parse(JSON.stringify(w.__jobs));case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};default:return null;}}};
  w.confirm=async(message:string)=>'Ok'===await w.__TAURI_INTERNALS__.invoke('plugin:dialog|message',{message:message.toString(),buttons:'OkCancel'});
 },{answer,saveFails});
 await page.goto('/');await page.getByRole('button',{name:'Dự án',exact:true}).click();
};
const count=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).length,cmd);
const job=(page:Page,status:string)=>page.evaluate(s=>{const now=new Date().toISOString();(window as any).__jobs=[{id:'j1',kind:'tts',project_id:'p1',payload:{segment_id:'s1'},status:s,progress:s==='running'?0.5:1,error:null,result:null,created_at:now,updated_at:now}];},status);
const seen=async(page:Page)=>{const n=await count(page,'list_jobs');await expect.poll(()=>count(page,'list_jobs'),{timeout:15000}).toBeGreaterThan(n+1);}; // the queue poll has brought the job
const answered=async(page:Page,answer:Answer)=>{await expect.poll(()=>count(page,'plugin:dialog|message')).toBe(1);await page.waitForTimeout(200);if(answer==='fails')await expect(page.getByRole('alert')).toContainText('Không mở được hộp hỏi xác nhận');};
for(const answer of ['Cancel','Ok','fails'] as const){
 test(`deleting a project waits for the answer: ${answer}`,async({page})=>{
  await open(page,answer);await page.getByRole('button',{name:'Xóa dự án Hỏi trước'}).click();
  await answered(page,answer);
  expect(await count(page,'delete_project')).toBe(answer==='Ok'?1:0);
 });
 test(`closing with edits that cannot be saved waits for the answer: ${answer}`,async({page})=>{
  await open(page,answer,true);await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
  await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Câu một, đã sửa.');await expect(page.getByRole('alert')).toContainText('Đĩa đầy');
  await page.evaluate(()=>(window as any).__fire('tauri://close-requested'));
  await answered(page,answer);
  expect(await count(page,'plugin:window|destroy')).toBe(answer==='Ok'?1:0);
 });
 test(`closing while a job runs waits for the answer: ${answer}`,async({page})=>{
  await open(page,answer);await job(page,'running');await seen(page);
  await page.evaluate(()=>(window as any).__fire('tauri://close-requested'));await answered(page,answer);
  expect(await count(page,'plugin:window|destroy')).toBe(answer==='Ok'?1:0);
 });
 test(`a reload over edits that are not saved waits for the answer: ${answer}`,async({page})=>{
  await open(page,answer,true);await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
  const box=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await box.fill('Câu một, đã sửa.');await job(page,'succeeded'); // edited first: a project without edits reloads by itself
  await expect(page.getByRole('alert')).toContainText('Đĩa đầy');const reload=page.getByRole('button',{name:'Tải lại để nhận take mới',exact:true});await reload.click();await answered(page,answer);
  await expect(box).toHaveValue(answer==='Ok'?'Câu một.':'Câu một, đã sửa.');
 });
}
test('two close requests ask once',async({page})=>{
 await open(page,'Cancel');await job(page,'running');await seen(page);
 await page.evaluate(()=>{(window as any).__fire('tauri://close-requested');(window as any).__fire('tauri://close-requested');});await answered(page,'Cancel');
 expect(await count(page,'plugin:window|destroy')).toBe(0);
});
