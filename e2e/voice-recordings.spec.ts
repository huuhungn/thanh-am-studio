import {test,expect,type Page} from '@playwright/test';
// A voice from one to five recordings. Tauri is mocked as in record-voice.spec.ts; `match_recordings` stays open until the test answers it.
const mock=()=>{
 const w=window as any,calls:any[]=[];let picked=0;w.isTauri=true;w.__calls=calls;w.__played=[];w.__models=[{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.src);return Promise.resolve();};HTMLMediaElement.prototype.pause=()=>{};
 const asset=(id:string)=>({id,path:`C:\\assets\\${id}.wav`,name:`bản ${id}.wav`,duration_ms:null,sample_rate:null});
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>0,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':case 'list_jobs':return [];case 'get_settings':return {dictionary:{}};case 'list_voices':return [];case 'list_models':return w.__models;
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return w.__files??'C:\\mẫu.wav';
   case 'import_asset':return asset('a'+(w.__again??++picked)); // the id comes from the content, so the same file has the same one
   case 'get_asset':return asset(args.id);
   case 'match_recordings':return new Promise((ok,no)=>{w.__match=(odd:number[],best:number|null,bad:number[]=[],problems:(string|null)[]=[])=>ok({recordings:args.assetIds.map((_:string,i:number)=>({odd:odd.includes(i),error:bad.includes(i)?'INVALID_AUDIO':null,problem:problems[i]??null})),best});w.__matchFails=()=>no('WORKER_ERROR: x');});
   case 'record_start':return {duration_ms:11000,problem:null,code:null};case 'record_keep':return asset('mic');
   case 'save_voice':return args.voice;
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const button=(page:Page,name:string)=>page.getByRole('button',{name,exact:true});
const rows=(page:Page)=>page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem');
const answer=(page:Page,odd:number[],best:number|null,bad:number[]=[],problems:(string|null)[]=[])=>page.evaluate(([o,b,x,p])=>(window as any).__match(o,b,x,p),[odd,best,bad,problems] as const);
const open=async(page:Page)=>{await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Tạo giọng/}).click();};
const agree=(page:Page)=>page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong các bản thu này.'});
const add=async(page:Page,n:number)=>{await button(page,'Thêm tệp').click();await expect(rows(page)).toHaveCount(n);};
const two=async(page:Page)=>{await button(page,'Chọn tệp có sẵn').click();await button(page,'Thêm bản thu').click();await add(page,2);};

test('one recording stays the plain form and is saved without the new field',async({page})=>{
 await open(page);await expect(button(page,'Thêm bản thu')).toHaveCount(0);
 await button(page,'Chọn tệp có sẵn').click();await expect(page.getByText('bản a1.wav')).toBeVisible();await expect(rows(page)).toHaveCount(0);
 const one=page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'});await one.check();
 await button(page,'Chọn tệp khác').click();await expect(page.getByText('bản a2.wav'),'another file replaces the one').toBeVisible();await expect(one,'the agreement was for the other file').not.toBeChecked();await expect(page.getByText('bản a1.wav')).toHaveCount(0);
 await page.getByLabel('Tên giọng').fill('Một');await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();await answer(page,[],0);await button(page,'Thêm giọng').click();
 await expect.poll(()=>calls(page,'save_voice')).toEqual([{voice:{id:expect.any(String),name:'Một',kind:'reference',engine_voice_id:null,reference_asset_id:'a2',consent:true}}]);
 expect((await calls(page,'match_recordings')).slice(0,2),'each is checked by itself').toEqual([{assetIds:['a1']},{assetIds:['a2']}]);
});

test('the recording most like the others leads the voice, a stranger is named, and neither stops the saving',async({page})=>{
 await open(page);await button(page,'Chọn tệp có sẵn').click();await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();
 await button(page,'Thêm bản thu').click();await expect(rows(page)).toHaveCount(1);await expect(button(page,'Thêm tệp')).toBeFocused();
 await add(page,2);await expect(agree(page),'the agreement covered one file').not.toBeChecked();
 await add(page,3);expect(await calls(page,'match_recordings')).toEqual([{assetIds:['a1']},{assetIds:['a1','a2']},{assetIds:['a1','a2','a3']}]);
 await page.getByLabel('Tên giọng').fill('Ba');await agree(page).check();
 await expect(page.locator('.recordings [role=status]')).toHaveText('Đang so các bản thu…');await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Đang so các bản thu…');
 await answer(page,[0],2);
 await expect(page.locator('.recordings [role=status]')).toHaveText('1 bản thu nghe không giống các bản kia.');
 await expect(rows(page).nth(0)).toContainText('Nghe không giống');await expect(rows(page).nth(1)).not.toContainText('Nghe không giống');await expect(rows(page).nth(2)).toContainText('Vang đọc theo bản này.');
 await button(page,'Nghe bản a2.wav').click();await expect.poll(()=>page.evaluate(()=>(window as any).__played.at(-1))).toContain('a2.wav');await button(page,'Dừng bản a2.wav').click();
 await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids,a.voice.consent])).toEqual([['a3',['a1','a2'],true]]);
 await expect(rows(page)).toHaveCount(0);
});

