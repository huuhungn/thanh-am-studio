import {test,expect,type Page} from '@playwright/test';
// Round 1.0.30 A1: a notice or saved-file banner that repeats with the same text mounts a fresh status node, so a screen reader reads it again.
// Tauri is mocked as in busy-generate.spec.ts; enqueue_job answers at once and every call is recorded in window.__calls.
const mock=()=>{
 const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const project={id:'p1',name:'Lặp thông báo',updated_at:'2026-11-29T00:00:00Z',revision:1,segments:[{id:'1',text:'Ký tên vào đây.',normalized_text:'Ký tên vào đây.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return JSON.parse(JSON.stringify(project));
   case 'list_voices':case 'list_jobs':return [];case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'vieneu-v3',name:'VieNeu v3 Turbo',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'enqueue_job':return {id:'j'+calls.length,kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:'2026-11-29T00:00:02Z',updated_at:'2026-11-29T00:00:02Z'};
   default:return null;}}};
};
const open=async(page:Page)=>{
 await page.addInitScript(mock);await page.goto('/');
 await page.getByRole('button',{name:'Dự án',exact:true}).click();await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
};
const enqueued=(page:Page)=>page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job').length as number);
const mark=(banner:import('@playwright/test').Locator)=>banner.evaluate(el=>el.setAttribute('data-first','1'));

test('queuing generation twice shows the same notice in a new status element the second time',async({page})=>{
 await open(page);
 const all=page.getByRole('button',{name:'Tạo giọng tất cả',exact:true}),banner=page.locator('.alert.notice',{hasText:'Đã thêm vào hàng đợi. Audio mới được giữ thành take riêng.'});
 await all.click();await expect(banner).toHaveCount(1);await expect.poll(()=>enqueued(page)).toBe(1);await mark(banner);
 await expect(all).toBeEnabled();await all.click();await expect.poll(()=>enqueued(page)).toBe(2);
 await expect(banner).toHaveCount(1);await expect(banner).not.toHaveAttribute('data-first','1');await expect(banner).toHaveAttribute('role','status');
});

test('a file saved twice under the same name shows the saved banner in a new status element the second time',async({page})=>{
 await open(page);
 const saved=()=>page.evaluate(()=>window.dispatchEvent(new CustomEvent('thanh-am-saved',{detail:'C:/Xuất/bản-xuất.wav'}))),banner=page.locator('.alert.notice',{hasText:'Đã lưu bản-xuất.wav'});
 await saved();await expect(banner).toHaveCount(1);await mark(banner);
 await saved();await expect(banner).toHaveCount(1);await expect(banner).not.toHaveAttribute('data-first','1');
});
