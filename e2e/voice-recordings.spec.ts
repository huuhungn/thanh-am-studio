import {test,expect,type Page} from '@playwright/test';
// A voice from one to twenty recordings. Tauri is mocked as in record-voice.spec.ts; `match_recordings` stays open until the test answers it.
const mock=()=>{
 const w=window as any,calls:any[]=[],callbacks:any[]=[];let picked=0;w.isTauri=true;w.__calls=calls;w.__played=[];w.__models=[{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.src);return Promise.resolve();};HTMLMediaElement.prototype.pause=()=>{};
 const asset=(id:string)=>({id,path:`C:\\assets\\${id}.wav`,name:`bản ${id}.wav`,duration_ms:null,sample_rate:null});
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:any)=>callbacks.push(f)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:cmd==='read_speak'?{texts:args.texts}:args});switch(cmd){
   case 'list_projects':return [];case 'list_jobs':return w.__jobs??[];case 'get_settings':return {dictionary:{}};case 'list_voices':return w.__voices??[];case 'list_models':return w.__models;
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return w.__files??'C:\\mẫu.wav';
   case 'import_asset':return asset('a'+(w.__again??++picked)); // the id comes from the content, so the same file has the same one
   case 'get_asset':return asset(args.id);
   case 'match_recordings':return new Promise((ok,no)=>{w.__match=(odd:number[],best:number|null,bad:number[]=[],problems:(string|null)[]=[])=>ok({recordings:args.assetIds.map((_:string,i:number)=>({odd:odd.includes(i),error:bad.includes(i)?'INVALID_AUDIO':null,problem:problems[i]??null})),best});w.__matchFails=()=>no('WORKER_ERROR: x');});
   case 'record_start':return {duration_ms:11000,problem:null,code:null};case 'record_keep':return asset('mic');
   case 'save_voice':{const ids=(v:any)=>v?[v.reference_asset_id,...v.more_asset_ids??[]].sort().join():'',{id,name,fitted}=args.voice,all=ids(args.voice).split(','); // as the store does: changed recordings have the voice made, unless it was made with a look at them all
    if(ids((w.__voices??[]).find((v:any)=>v.id===id))!==ids(args.voice)&&!(fitted?.from.every((a:string)=>all.includes(a))&&all.every(a=>fitted.recordings.some((r:any)=>r.id===a))))w.__jobs=[{id:'j',kind:'voice_fit',project_id:null,payload:{voice_id:id,name},status:'queued',progress:0,error:null,result:null,created_at:'',updated_at:''}];
    w.__voices=[args.voice];return args.voice;}
   case 'cancel_job':w.__jobs=w.__jobs.map((j:any)=>({...j,status:'cancelled'}));return null;
   case 'read_speak':callbacks[args.onAudio.id]({index:0,message:new Uint8Array(44).buffer});return null;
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

/** What the page itself asks to have made. */
const made=async(page:Page)=>(await calls(page,'enqueue_job')).filter((a:any)=>a.kind==='voice_fit').map((a:any)=>a.payload);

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
 await expect(rows(page).nth(0)).toContainText('Nghe không giống');await expect(rows(page).nth(1)).not.toContainText('Nghe không giống');
 await button(page,'Nghe bản a2.wav').click();await expect.poll(()=>page.evaluate(()=>(window as any).__played.at(-1))).toContain('a2.wav');await button(page,'Dừng bản a2.wav').click();
 await button(page,'Thêm giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids,a.voice.consent])).toEqual([['a3',['a1','a2'],true]]);
 await expect(rows(page)).toHaveCount(0);
 await expect(page.locator('.voice-fit'),'the voice is made of all of them').toContainText('Đang chờ đến lượt nâng cấp giọng.');expect(await made(page),'without the page asking').toEqual([]);
});

