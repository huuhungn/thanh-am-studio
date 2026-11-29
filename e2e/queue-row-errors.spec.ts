import {test,expect} from '@playwright/test';
// Round 1.0.30 A1 (audit R1): the queue row of a failed job that is not a transcription drops the worker's `CODE: ` prefix when the message after it is Vietnamese.
// Tauri is mocked as in job-errors.spec.ts; the title keeps the raw error.
const mock=()=>{
 const w=window as any,now=new Date().toISOString();w.isTauri=true;
 const job=(id:string,kind:string,error:string)=>({id,kind,project_id:null,payload:{},status:'failed',progress:0,error,result:null,created_at:now,updated_at:now});
 const jobs=[job('j1','tts','INVALID_TEXT: Khoảng nghỉ phải từ 0,05 đến 10 giây.'),job('j2','model_download','DISK_FULL: Không đủ dung lượng: cần khoảng 900 MB trống, còn 100 MB.'),
  job('j3','tts','WORKER_ERROR: RuntimeError: boom')];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string)=>{switch(cmd){
   case 'list_jobs':return jobs;case 'list_projects':case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   default:return null;}}};
};
test('a failed job that is not a transcription shows a Vietnamese worker message without its code, and keeps other errors as they are',async({page})=>{
 await page.addInitScript(mock);await page.goto('/');
 await page.getByRole('navigation',{name:'Điều hướng chính'}).getByRole('button',{name:/^Hàng đợi/}).click();
 const errors=page.locator('.job-error');
 await expect(errors).toHaveText(['Khoảng nghỉ phải từ 0,05 đến 10 giây.','Không đủ dung lượng: cần khoảng 900 MB trống, còn 100 MB.','WORKER_ERROR: RuntimeError: boom']);
 await expect(errors.first()).toHaveAttribute('title','INVALID_TEXT: Khoảng nghỉ phải từ 0,05 đến 10 giây.');
});