test('five recordings are the most; taking all but one away brings the plain form back',async({page})=>{
 await open(page);await two(page);for(const n of [3,4])await add(page,n);
 await button(page,'Thêm tệp').click();await expect(rows(page)).toHaveCount(5);await expect(button(page,'Thêm tệp')).toHaveCount(0);await expect(button(page,'Thu giọng')).toHaveCount(0);await expect(agree(page)).toBeFocused();
 await button(page,'Bỏ bản a5.wav').click();await expect(rows(page)).toHaveCount(4);await expect(button(page,'Thêm tệp')).toBeFocused();
 await page.evaluate(()=>{(window as any).__again=2;});await button(page,'Thêm tệp').click();await expect(page.getByText('Bản thu này đã có trong danh sách.').first()).toBeVisible();await expect(rows(page)).toHaveCount(4);
 for(const n of [4,3,2])await button(page,`Bỏ bản a${n}.wav`).click();
 await expect(rows(page)).toHaveCount(0);await expect(page.getByText('bản a1.wav')).toBeVisible();await expect(button(page,'Chọn tệp khác')).toBeFocused();
 await expect.poll(async()=>(await calls(page,'match_recordings')).at(-1),'the one that is left is checked, which ends the comparison').toEqual({assetIds:['a1']});
});

test('a recording that cannot be read has to go; a comparison that fails only leaves the first one leading',async({page})=>{
 await open(page);await two(page);await page.getByLabel('Tên giọng').fill('Hai');await agree(page).check();
 await answer(page,[],0,[1]);await expect(rows(page).nth(1)).toContainText('Không đọc được bản thu này.');await expect(page.locator('.recordings [role=status]')).toHaveText('1 bản thu không đọc được.');await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Hãy bỏ bản thu không đọc được');
 await add(page,3);await page.evaluate(()=>(window as any).__matchFails());await expect(page.locator('.recordings [role=status]')).toHaveText('Chưa so được các bản thu. Vang đọc theo bản đầu.');await expect(rows(page).nth(1)).not.toContainText('Không đọc được');
 await agree(page).check();await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',['a2','a3']]]);
});

test('without the voice pack recordings are kept in the order given',async({page})=>{
 await page.addInitScript(()=>{addEventListener('DOMContentLoaded',()=>{(window as any).__models=[];});});
 await open(page);await two(page);await page.getByLabel('Tên giọng').fill('Hai');await agree(page).check();await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',['a2']]]);expect((await calls(page,'match_recordings')).filter((a:any)=>a.assetIds.length>1),'comparing needs the pack').toEqual([]);
});

test('several files picked at once are the recordings of one voice, and the cleaned sample is that of the one it reads from',async({page})=>{
 await open(page);await page.evaluate(()=>{(window as any).__files=['C:\\1.m4a','C:\\2.m4a','C:\\3.m4a','C:\\4.m4a','C:\\5.m4a','C:\\6.m4a'];});await button(page,'Chọn tệp có sẵn').click();
 await expect(rows(page)).toHaveCount(5);await expect(page.getByText('Một giọng nhận nhiều nhất 5 bản thu, phần còn lại được bỏ qua.').first()).toBeVisible();await expect(page.getByLabel('Tên giọng')).toHaveValue('bản a1');
 expect(await calls(page,'enqueue_job'),'nothing is cleaned before the comparison has named the one').toEqual([]);await answer(page,[],3);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>[a.kind,a.payload.asset_id])).toEqual([['clone_preview','a4']]);
});

const QUIET='Bản thu này rất nhỏ, hãy nói gần micrô hơn rồi thu lại hoặc chọn tệp khác.',CLIPPED='Bản thu này bị rè vì tiếng quá to, hãy giảm âm lượng micrô rồi thu lại hoặc chọn tệp khác.',SHORT='Bản thu này có dưới 3 giây tiếng nói, hãy dùng bản từ 5 giây trở lên.',SILENT='Không nghe thấy tiếng nói trong bản thu này, hãy thu lại hoặc chọn tệp khác.';
/** What is wrong with the one recording has a status element of its own, which is there before it says something. */
const said=(page:Page)=>page.locator('.sample-row [role=status]').nth(1);
for(const pack of [true,false])test(`one bad file is named beside it, ${pack?'with':'without'} the voice pack, and can be saved all the same`,async({page})=>{
 if(!pack)await page.addInitScript(()=>{addEventListener('DOMContentLoaded',()=>{(window as any).__models=[];});});
 await open(page);await button(page,'Chọn tệp có sẵn').click();await expect(page.getByText('bản a1.wav')).toBeVisible();await expect(said(page)).toHaveText('');
 await answer(page,[],0,[],['quiet']);await expect(said(page)).toHaveText(QUIET);await expect(said(page)).toBeVisible();
 if(!pack)await expect(page.locator('.sample-row [role=status]').first(),'the cleaning says its own').toHaveText('Mẫu được làm sạch khi có gói giọng đọc.');
 await button(page,'Chọn tệp khác').click();await expect(page.getByText('bản a2.wav')).toBeVisible();await expect(said(page),'that was the other file').toHaveText('');
 await answer(page,[],0,[],['short']);await expect(said(page)).toHaveText(SHORT);
 await page.getByLabel('Tên giọng').fill('Một');await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong mẫu này.'}).check();await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>a.voice.reference_asset_id)).toEqual(['a2']);
});

