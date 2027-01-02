import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
const version=JSON.parse(readFileSync('package.json','utf8')).version;
// Making a voice from a file. Tauri is mocked as in chapters.spec.ts; enqueued jobs stay queued until the test moves them on, and play() records the source.
type World={voiceModel:boolean;jobs?:any[]};
const mock=(o:World)=>{
 const w=window as any,calls:any[]=[],jobs:any[]=o.jobs??[],voices:any[]=[{id:'Trúc Ly',name:'Trúc Ly',kind:'preset',reference_asset_id:null,consent:false,engine_voice_id:'Trúc Ly'}],callbacks:any[]=[];w.isTauri=true;w.__calls=calls;w.__jobs=jobs;w.__played=[];
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.getAttribute('src'));return Promise.resolve();};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:any)=>callbacks.push(f)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:cmd==='read_speak'?{texts:args.texts,voiceId:args.voiceId}:args});switch(cmd){
   case 'list_projects':return [];case 'list_voices':return structuredClone(voices);case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:o.voiceModel,revision:'r',license:'Apache-2.0',description:''}];
   case 'list_jobs':return structuredClone([...jobs].reverse()); // a copy, as real IPC answers are: setJob edits the stored job in place
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return 'C:\\mẫu giọng.m4a';case 'save_voice':voices.push(args.voice);return args.voice;
   case 'import_asset':return {id:'a'+calls.filter(c=>c.cmd==='import_asset').length,path:'C:\\assets\\a1.m4a',name:args.path.split('\\').pop(),duration_ms:null,sample_rate:null};case 'get_asset':return {id:args.id,path:`C:\\assets\\${args.id}.m4a`,name:'',duration_ms:null,sample_rate:null};
   case 'enqueue_job':{const job={id:'j'+(jobs.length+1),kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date(Date.now()+jobs.length).toISOString(),updated_at:new Date().toISOString()};jobs.push(job);return job;}
   case 'read_speak':callbacks[args.onAudio.id]({index:0,message:new Uint8Array(44).buffer});return null;
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const played=(page:Page)=>page.evaluate(()=>(window as any).__played);
const setJob=(page:Page,patch:object)=>page.evaluate(p=>Object.assign((window as any).__jobs.at(-1),p),patch);
const button=(page:Page,name:string)=>page.getByRole('button',{name,exact:true});
const maker=async(page:Page,o:World)=>{await page.addInitScript(mock,o);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Tạo giọng/}).click();await expect(page.getByRole('heading',{name:'Tạo giọng',exact:true})).toBeFocused();};
const pickSample=async(page:Page)=>{await button(page,'Chọn tệp có sẵn').click();await expect(page.getByText('mẫu giọng.m4a')).toBeVisible();};
const CLEANED={status:'succeeded',progress:1,result:{asset_id:'r1',path:'C:\\assets\\r1.wav',duration_ms:8000,sample_rate:44100}};

test('a picked file is cleaned at once, heard on request, and makes a voice that introduces itself',async({page})=>{
 await maker(page,{voiceModel:true});
 const add=button(page,'Thêm giọng'),lacks=(what:string)=>expect(add).toHaveAccessibleDescription(`Hãy ${what}`);
 await lacks('chọn hoặc thu một mẫu giọng');await pickSample(page);
 expect(await calls(page,'enqueue_job')).toEqual([{kind:'clone_preview',projectId:null,payload:{asset_id:'a1',name:'mẫu giọng.m4a',version}}]); // no consent needed: nothing is cloned yet
 await expect(page.getByText('Đang chờ đến lượt làm sạch…')).toBeVisible();await setJob(page,{status:'running',progress:0.5});await expect(page.getByText('Đang lọc ồn và chọn đoạn rõ nhất…')).toBeVisible();
 await setJob(page,CLEANED);await expect(page.getByText('Đã làm sạch · 8 giây dùng làm mẫu')).toBeVisible();expect(await played(page)).toEqual([]); // nothing speaks by itself
 await button(page,'Nghe mẫu đã làm sạch').click();await expect.poll(()=>played(page)).toEqual(['C:\\assets\\r1.wav']);await button(page,'Dừng mẫu').click();
 const name=page.getByLabel('Tên giọng');await expect(name).toHaveValue('mẫu giọng'); // the file's name, until the user has a better one
 await lacks('xác nhận bạn có quyền dùng giọng này');await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();
 await name.fill(' ');await lacks('đặt tên cho giọng');await add.press('Enter');expect(await calls(page,'save_voice')).toEqual([]);
 await name.fill('Giọng kể');await add.click();
 await expect(page.getByRole('heading',{name:'Giọng kể',level:2})).toBeVisible();await expect(page.getByText('Đã thêm giọng Giọng kể.')).toBeVisible();await expect(page.locator('.stage-actions .sound')).toBeFocused();
 const [{voice}]=await calls(page,'save_voice');expect(voice).toMatchObject({name:'Giọng kể',kind:'reference',reference_asset_id:'a1',consent:true});
 expect(await calls(page,'read_speak')).toEqual([{texts:['Xin chào, đây là giọng của tôi. Bạn cứ đưa chữ, tôi sẽ đọc.'],voiceId:voice.id}]);await expect.poll(async()=>(await played(page)).at(-1)).toMatch(/^blob:/);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>[a.kind,a.payload.voice_id])).toEqual([['clone_preview',undefined],['voice_fit',voice.id]]);
 await page.getByRole('button',{name:/^Tạo giọng/}).click();await expect(name).toHaveValue('');await expect(button(page,'Chọn tệp có sẵn')).toBeVisible(); // the next one starts empty
});

