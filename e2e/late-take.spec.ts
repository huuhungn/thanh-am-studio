import {test,expect,type Page} from '@playwright/test';
// A reading ends while the voice of its passage is being changed: the save brings the take back before the list of jobs, which is asked for
// every 2.5 s, says which voice it was made with. "Make all" must take that passage too. Tauri is mocked; the clock is the test's.
const mock=()=>{
 const w=window as any,copy=(v:any)=>JSON.parse(JSON.stringify(v)),at='2027-01-01T00:00:00Z';w.isTauri=true;w.__polls=0;w.__sent=[];w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const voice=(id:string)=>({id,name:id,kind:'preset',reference_asset_id:null,reference_text:null});
 let project:any={id:'p1',name:'Đổi giọng',updated_at:at,revision:1,segments:[{id:'s1',text:'Câu một.',normalized_text:'Câu một.',voice_id:'Trúc Ly',speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null};
 const job:any={id:'j1',kind:'tts',project_id:'p1',payload:{segment_id:'s1',text:'Câu một.',voice_id:'Trúc Ly',speed:1},status:'running',progress:.5,error:null,result:null,created_at:at,updated_at:at};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [copy(project)];case 'load_project':return copy(project);case 'get_settings':return {dictionary:{}};
   case 'list_voices':return ['Trúc Ly','Hải Đăng'].map(voice);case 'list_jobs':w.__polls++;if(w.__mute)await new Promise(()=>{});return [copy(job)];
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   // The store keeps the take of a job that ended since the page last loaded the project, and selects it.
   case 'save_project':if(job.status==='running'){Object.assign(job,{status:'succeeded',progress:1,result:{asset_id:'a1',duration_ms:1000}});}
    project={...copy(args.project),revision:args.project.revision+1};Object.assign(project.segments[0],{takes:[{id:'t1',asset_id:'a1',path:'/t1.wav',duration_ms:1000,sample_rate:8000,created_at:at}],selected_take_id:'t1'});return copy(project);
   case 'enqueue_job':w.__sent.push(args.payload.voice_id);return {...copy(job),id:'j2',payload:args.payload,status:'queued',result:null};
   default:return null;}}};
};
const open=async(page:Page)=>{
 await page.clock.install();await page.addInitScript(mock);await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
};
test('"make all" takes a passage whose reading ended while its voice was changed',async({page})=>{
 await open(page);const polls=()=>page.evaluate(()=>(window as any).__polls as number),all=page.getByRole('button',{name:'Tạo giọng tất cả',exact:true});
 // stop the clock right after a turn of the job list: the next one is 2.5 s away, the save 0.9 s
 const now=await page.evaluate(()=>Date.now());await page.clock.pauseAt(now+1000);
 for(const n=await polls();await polls()===n;)await page.clock.runFor(100);
 await page.getByRole('combobox',{name:'Giọng đoạn 1'}).selectOption('Hải Đăng');
 await page.clock.runFor(1000);await expect(page.getByText('Đã lưu',{exact:true})).toBeVisible();
 await expect(all).toBeEnabled();await all.click();
 await expect.poll(()=>page.evaluate(()=>(window as any).__sent)).toEqual(['Hải Đăng']);
});
test('a save ends although the list of jobs never answers',async({page})=>{
 await open(page);await page.evaluate(()=>{(window as any).__mute=true;});
 await page.getByRole('combobox',{name:'Giọng đoạn 1'}).selectOption('Hải Đăng');await expect(page.getByText('Đang lưu…',{exact:true})).toBeVisible();
 await page.clock.runFor(2500);await expect(page.getByText('Đã lưu',{exact:true})).toBeVisible();
});