test('a good file says nothing, and neither does a check that fails or a file the cleaning has to refuse',async({page})=>{
 await open(page);await button(page,'Chọn tệp có sẵn').click();await answer(page,[],0);await expect(said(page)).toHaveText('');
 await button(page,'Chọn tệp khác').click();await expect.poll(async()=>(await calls(page,'match_recordings')).length).toBe(2);await page.evaluate(()=>(window as any).__matchFails());
 await button(page,'Chọn tệp khác').click();await expect.poll(async()=>(await calls(page,'match_recordings')).length).toBe(3);await answer(page,[],null,[0]);
 await expect(said(page)).toHaveText('');await expect(page.locator('.sample').getByRole('alert')).toHaveCount(0);await expect(button(page,'Thêm giọng')).toHaveAccessibleDescription('Hãy xác nhận bạn có quyền dùng giọng này');
});

test('a silent file says that no voice was heard in it',async({page})=>{
 await open(page);await button(page,'Chọn tệp có sẵn').click();await answer(page,[],null,[0],['quiet']);await expect(said(page)).toHaveText(SILENT);
});

test('the cleaning waits for the check of a single file, so that only one of them reads it, and starts when that fails',async({page})=>{
 const cleaned=async()=>(await calls(page,'enqueue_job')).map((a:any)=>a.payload.asset_id);
 await open(page);await button(page,'Chọn tệp có sẵn').click();await expect.poll(async()=>(await calls(page,'match_recordings')).length).toBe(1);
 await page.waitForTimeout(300);expect(await cleaned()).toEqual([]);
 const line=page.locator('.sample-row [role=status]').first();await expect(line).toHaveText('Đang chờ đến lượt làm sạch…');await expect(page.getByText('Đang so các bản thu…')).toHaveCount(0);
 await page.getByLabel('Tên giọng').fill('Mẹ');await page.getByRole('checkbox',{name:/^Tôi có quyền/}).check();await button(page,'Thêm giọng').click({force:true});expect(await calls(page,'save_voice'),'a voice saved now would never be cleaned').toEqual([]);
 await answer(page,[],0);await expect.poll(cleaned).toEqual(['a1']);
 await button(page,'Chọn tệp khác').click();await expect.poll(async()=>(await calls(page,'match_recordings')).length).toBe(2);await page.waitForTimeout(300);expect(await cleaned()).toEqual(['a1']);
 await page.evaluate(()=>(window as any).__matchFails());await expect.poll(cleaned).toEqual(['a1','a2']);
});

test('a recording from the microphone is checked without another press',async({page})=>{
 await open(page);await button(page,'Thu giọng').click();await button(page,'Bắt đầu thu').click();await button(page,'Dùng bản thu này').click();
 await expect.poll(()=>calls(page,'match_recordings')).toEqual([{assetIds:['mic']}]);await answer(page,[],0,[],['clipped']);await expect(said(page)).toHaveText(CLIPPED);
});

test('of several recordings the bad ones are named, in the list and in the line that is read out',async({page})=>{
 await open(page);await two(page);const line=page.locator('.recordings [role=status]');
 await answer(page,[],1,[],['clipped']);await expect(rows(page).nth(0)).toContainText(CLIPPED);await expect(rows(page).nth(1)).toContainText('Vang đọc theo bản này.');await expect(line).toHaveText('1 bản thu bị rè.');
 await expect(said(page),'once is enough').toHaveText('');
 await add(page,3);await answer(page,[1],0,[],['quiet','quiet',null]);
 await expect(rows(page).nth(0),'the one it reads from can be a bad one').toContainText(QUIET);await expect(rows(page).nth(0)).toContainText('Vang đọc theo bản này.');
 await expect(rows(page).nth(1)).toContainText('Nghe không giống');await expect(rows(page).nth(1)).toContainText(QUIET);await expect(line).toHaveText('1 bản thu nghe không giống các bản kia. 2 bản thu rất nhỏ.');
});