test('an unfinished upgrade of a voice is not what the making of a new voice opens',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 await button(page,'Nâng cấp giọng').click();await expect(rows(page)).toHaveCount(1);
 await page.getByRole('navigation').getByRole('button',{name:'Đọc'}).click();await button(page,'Tất cả giọng').click();await page.getByRole('button',{name:/^Thêm giọng|^Tạo giọng/}).click();
 await expect(page.locator('#maker-title')).toBeFocused();await expect(page.getByRole('heading',{name:'Nâng cấp giọng'})).toHaveCount(0);await expect(rows(page)).toHaveCount(0);
});
test('going back to all the voices asks before it drops recordings added to one',async({page})=>{
 await page.addInitScript(()=>{(window as any).__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();await button(page,'Nâng cấp giọng').click();await add(page,2);
 const asked:string[]=[],back=async(yes:boolean)=>{page.once('dialog',d=>{asked.push(d.message());void(yes?d.accept():d.dismiss());});await button(page,'Tất cả giọng').click();};
 await back(false);await expect.poll(()=>asked.length).toBe(1);await expect(rows(page),'both are still there').toHaveCount(2);
 await back(true);await expect(page.locator('#voices-title')).toBeVisible();expect(asked).toEqual(Array(2).fill('Phần nâng cấp giọng Mẹ chưa được lưu và sẽ bị bỏ. Tiếp tục?'));
});
test('recordings added to a voice are not left behind for a new voice without a question',async({page})=>{
 await page.addInitScript(()=>{(window as any).__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();await button(page,'Nâng cấp giọng').click();await add(page,2);
 await page.getByRole('navigation').getByRole('button',{name:'Đọc'}).click();
 const asked:string[]=[],another=async(yes:boolean)=>{page.once('dialog',d=>{asked.push(d.message());void(yes?d.accept():d.dismiss());});await button(page,'Tất cả giọng').click();await page.getByRole('button',{name:/^Thêm giọng|^Tạo giọng/}).click();await expect.poll(()=>asked.length).toBeGreaterThan(0);};
 await another(false);await page.keyboard.press('Escape');await button(page,'Giọng').click();await expect(rows(page),'both are still there').toHaveCount(2);
 await page.getByRole('navigation').getByRole('button',{name:'Đọc'}).click();await another(true);expect(asked).toEqual(Array(2).fill('Phần nâng cấp giọng Mẹ chưa được lưu và sẽ bị bỏ. Tiếp tục?'));
 await expect(page.locator('#maker-title')).toBeFocused();await expect(rows(page)).toHaveCount(0);
});

test('a voice there already is made better with more recordings, and can be used and the work stopped meanwhile',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null,fitted:{from:['a8'],data:'ab'.repeat(40),recordings:[{id:'a8',used:true,why:null}]}}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 const fit=page.locator('.voice-fit');await expect(fit).toContainText('Làm từ 1 bản thu.');
 await button(page,'Nâng cấp giọng').click();await expect(page.getByRole('heading',{name:'Nâng cấp giọng'})).toBeFocused();await expect(rows(page)).toHaveCount(1);await answer(page,[],0);
 await expect(button(page,'Nâng cấp giọng')).toHaveAccessibleDescription('Hãy thêm một bản thu khác của người này');
 await add(page,2);await expect(agree(page),'the new one needs the agreement too').not.toBeChecked();await answer(page,[],1);await agree(page).check();await button(page,'Nâng cấp giọng').click();
 await expect.poll(()=>calls(page,'save_voice')).toMatchObject([{voice:{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a8'],consent:true}}]);
 await expect(page.locator('.voice-fit')).toContainText('Đang chờ đến lượt nâng cấp giọng.');expect(await made(page)).toEqual([]);
 await page.evaluate(()=>{(window as any).__jobs=[{id:'j',kind:'voice_fit',project_id:null,payload:{voice_id:'me',name:'Mẹ'},status:'running',progress:.4,error:null,result:null,created_at:'',updated_at:''}];});
 await expect(fit.getByRole('progressbar')).toHaveAttribute('value','40');await expect(fit).toContainText('Bài đọc mới bằng giọng này chờ xong rồi mới tạo.');await expect(button(page,'Đọc thử'),'a trial does not wait').toBeEnabled();
 await fit.getByRole('button',{name:'Hủy'}).click();await expect.poll(()=>calls(page,'cancel_job')).toEqual([{id:'j'}]);await expect(fit).toContainText('Đã hủy nâng cấp. Vang đọc bằng giọng đang có.');await expect(button(page,'Nâng cấp giọng'),'the cancel button is gone').toBeFocused();
 await page.evaluate(()=>{const w=window as any;w.__jobs=w.__jobs.map((j:any)=>({...j,status:'failed',error:'INVALID_AUDIO: No recording of this voice can be read.'}));});
 await expect(fit).toContainText('Chưa nâng cấp được: Không bản thu nào nghe được. Hãy thêm bản thu khác. Vang đọc bằng giọng đang có.');
 await page.evaluate(()=>{(window as any).__jobs=[];});await expect(fit).toContainText('Giọng này mới dùng 1 trong 2 bản thu.');
});

test('an older voice of one long recording is made again from all of it, without another recording',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a8',consent:true,engine_voice_id:null}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 await expect(page.locator('.voice-fit')).toContainText('Có thêm bản thu của người này thì giọng giống hơn.');
 await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await button(page,'Nâng cấp giọng').click();
 await expect.poll(()=>made(page),'the same recordings again: only this button has them heard once more').toEqual([{voice_id:'me',name:'Mẹ'}]);
});

test('a voice of two recordings can go back to one, and one that waits for the voice pack says so',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a2'],consent:true,engine_voice_id:null,fit_due:true}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 await expect(page.locator('.voice-fit')).toContainText('Có gói giọng đọc thì Vang làm giọng từ bản thu của bạn.');
 // its recording would go for good: that is asked first, and "no" saves nothing
 const asks=(yes:boolean)=>page.evaluate(yes=>{const w=window as any;w.__asked=[];w.confirm=async(m:string)=>{w.__asked.push(m);return yes;};},yes);
 await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await button(page,'Bỏ bản a2.wav').click();await answer(page,[],0);
 await asks(false);await button(page,'Nâng cấp giọng').click();await expect.poll(()=>page.evaluate(()=>(window as any).__asked)).toEqual(['Bỏ 1 bản thu khỏi giọng “Mẹ”? Bản ghi âm đó cũng bị xóa khỏi Vang và không lấy lại được, trừ khi một dự án hay bản chép lời còn dùng.']);
 expect(await calls(page,'save_voice')).toEqual([]);
 await asks(true);await button(page,'Nâng cấp giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',undefined]]);
});

test('the first recording can be taken out as well, also of a made voice, and one another voice has goes without a question',async({page})=>{
 await page.addInitScript(()=>{const w=window as any,voice=(id:string,name:string,ids:string[])=>({id,name,kind:'reference',reference_asset_id:ids[0],...ids[1]&&{more_asset_ids:ids.slice(1)},consent:true,engine_voice_id:null});
  w.__voices=[{...voice('me','Mẹ',['a1','a2']),fitted:{from:['a1','a2'],data:'ab'.repeat(40),recordings:[{id:'a1',used:true,why:null},{id:'a2',used:true,why:null}]}},voice('ba','Ba',['a1'])];w.__asked=[];w.confirm=async(m:string)=>{w.__asked.push(m);return false;};});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Mẹ/}).first().click();
 await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await button(page,'Bỏ bản a1.wav').click();await answer(page,[],0);await button(page,'Nâng cấp giọng').click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a2',undefined]]);
 expect(await page.evaluate(()=>(window as any).__asked)).toEqual([]);
});

