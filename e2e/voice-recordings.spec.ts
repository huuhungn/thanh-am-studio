import {test,expect,type Page} from '@playwright/test';
// A voice from one to twenty recordings. Tauri is mocked as in record-voice.spec.ts; `match_recordings` stays open until the test answers it.
const mock=()=>{
 const w=window as any,calls:any[]=[];let picked=0;w.isTauri=true;w.__calls=calls;w.__played=[];w.__models=[{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.src);return Promise.resolve();};HTMLMediaElement.prototype.pause=()=>{};
 const asset=(id:string)=>({id,path:`C:\\assets\\${id}.wav`,name:`bản ${id}.wav`,duration_ms:null,sample_rate:null});
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>0,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':return [];case 'list_jobs':return w.__jobs??[];case 'get_settings':return {dictionary:{}};case 'list_voices':return w.__voices??[];case 'list_models':return w.__models;
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return w.__files??'C:\\mẫu.wav';
   case 'import_asset':return asset('a'+(w.__again??++picked)); // the id comes from the content, so the same file has the same one
   case 'get_asset':return asset(args.id);
   case 'match_recordings':return new Promise((ok,no)=>{w.__match=(odd:number[],best:number|null,bad:number[]=[])=>ok({recordings:args.assetIds.map((_:string,i:number)=>({odd:odd.includes(i),error:bad.includes(i)?'INVALID_AUDIO':null})),best});w.__matchFails=()=>no('WORKER_ERROR: x');});
   case 'save_voice':w.__voices=[args.voice];return args.voice;
   case 'cancel_job':w.__jobs=[];return null;
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const button=(page:Page,name:string)=>page.getByRole('button',{name,exact:true});
const rows=(page:Page)=>page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem');
const answer=(page:Page,odd:number[],best:number|null,bad:number[]=[])=>page.evaluate(([o,b,x])=>(window as any).__match(o,b,x),[odd,best,bad] as const);
const open=async(page:Page)=>{await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Tạo giọng/}).click();};
const agree=(page:Page)=>page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong các bản thu này.'});
const add=async(page:Page,n:number)=>{await button(page,'Thêm tệp').click();await expect(rows(page)).toHaveCount(n);};
const two=async(page:Page)=>{await button(page,'Chọn tệp có sẵn').click();await button(page,'Thêm bản thu').click();await add(page,2);};

test('one recording stays the plain form and is saved without the new field',async({page})=>{
 await open(page);await expect(button(page,'Thêm bản thu')).toHaveCount(0);
 await button(page,'Chọn tệp có sẵn').click();await expect(page.getByText('bản a1.wav')).toBeVisible();await expect(rows(page)).toHaveCount(0);
 const one=page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'});await one.check();
 await button(page,'Chọn tệp khác').click();await expect(page.getByText('bản a2.wav'),'another file replaces the one').toBeVisible();await expect(one,'the agreement was for the other file').not.toBeChecked();await expect(page.getByText('bản a1.wav')).toHaveCount(0);
 await page.getByLabel('Tên giọng').fill('Một');await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();await button(page,'Thêm giọng').click();
 await expect.poll(()=>calls(page,'save_voice')).toEqual([{voice:{id:expect.any(String),name:'Một',kind:'reference',engine_voice_id:null,reference_asset_id:'a2',consent:true}}]);
 expect(await calls(page,'match_recordings')).toEqual([]);
});

test('the recording most like the others leads the voice, a stranger is named, and neither stops the saving',async({page})=>{
 await open(page);await button(page,'Chọn tệp có sẵn').click();await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();
 await button(page,'Thêm bản thu').click();await expect(rows(page)).toHaveCount(1);await expect(button(page,'Thêm tệp')).toBeFocused();
 await add(page,2);await expect(agree(page),'the agreement covered one file').not.toBeChecked();
 await add(page,3);expect(await calls(page,'match_recordings')).toEqual([{assetIds:['a1','a2']},{assetIds:['a1','a2','a3']}]);
 await page.getByLabel('Tên giọng').fill('Ba');await agree(page).check();
 await expect(page.locator('.recordings [role=status]')).toHaveText('Đang so các bản thu…');await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Đang so các bản thu…');
 await answer(page,[0],2);
 await expect(page.locator('.recordings [role=status]')).toHaveText('1 bản thu nghe không giống các bản kia.');
 await expect(rows(page).nth(0)).toContainText('Nghe không giống');await expect(rows(page).nth(1)).not.toContainText('Nghe không giống');
 await button(page,'Nghe bản a2.wav').click();await expect.poll(()=>page.evaluate(()=>(window as any).__played.at(-1))).toContain('a2.wav');await button(page,'Dừng bản a2.wav').click();
 await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids,a.voice.consent])).toEqual([['a3',['a1','a2'],true]]);
 await expect(rows(page)).toHaveCount(0);
 const id=(await calls(page,'save_voice'))[0].voice.id;await expect.poll(async()=>(await calls(page,'enqueue_job')).filter((a:any)=>a.kind==='voice_fit').map((a:any)=>a.payload),'the voice is made of all of them').toEqual([{voice_id:id,name:'Ba'}]);
});