test('the press that stops the raw file starts nothing, also when the cleaned one came meanwhile',async({page})=>{
 await maker(page,{voiceModel:true});await pickSample(page);await button(page,'Nghe tệp gốc').click();await expect.poll(async()=>(await played(page)).length).toBe(1);
 await setJob(page,CLEANED);await expect(page.getByText('Đã làm sạch · 8 giây dùng làm mẫu')).toBeVisible();await button(page,'Dừng mẫu').click();await expect(button(page,'Nghe mẫu đã làm sạch')).toBeVisible();expect(await played(page)).toHaveLength(1);
});
test('a cleaning that was cancelled says so and can be run again',async({page})=>{
 await maker(page,{voiceModel:true});await pickSample(page);await setJob(page,{status:'cancelled'});await expect(page.getByRole('alert')).toContainText('Việc làm sạch mẫu đã dừng giữa chừng.');
 await button(page,'Thử lại').click();await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(2);await setJob(page,CLEANED);await expect(page.getByText('Đã làm sạch · 8 giây dùng làm mẫu')).toBeVisible();
});
test('a sample cleaned by this version is used again, one of another version is not',async({page})=>{
 const done=(id:string,v:string)=>({id,kind:'clone_preview',project_id:null,payload:{asset_id:'a1',name:'mẫu giọng.m4a',version:v},...CLEANED,error:null,created_at:new Date(0).toISOString(),updated_at:new Date(0).toISOString()});
 await maker(page,{voiceModel:true,jobs:[done('j0','0.0.1')]});await pickSample(page);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>a.payload.version)).toEqual([version]);
 await page.evaluate(j=>{(window as any).__jobs.splice(0,9,j);(window as any).__calls.length=0;},done('j1',version));await button(page,'Chọn tệp khác').click();
 await expect(page.getByText('Đã làm sạch · 8 giây dùng làm mẫu')).toBeVisible();await page.waitForTimeout(300);expect(await calls(page,'enqueue_job')).toEqual([]);
});

test('without the voice pack the page offers it, and the voice can still be made',async({page})=>{
 await maker(page,{voiceModel:false});await pickSample(page);
 await expect(page.getByRole('region',{name:'Giọng đọc'})).toBeVisible();await expect(page.getByText('Mẫu được làm sạch khi có gói giọng đọc.')).toBeVisible();expect(await calls(page,'enqueue_job')).toEqual([]);
 await button(page,'Nghe tệp gốc').click();await expect.poll(()=>played(page)).toEqual(['C:\\assets\\a1.m4a']);
 await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();await button(page,'Thêm giọng').click();
 await expect(page.getByRole('heading',{name:'mẫu giọng',level:2})).toBeVisible();expect(await calls(page,'read_speak')).toEqual([]);
});

test('a sample that cannot be used says so beside it: one with no sound wants another file, any other trouble can be tried again',async({page})=>{
 await maker(page,{voiceModel:true});await pickSample(page);
 await setJob(page,{status:'failed',error:'SAMPLE_UNREADABLE: no sound could be read from the voice sample'});
 const trouble=page.locator('.sample').getByRole('alert');await expect(trouble).toContainText('Không đọc được tiếng trong tệp mẫu');await expect(trouble.getByRole('button')).toHaveCount(0);await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Hãy chọn một tệp khác');
 await setJob(page,{error:'WORKER_CRASHED'});await expect(trouble.getByRole('button',{name:'Thử lại'})).toBeVisible();await trouble.getByRole('button',{name:'Thử lại'}).click();
 await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(2);await setJob(page,{...CLEANED,result:{...CLEANED.result,duration_ms:1900}});
 await expect(page.getByText('Đã làm sạch · 1,9 giây dùng làm mẫu')).toBeVisible();await expect(trouble).toHaveCount(0);
});

test('a half-made voice waits while the user looks around',async({page})=>{
 await maker(page,{voiceModel:true});await pickSample(page);await page.getByLabel('Tên giọng').fill('Giọng dở');
 await button(page,'Chép lời').click();await button(page,'Giọng').click();await expect(page.getByLabel('Tên giọng')).toHaveValue('Giọng dở');
 await button(page,'Tất cả giọng').click();const again=page.getByRole('button',{name:/^Tạo giọng/});await expect(again).toBeFocused();await again.click();
 await expect(page.getByLabel('Tên giọng')).toHaveValue('Giọng dở');await expect(page.getByText('mẫu giọng.m4a')).toBeVisible();expect(await calls(page,'enqueue_job')).toHaveLength(1);
});