test('taking out a recording the voice did not use starts nothing, and nothing says that it does',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a2','a3'],consent:true,engine_voice_id:null,fitted:{from:['a1','a2'],data:'ab'.repeat(40),recordings:[{id:'a1',used:true,why:null},{id:'a2',used:true,why:null},{id:'a3',used:false,why:'other'}]}}];w.confirm=async()=>true;});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Mẹ/}).first().click();
 const without=async(id:string)=>{await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await button(page,`Bỏ bản ${id}.wav`).click();await answer(page,[],0);await button(page,'Nâng cấp giọng').click();},says=(text:string)=>expect(page.getByRole('status').filter({hasText:text})).toBeVisible();
 await without('a3');await says('Đã lưu giọng Mẹ.');await without('a2');await says('Đang nâng cấp giọng Mẹ.');
});

test('a recording deleted with a voice leaves the new voice that waits half made, too',async({page})=>{
 for(const gone of ['taken out','deleted with its voice']){
  await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a2'],consent:true,engine_voice_id:null}];w.confirm=async()=>true;});
  await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();const fresh=page.getByRole('button',{name:/^Tạo giọng/}),back=button(page,'Tất cả giọng');
  await fresh.click();await button(page,'Chọn tệp có sẵn').click();await expect(button(page,'Thêm bản thu')).toBeVisible();await back.click();
  await fresh.click();await expect(button(page,'Thêm bản thu'),'it waits').toBeVisible();await back.click();
  await page.getByRole('button',{name:/^Mẹ/}).first().click();
  if(gone==='taken out'){await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await button(page,'Bỏ bản a1.wav').click();await answer(page,[],0);await button(page,'Nâng cấp giọng').click();await expect.poll(async()=>(await calls(page,'save_voice')).length).toBe(1);}
  else{await button(page,'Xóa giọng Mẹ').click();await expect.poll(async()=>(await calls(page,'delete_voice')).length).toBe(1);}
  await fresh.click();await expect(button(page,'Chọn tệp có sẵn'),gone).toBeVisible();await expect(button(page,'Thêm bản thu')).toHaveCount(0);
 }
});

