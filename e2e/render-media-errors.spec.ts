import {test,expect,type Page} from '@playwright/test';
// Round 1.0.30 A1: a render job that fails on an unreadable audio file (INVALID_MEDIA from probing a take or the separated background track, NO_AUDIO) shows
// a message about the project's audio, not the transcription sentence for INVALID_MEDIA. Tauri is mocked as in export-in-place.spec.ts: the render job stays
// queued until a test calls window.__fail(error).
const mock=()=>{
 const w=window as any,now='2026-11-29T00:00:00Z';w.isTauri=true;w.__enq=0;
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:now});
 const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+i)],selected_take_id:'t'+i,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 const project={id:'p1',name:'Lỗi xuất',updated_at:now,revision:1,segments:[seg(1),seg(2)],transcript:[],dictionary:{},source_asset_id:null};
 const job=(id:string,kind:string,status:string,error:string|null)=>({id,kind,project_id:'p1',payload:{format:'wav'},status,progress:0,error,result:null,created_at:now,updated_at:now});
 const jobs:any[]=[job('stt1','stt','failed','INVALID_MEDIA: The file has no decodable audio.')];
 w.__fail=(error:string)=>{for(const j of jobs)if(j.kind==='render'){j.status='failed';j.error=error;}};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:1}];case 'load_project':return project;
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'list_jobs':return JSON.parse(JSON.stringify([...jobs].reverse()));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'enqueue_job':{w.__enq++;const j=job('r1','render','queued',null);jobs.push(j);return j;}
   case 'plugin:dialog|save':return 'C:/Xuất/bản-xuất.wav';
   default:return null;}}};
};
const MEDIA='Không đọc được một tệp audio của dự án (take hoặc nhạc nền đã tách) nên chưa xuất được. Hãy tạo lại take bị lỗi hoặc tách lại nhạc nền rồi xuất lại.';
const STT='Không đọc được âm thanh trong tệp này: tệp bị hỏng, không có âm thanh hoặc ghép từ các phần khác tần số lấy mẫu hay số kênh. Nếu tệp vẫn nghe được trong trình phát, hãy chuyển sang WAV rồi thử lại.';
// Exports, then lets the render fail with `error`.
const failRender=async(page:Page,error:string)=>{
 await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Dự án',exact:true}).click();await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toBeVisible();
 await page.getByRole('button',{name:'Xuất audio'}).click();
 await expect.poll(()=>page.evaluate(()=>(window as any).__enq as number)).toBe(1);await expect(page.getByRole('button',{name:'Xuất audio'})).toBeEnabled();
 await page.evaluate(e=>(window as any).__fail(e),error);
};
const queue=(page:Page)=>page.getByRole('navigation',{name:'Điều hướng chính'}).getByRole('button',{name:/^Hàng đợi/}).click();

for(const error of ['INVALID_MEDIA: Audio duration is unavailable.','NO_AUDIO: The file has no audio stream.'])
 test(`a render that failed with ${error.split(':')[0]} says which audio could not be read, in the alert and in the queue row`,async({page})=>{
  await failRender(page,error);
  const alert=page.getByRole('alert');
  await expect(alert.locator('p')).toHaveText(`Xuất audio không thành công: ${MEDIA}`,{timeout:10000});
  await expect(alert).not.toContainText('INVALID_MEDIA');await expect(alert).not.toContainText('NO_AUDIO');await expect(alert).not.toContainText('ghép từ các phần khác tần số');
  await queue(page);
  const row=page.locator('.job-row',{hasText:'Xuất audio'}).locator('.job-error');
  await expect(row).toHaveText(MEDIA);await expect(row).toHaveAttribute('title',error);
  await expect(row).not.toContainText('INVALID_MEDIA');await expect(row).not.toContainText('NO_AUDIO');
 });

test('other render errors keep their text, and a failed transcription with INVALID_MEDIA keeps the decode sentence',async({page})=>{
 await failRender(page,'WORKER_ERROR: disk full');
 await expect(page.getByRole('alert').locator('p')).toHaveText('Xuất audio không thành công: WORKER_ERROR: disk full',{timeout:10000});
 await queue(page);
 await expect(page.locator('.job-row',{hasText:'Xuất audio'}).locator('.job-error')).toHaveText('WORKER_ERROR: disk full');
 await expect(page.locator('.job-row',{hasText:'Chép lời'}).locator('.job-error')).toHaveText(STT);
});