test('a voice there already is made better with more recordings, and can be used and the work stopped meanwhile',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 const fit=page.locator('.voice-fit');await expect(fit).toContainText('Có thêm bản thu của người này thì giọng giống hơn.');
 await button(page,'Nâng cấp giọng').click();await expect(page.getByRole('heading',{name:'Nâng cấp giọng'})).toBeFocused();await expect(rows(page)).toHaveCount(1);
 await expect(button(page,'Nâng cấp giọng')).toHaveAccessibleDescription('Hãy thêm một bản thu khác của người này');
 await add(page,2);await expect(agree(page),'the new one needs the agreement too').not.toBeChecked();await answer(page,[],1);await agree(page).check();await button(page,'Nâng cấp giọng').click();
 await expect.poll(()=>calls(page,'save_voice')).toEqual([{voice:{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a8'],consent:true,engine_voice_id:null}}]);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).filter((a:any)=>a.kind==='voice_fit').map((a:any)=>a.payload)).toEqual([{voice_id:'me',name:'Mẹ'}]);
 await page.evaluate(()=>{(window as any).__jobs=[{id:'j',kind:'voice_fit',project_id:null,payload:{voice_id:'me',name:'Mẹ'},status:'running',progress:.4,error:null,result:null,created_at:'',updated_at:''}];});
 await expect(fit.getByRole('progressbar')).toHaveAttribute('value','40');await expect(fit).toContainText('Bạn vẫn dùng được giọng này.');await expect(button(page,'Đọc thử')).toBeEnabled();
 await fit.getByRole('button',{name:'Hủy'}).click();await expect.poll(()=>calls(page,'cancel_job')).toEqual([{id:'j'}]);await expect(fit).toContainText('Giọng này mới dùng một trong các bản thu.');
});

test('a made voice says how many recordings it comes from',async({page})=>{
 await page.addInitScript(()=>{const w=window as any,row=(id:string,why:string|null=null)=>({id,used:!why,why});w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a2','a3','a4'],consent:true,engine_voice_id:null,fitted:{from:['a1','a2','a3'],recordings:[row('a1'),row('a2'),row('a3'),row('a4','other')]}}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 await expect(page.locator('.voice-fit')).toContainText('Làm từ 3 bản thu, bỏ 1 bản không dùng được.');
});

test('twenty recordings are the most; taking all but one away brings the plain form back',async({page})=>{
 await open(page);await two(page);await add(page,3);await page.evaluate(()=>{(window as any).__files=Array.from({length:15},(_,i)=>`C:\\${i}.wav`);});await add(page,18);
 const list=page.getByRole('list',{name:'Các bản thu'});expect(await list.evaluate(e=>e.scrollHeight>e.clientHeight&&e.clientHeight<420),'a long list scrolls in its place').toBe(true);
 await page.evaluate(()=>{(window as any).__files=undefined;});await add(page,19);
 await button(page,'Thêm tệp').click();await expect(rows(page)).toHaveCount(20);await expect(button(page,'Thêm tệp')).toHaveCount(0);await expect(button(page,'Thu giọng')).toHaveCount(0);await expect(agree(page)).toBeFocused();
 await button(page,'Bỏ bản a20.wav').click();await expect(rows(page)).toHaveCount(19);await expect(button(page,'Thêm tệp')).toBeFocused();
 await page.evaluate(()=>{(window as any).__again=2;});await button(page,'Thêm tệp').click();await expect(page.getByText('Bản thu này đã có trong danh sách.').first()).toBeVisible();await expect(rows(page)).toHaveCount(19);
 for(let n=19;n>1;n--)await button(page,`Bỏ bản a${n}.wav`).click();
 await expect(rows(page)).toHaveCount(0);await expect(page.getByText('bản a1.wav')).toBeVisible();await expect(button(page,'Chọn tệp khác')).toBeFocused();
 await expect.poll(async()=>(await calls(page,'match_recordings')).at(-1),'nobody waits for the comparison any more').toEqual({assetIds:[]});
});

test('a recording that cannot be read has to go; a comparison that fails only leaves the first one leading',async({page})=>{
 await open(page);await two(page);await page.getByLabel('Tên giọng').fill('Hai');await agree(page).check();
 await answer(page,[],0,[1]);await expect(rows(page).nth(1)).toContainText('Không đọc được bản thu này.');await expect(page.locator('.recordings [role=status]')).toHaveText('1 bản thu không đọc được.');await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Hãy bỏ bản thu không đọc được');
 await add(page,3);await page.evaluate(()=>(window as any).__matchFails());await expect(page.locator('.recordings [role=status]')).toHaveText('Chưa so được các bản thu.');await expect(rows(page).nth(1)).not.toContainText('Không đọc được');
 await agree(page).check();await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',['a2','a3']]]);
});

test('without the voice pack recordings are kept in the order given',async({page})=>{
 await page.addInitScript(()=>{addEventListener('DOMContentLoaded',()=>{(window as any).__models=[];});});
 await open(page);await two(page);await page.getByLabel('Tên giọng').fill('Hai');await agree(page).check();await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',['a2']]]);expect(await calls(page,'match_recordings')).toEqual([]);
});

test('several files picked at once are the recordings of one voice, and the cleaned sample is that of the one it reads from',async({page})=>{
 await open(page);await page.evaluate(()=>{(window as any).__files=Array.from({length:21},(_,i)=>`C:\\${i}.m4a`);});await button(page,'Chọn tệp có sẵn').click();
 await expect(rows(page)).toHaveCount(20);await expect(page.getByText('Một giọng nhận nhiều nhất 20 bản thu, phần còn lại được bỏ qua.').first()).toBeVisible();await expect(page.getByLabel('Tên giọng')).toHaveValue('bản a1');
 expect(await calls(page,'enqueue_job'),'nothing is cleaned before the comparison has named the one').toEqual([]);await answer(page,[],3);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>[a.kind,a.payload.asset_id])).toEqual([['clone_preview','a4']]);
});
