import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
// "Độ kỹ" in the "Chỉnh" panel: a take is read the careful way unless the user picks the quick one. Tauri is mocked; what a take is asked with is recorded.
const PROJECT=JSON.parse(readFileSync('e2e/fixtures/script-12.json','utf8'));
const mock=(o:{project:string;ear:boolean}):void=>{
 const w=window as any;w.isTauri=true;w.__sent=[];w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const project:any=JSON.parse(o.project),ipc=(v:unknown)=>JSON.parse(JSON.stringify(v)),model=(id:string,engine:string,installed:boolean)=>({id,name:id,engine,kind:'model',installed,revision:'r',license:'',description:''});
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return ipc(project);
   case 'list_voices':case 'list_jobs':return [];
   case 'list_models':return [model('vieneu-v3','tts',true),model('reading-check','tts',o.ear),model('whisper-small','stt',true)];
   case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,message:''};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   case 'enqueue_job':w.__sent.push({kind:args.kind,...ipc(args.payload)});return null;
   default:return null;}}};
};
const open=async(page:Page,ear=true)=>{
 await page.addInitScript(mock,{project:JSON.stringify(PROJECT),ear});await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 12'})).toBeAttached();
};
const choice=(page:Page)=>page.getByRole('combobox',{name:'Độ kỹ'});
const ask=async(page:Page)=>{await page.evaluate(()=>{(window as any).__sent=[];});await page.getByRole('button',{name:'Tạo giọng tất cả'}).click();await expect.poll(()=>page.evaluate(()=>(window as any).__sent.length)).toBeGreaterThan(0);return page.evaluate(()=>(window as any).__sent as {kind:string;careful?:boolean}[]);};

test('takes are read the careful way until the quick one is picked, and the choice is kept',async({page})=>{
 await open(page);await expect(choice(page)).toHaveValue('1');await expect(choice(page)).toHaveAccessibleDescription(/đọc xong mới nghe được/);
 for(const j of await ask(page))expect([j.kind,j.careful]).toEqual(['tts',true]);
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(choice(page)).toHaveAccessibleDescription('Mỗi câu chỉ đọc một lần.');
 await page.reload();await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await expect(choice(page)).toHaveValue('0');
 for(const j of await ask(page))expect('careful' in j,'the quick way asks as before').toBe(false);
});

test('the careful way offers the listening pack and goes on without it; the quick way does not ask for it',async({page})=>{
 await open(page,false);const offer=page.locator('.inspector').getByText('Nghe so bản đọc');await expect(offer).toBeVisible();
 expect((await ask(page)).every(j=>j.kind==='tts'&&j.careful),'nothing is downloaded unasked').toBe(true);
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(offer).toHaveCount(0);
});
