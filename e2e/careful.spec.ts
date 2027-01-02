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
   case 'list_voices':return [];case 'list_jobs':return ipc(w.__jobs??[]);
   case 'list_models':return [model('vieneu-v3','tts',true),model('reading-check','tts',o.ear),model('whisper-small','stt',true)];
   case 'get_settings':return {dictionary:{},worker_engines:w.__engines};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,message:''};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   case 'enqueue_job':w.__sent.push({kind:args.kind,...ipc(args.payload)});if(w.__jobs)w.__jobs.push({id:`j${w.__jobs.length}`,kind:args.kind,project_id:args.projectId??project.id,payload:ipc(args.payload),status:'queued',progress:0,error:null,result:null,created_at:'',updated_at:''});return null;
   default:return null;}}};
};
/** A take whose readings were compared: `misread` is what both listeners miss in it. */
const take=(id:string,more:object)=>({id,asset_id:id,path:`${id}.wav`,duration_ms:4000,sample_rate:48000,created_at:'2027-01-01T00:00:00Z',...more});
const open=async(page:Page,ear=true,first?:object)=>{
 const project={...PROJECT,segments:PROJECT.segments.map((s:object,i:number)=>!i&&first?{...s,takes:[take('t1',first)],selected_take_id:'t1'}:s)};
 await page.addInitScript(mock,{project:JSON.stringify(project),ear});await page.goto('/');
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

test('without the listening pack the careful way says that it reads once and offers the pack; the quick way does not ask for it',async({page})=>{
 await open(page,false);const offer=page.locator('.inspector').getByRole('region',{name:'Nghe so bản đọc'});await expect(offer).toBeVisible();
 await expect(choice(page)).toHaveAccessibleDescription(/Chưa có gói “Nghe so bản đọc” nên mỗi câu vẫn chỉ đọc một lần/);
 expect((await ask(page)).every(j=>j.kind==='tts'&&j.careful),'nothing is downloaded unasked').toBe(true);
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(offer).toHaveCount(0);
});

test('the time a careful reading takes is told before it starts',async({page})=>{
 await open(page);const time=page.getByText(/^Còn 9 đoạn chưa có giọng, đọc mất khoảng/);await expect(time).toHaveText(/khoảng 2\d phút\.$/);
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(time,'the quick way is done in a minute').toHaveCount(0);
});

test('listening to a text that is read the careful way says how long the first passage takes once its turn has come',async({page})=>{
 await open(page);await page.evaluate(()=>{(window as any).__jobs=[];});await page.locator('.play-button').click();
 await expect(page.getByText('Chờ đến lượt đọc kỹ đoạn này…',{exact:true}).first()).toBeVisible();
 const time=page.getByText(/^Đang đọc kỹ đoạn này, khoảng \d+ phút…$/).first();await page.evaluate(()=>{for(const j of (window as any).__jobs)j.status='running';});await expect(time).toBeVisible();
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(choice(page)).toHaveAccessibleDescription('Mỗi câu chỉ đọc một lần.');await expect(time,'this passage was asked for the careful way').toBeVisible();
});
test('the Python engine is not offered the pack it has no use for',async({page})=>{
 await page.addInitScript(()=>{(window as any).__engines={tts:'python'};});await open(page,false);await expect(choice(page)).toHaveAccessibleDescription(/^Bộ đọc Python chỉ đọc mỗi câu một lần\./);
 await expect(page.locator('.inspector').getByRole('region',{name:'Nghe so bản đọc'})).toHaveCount(0);
});
test('the Python engine, which reads a sentence once, promises no careful reading',async({page})=>{
 await page.addInitScript(()=>{(window as any).__engines={tts:'python'};});await open(page);await expect(choice(page)).toHaveAccessibleDescription(/^Bộ đọc Python chỉ đọc mỗi câu một lần\./);
 await page.evaluate(()=>{(window as any).__jobs=[];});await page.locator('.play-button').click();await expect(page.getByText('Đang tạo giọng…',{exact:true}).first()).toBeVisible();
});
test('a marked take can be called fine, which can be undone, or its word taken to the dictionary',async({page})=>{
 await open(page,true,{careful:true,misread:['ừm','chiều']});const row=page.locator('article').first(),fine=row.getByRole('button',{name:'Bản này ổn, đoạn 1'});
 await row.getByRole('button',{name:'Sửa cách đọc, đoạn 1'}).click();await expect(page.locator('.inspector details[open]').getByRole('textbox').first()).toHaveValue('Chiều');
 await fine.focus();await page.keyboard.press('Enter');await expect(fine).toHaveCount(0);await expect(row.getByRole('button',{name:'Sửa cách đọc, đoạn 1'})).toHaveCount(0);await expect(row.locator('textarea')).toBeFocused();
 await page.getByRole('button',{name:'Hoàn tác',exact:true}).click();await expect(fine).toBeVisible();
});

test('a take read only once is no doubt: one calm note says so, and only where the readings can be compared now',async({page})=>{
 await open(page,true,{careful:false,reading_check:'missing'});const note=page.locator('.inspector').getByText('1 đoạn mới đọc một lần, vì lúc đó máy chưa so được các bản đọc.');await expect(note).toBeVisible();await expect(page.locator('article').first().locator('.segment-head')).toHaveCount(0);
 await choice(page).selectOption({label:'Đọc nhanh'});await expect(note).toHaveCount(0);
});
test('a misread word that the text writes in another way is named but not offered to the dictionary',async({page})=>{
 await open(page,true,{careful:true,misread:['mười lăm']});const row=page.locator('article').first();await expect(row.getByRole('button',{name:'Bản này ổn, đoạn 1'})).toBeVisible();await expect(row.getByRole('button',{name:/^Sửa cách đọc/})).toHaveCount(0);
});