test('after the upgrade a trial sentence is read anew, not played from before',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',consent:true,engine_voice_id:null}];
  w.__jobs=[{id:'j',kind:'voice_fit',project_id:null,payload:{voice_id:'me',name:'Mẹ'},status:'running',progress:.9,error:null,result:null,created_at:'',updated_at:''}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/^Mẹ/}).first().click();
 const trial=page.locator('.trial'),stop=()=>trial.getByRole('button',{name:'Dừng',exact:true}).click(),reads=async()=>(await calls(page,'read_speak')).length;
 await button(page,'Đọc thử').click();await stop();await button(page,'Đọc thử').click();await stop();expect(await reads(),'the same voice: the sound is still there').toBe(1);
 await page.evaluate(()=>{const w=window as any;w.__voices=[{...w.__voices[0],fitted:{from:['a1'],data:'cd'.repeat(40),recordings:[{id:'a1',used:true,why:null}]}}];w.__jobs=w.__jobs.map((j:any)=>({...j,status:'succeeded'}));});
 await expect(page.locator('.voice-fit')).toContainText('Làm từ 1 bản thu.');
 await button(page,'Đọc thử').click();await expect.poll(reads).toBe(2);
});

test('a made voice says how many recordings it comes from',async({page})=>{
 await page.addInitScript(()=>{const w=window as any,row=(id:string,why:string|null=null)=>({id,used:!why,why});w.__voices=[{id:'me',name:'Mẹ',kind:'reference',reference_asset_id:'a1',more_asset_ids:['a2','a3','a4'],consent:true,engine_voice_id:null,fitted:{from:['a1','a2','a3'],data:'ab'.repeat(40),recordings:[row('a1'),row('a2'),row('a3'),row('a4','other')]}}];});
 await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await page.getByRole('button',{name:/Mẹ/}).first().click();
 await expect(page.locator('.voice-fit')).toContainText('Làm từ 3 bản thu, bỏ 1 bản nghe như người khác.');
 await button(page,'Nâng cấp giọng').click();await answer(page,[],0);await expect(rows(page).nth(3)).toContainText('Giọng này không dùng bản này: nghe như người khác.');await expect(rows(page).nth(2)).not.toContainText('không dùng');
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
 await expect.poll(async()=>(await calls(page,'match_recordings')).at(-1),'the one that is left is checked, which ends the comparison').toEqual({assetIds:['a1']});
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
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.reference_asset_id,a.voice.more_asset_ids])).toEqual([['a1',['a2']]]);expect((await calls(page,'match_recordings')).filter((a:any)=>a.assetIds.length>1),'comparing needs the pack').toEqual([]);
});

test('several files picked at once are the recordings of one voice, and the cleaned sample is that of the one it reads from',async({page})=>{
 await open(page);await page.evaluate(()=>{(window as any).__files=Array.from({length:21},(_,i)=>`C:\\${i}.m4a`);});await button(page,'Chọn tệp có sẵn').click();
 await expect(rows(page)).toHaveCount(20);await expect(page.getByText('Một giọng nhận nhiều nhất 20 bản thu, phần còn lại được bỏ qua.').first()).toBeVisible();await expect(page.getByLabel('Tên giọng')).toHaveValue('bản a1');
 expect(await calls(page,'enqueue_job'),'nothing is cleaned before the comparison has named the one').toEqual([]);await answer(page,[],3);
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map((a:any)=>[a.kind,a.payload.asset_id])).toEqual([['clone_preview','a4']]);
});

const QUIET='Bản thu này rất nhỏ, hãy nói gần micrô hơn rồi thu lại hoặc chọn tệp khác.',NOISY='Bản thu này có nhiều tiếng ồn, hãy thu lại ở nơi yên tĩnh hơn hoặc chọn tệp khác.',CLIPPED='Bản thu này bị rè vì tiếng quá to, hãy giảm âm lượng micrô rồi thu lại hoặc chọn tệp khác.',SHORT='Bản thu này có dưới 3 giây tiếng nói, hãy dùng bản từ 5 giây trở lên.',SILENT='Không nghe thấy tiếng nói trong bản thu này, hãy thu lại hoặc chọn tệp khác.';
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
 await answer(page,[],1,[],['clipped']);await expect(rows(page).nth(0)).toContainText(CLIPPED);await expect(line).toHaveText('1 bản thu bị rè.');
 await add(page,3);await answer(page,[],2,[],[null,'noisy',null]);await expect(rows(page).nth(1)).toContainText(NOISY);await expect(line).toHaveText('1 bản thu có nhiều tiếng ồn.');
 await expect(said(page),'once is enough').toHaveText('');
 await add(page,4);await answer(page,[1],0,[],['quiet','quiet',null,null]);
 await expect(rows(page).nth(0),'the one it reads from can be a bad one').toContainText(QUIET);
 await expect(rows(page).nth(1)).toContainText('Nghe không giống');await expect(rows(page).nth(1)).toContainText(QUIET);await expect(line).toHaveText('1 bản thu nghe không giống các bản kia. 2 bản thu rất nhỏ.');
});
