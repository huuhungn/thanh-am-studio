import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
const version=JSON.parse(readFileSync('package.json','utf8')).version;
// "Thu giọng" in the add-voice form. Tauri is mocked as in clone-preview.spec.ts and no microphone is involved: `record_start` stays open until the test
// answers it, and levels are sent over its channel by hand.
const mock=()=>{
 const w=window as any,calls:any[]=[],jobs:any[]=[],callbacks:any[]=[];let sent=0;w.isTauri=true;w.__calls=calls;w.__jobs=jobs;w.__played=[];w.__paused=0;
 HTMLMediaElement.prototype.play=function(){w.__played.push(this.src);return Promise.resolve();};HTMLMediaElement.prototype.pause=function(){w.__paused++;};
 w.__level=(level:number,ms:number,index=sent++)=>callbacks[w.__channel]({index,message:{level,ms}});
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:any)=>callbacks.push(f)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:cmd==='record_start'?{}:args});switch(cmd){
   case 'list_projects':case 'list_voices':return [];case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'list_jobs':return structuredClone([...jobs].reverse());
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return 'C:\\mẫu giọng.wav';
   case 'import_asset':return {id:'a1',path:'C:\\assets\\a1.wav',name:'mẫu giọng.wav',duration_ms:null,sample_rate:null};
   case 'enqueue_job':{const job={id:'j'+(jobs.length+1),kind:args.kind,project_id:args.projectId,payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:new Date().toISOString(),updated_at:new Date().toISOString()};jobs.push(job);return job;}
   case 'record_start':sent=0;w.__channel=args.onLevel.id;return new Promise(r=>{w.__answer=(problem:string|null,duration_ms=11000,code:string|null=null)=>r({duration_ms,problem,code});});
   case 'record_audio':return new Uint8Array(44).buffer;
   case 'record_keep':return {id:'rec1',path:'C:\\assets\\rec1.wav',name:'Giọng thu 01-01 14h05.wav',duration_ms:null,sample_rate:null};
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const recorded=(page:Page)=>page.evaluate(()=>(window as any).__calls.map((x:any)=>x.cmd).filter((c:string)=>c.startsWith('record_')));
const level=(page:Page,value:number,ms:number)=>page.evaluate(([v,m])=>(window as any).__level(v,m),[value,ms]);
const answer=(page:Page,problem:string|null,ms=11000,code:string|null=null)=>page.evaluate(([p,m,c])=>(window as any).__answer(p,m,c),[problem,ms,code] as const);
const button=(page:Page,name:string)=>page.getByRole('button',{name,exact:true});
const panel=(page:Page)=>page.getByRole('group',{name:'Thu giọng'});
const open=async(page:Page)=>{await page.addInitScript(mock);await page.goto('/');await button(page,'Cài đặt').click();await page.getByText('Thư viện giọng',{exact:true}).click();await button(page,'Thu giọng').click();await expect(panel(page)).toBeVisible();};
const start=async(page:Page)=>{await button(page,'Bắt đầu thu').click();await level(page,0.3,100);await expect(button(page,'Dừng thu')).toBeVisible();};

test('a recording becomes the sample and goes the way of a picked file: cleaned, agreed to, named, saved',async({page})=>{
 await open(page);
 await expect(panel(page).getByText('Buổi sáng, mẹ tôi mở cửa sổ',{exact:false})).toBeVisible();expect(await recorded(page),'the open form does not touch the microphone').toEqual([]);
 await button(page,'Bắt đầu thu').click();
 const waiting=button(page,'Bắt đầu thu');await expect(waiting).toHaveAccessibleDescription('Đang mở micrô…');await expect(panel(page).getByRole('status')).toHaveText('Đang mở micrô…');
 await waiting.click({force:true});expect(await recorded(page),'one microphone at a time').toEqual(['record_start']);
 await level(page,0.3,7200);await expect(panel(page).getByRole('status')).toHaveText('Đang thu.');await expect(panel(page).getByRole('timer')).toHaveText('0:07 / 0:30');
 await expect(panel(page).getByRole('meter',{name:'Độ to'})).toHaveAttribute('aria-valuetext','Vừa');
 await button(page,'Dừng thu').click();expect(await recorded(page)).toEqual(['record_start','record_stop']);await answer(page,null);
 await expect(panel(page).getByRole('status')).toHaveText('Nghe rõ. Bạn nghe lại thử rồi bấm Dùng bản thu này.');await expect(panel(page).getByRole('timer')).toHaveText('0:11');
 await button(page,'Nghe lại').click();await expect.poll(()=>page.evaluate(()=>(window as any).__played)).toEqual([expect.stringMatching(/^blob:/)]);
 await button(page,'Dừng nghe').click();await expect(button(page,'Nghe lại')).toBeVisible();
 await button(page,'Dùng bản thu này').click();
 await expect(panel(page)).toHaveCount(0);await expect(button(page,'Giọng thu 01-01 14h05.wav')).toBeVisible();await expect(button(page,'Thu giọng')).toBeFocused();
 await button(page,'Nghe mẫu đã làm sạch').click();
 await expect.poll(()=>calls(page,'enqueue_job')).toEqual([{kind:'clone_preview',projectId:null,payload:{asset_id:'rec1',name:'Giọng thu 01-01 14h05.wav',version}}]);
 const add=button(page,'Thêm giọng');await page.getByLabel('Tên giọng').fill('Giọng của tôi');await expect(add).toBeDisabled();
 await page.getByRole('checkbox',{name:'Tôi có quyền dùng giọng trong tệp này.'}).check();await add.click();
 await expect.poll(async()=>(await calls(page,'save_voice')).map((a:any)=>[a.voice.name,a.voice.kind,a.voice.reference_asset_id,a.voice.consent])).toEqual([['Giọng của tôi','reference','rec1',true]]);
 expect(await calls(page,'import_asset')).toEqual([]);
});

for(const [problem,text,settings] of [
 ['none','Máy chưa có micrô nào.',false],['blocked','Windows đang chặn micrô.',true],['busy','Một ứng dụng khác đang giữ micrô.',false],['lost','Micrô vừa bị ngắt nên bản thu không còn.',false],
 ['failed','Không mở được micrô.',false],['hidden','Đã bỏ bản thu vì cửa sổ Vang bị ẩn',false],['silent','Không nghe thấy gì.',true],['short','Bản thu quá ngắn.',false]] as const)
 test(`without a usable recording the form says why and offers another try: ${problem}`,async({page})=>{
  await open(page);await button(page,'Bắt đầu thu').click();await answer(page,problem,0,'8889000F');
  const status=panel(page).getByRole('status');await expect(status).toContainText(text);
  if(problem==='failed')await expect(status).toContainText('(Mã 8889000F)');else await expect(status).not.toContainText('Mã'); // for a report, only where the text cannot say more
  await expect(button(page,'Dùng bản thu này')).toHaveCount(0);await expect(button(page,'Thu lại')).toBeFocused();
  await expect(button(page,'Mở cài đặt micrô')).toHaveCount(settings?1:0);
  if(settings){await button(page,'Mở cài đặt micrô').click();expect(await calls(page,'open_mic_settings')).toHaveLength(1);}
  await button(page,'Thu lại').click();await level(page,0.3,100);await expect(status).toHaveText('Đang thu.');
 });

test('a form closed while the recording is being saved does not take it',async({page})=>{
 await open(page);await start(page);await button(page,'Dừng thu').click();await answer(page,null);
 await page.evaluate(()=>{const t=(window as any).__TAURI_INTERNALS__,invoke=t.invoke;t.invoke=(cmd:string,args:any)=>cmd==='record_keep'?new Promise(r=>{(window as any).__kept=async()=>r(await invoke(cmd,args));}):invoke(cmd,args);});
 await button(page,'Dùng bản thu này').click();await button(page,'Đóng').click();await expect(panel(page)).toHaveCount(0);
 await page.evaluate(()=>(window as any).__kept());await page.waitForTimeout(200);await expect(button(page,'Chọn tệp mẫu')).toBeVisible();await expect(button(page,'Giọng thu 01-01 14h05.wav')).toHaveCount(0);
});
test('a quiet or a broken recording says so and can still be used; the limit is told',async({page})=>{
 await open(page);await start(page);await answer(page,'quiet');
 const status=panel(page).getByRole('status');await expect(status).toHaveText('Tiếng hơi nhỏ. Nên ngồi gần micrô hơn rồi thu lại.');await expect(button(page,'Dùng bản thu này')).toBeVisible();
 await button(page,'Thu lại').click();await level(page,1,100);await expect(panel(page).getByRole('meter')).toHaveAttribute('aria-valuetext','Quá to');await answer(page,'clipping',30000);
 await expect(status).toHaveText('Đã dừng ở 30 giây. Tiếng to quá nên bị rè. Nên ngồi xa micrô hơn rồi thu lại.');await expect(button(page,'Dùng bản thu này')).toBeVisible();
});

test('while nothing is heard the form says so before the user has read it all',async({page})=>{
 await open(page);await button(page,'Bắt đầu thu').click();await level(page,0.001,2900);
 const status=panel(page).getByRole('status');await expect(status).toHaveText('Đang thu.');await expect(panel(page).getByRole('meter')).toHaveAttribute('aria-valuetext','Chưa có tiếng');
 await level(page,0.001,3000);await expect(status).toHaveText('Chưa nghe thấy tiếng. Xem micrô có bị tắt không.');
 await level(page,0.2,3100);await expect(status).toHaveText('Đang thu.');
 for(let i=0;i<10;i++)await level(page,0.001,3200+i*100); // a pause between the sentences
 await expect(panel(page).getByRole('meter')).toHaveAttribute('aria-valuetext','Chưa có tiếng');await expect(status).toHaveText('Đang thu.');
});

test('closing the form, the section or the page ends the recording and drops it',async({page})=>{
 await open(page);
 for(const leave of [async()=>{await button(page,'Đóng').click();await expect(button(page,'Thu giọng')).toBeFocused();},async()=>{await button(page,'Thu giọng').click();},async()=>{await page.getByText('Thư viện giọng',{exact:true}).click();},async()=>{await button(page,'Chép lời').click();}]){
  if(!await panel(page).isVisible()){if(!await button(page,'Thu giọng').isVisible()){await button(page,'Cài đặt').click();if(!await button(page,'Thu giọng').isVisible())await page.getByText('Thư viện giọng',{exact:true}).click();}await button(page,'Thu giọng').click();}
  await start(page);const before=(await calls(page,'record_drop')).length;
  await leave();await expect(panel(page)).toHaveCount(0);await expect.poll(async()=>(await calls(page,'record_drop')).length).toBe(before+1);
 }
 expect(await calls(page,'record_keep')).toEqual([]);
});

test('a microphone that opens only after the form was closed is told again to stop',async({page})=>{
 await open(page);await button(page,'Bắt đầu thu').click();await button(page,'Đóng').click();await expect.poll(async()=>(await calls(page,'record_drop')).length).toBe(1);
 await level(page,0.3,100);await expect.poll(async()=>(await calls(page,'record_drop')).length).toBe(2);
});

test('a level of a recording that was given up leaves the next one alone',async({page})=>{
 await open(page);await button(page,'Bắt đầu thu').click();await button(page,'Đóng').click();
 await page.evaluate(()=>{const w=window as any;w.__old=w.__channel;});
 await button(page,'Thu giọng').click();await start(page);const before=(await calls(page,'record_drop')).length;
 await page.evaluate(()=>{const w=window as any,now=w.__channel;w.__channel=w.__old;w.__level(0.3,100,0);w.__channel=now;});
 await page.waitForTimeout(200);expect((await calls(page,'record_drop')).length).toBe(before);await expect(button(page,'Dừng thu')).toBeVisible();
});

test('a level that arrives after the recording has ended changes nothing',async({page})=>{
 await open(page);await start(page);await answer(page,null);await expect(button(page,'Nghe lại')).toBeVisible();
 await level(page,0.3,11000);await page.waitForTimeout(200);await expect(button(page,'Dùng bản thu này')).toBeVisible();expect(await calls(page,'record_drop')).toEqual([]);
});

test('the keyboard alone records, and a second press after stopping loses nothing',async({page})=>{
 await open(page);await button(page,'Thu giọng').focus();await page.keyboard.press('Tab');await expect(button(page,'Bắt đầu thu')).toBeFocused();
 await page.keyboard.press('Enter');await level(page,0.3,100);await expect(button(page,'Dừng thu')).toBeFocused();
 await page.keyboard.press('Enter');await answer(page,null);await expect(button(page,'Nghe lại')).toBeFocused();
 await page.keyboard.press('Tab');await expect(button(page,'Thu lại')).toBeFocused();await page.keyboard.press('Enter');await level(page,0.3,100);await expect(button(page,'Dừng thu')).toBeFocused();
});

test('with reduced motion the level moves in three steps without a transition',async({page})=>{
 await page.emulateMedia({reducedMotion:'reduce'});await open(page);await start(page);
 const bar=panel(page).getByRole('meter').locator('i'),width=()=>bar.evaluate(el=>(el as HTMLElement).style.width);
 await expect.poll(width).toMatch(/^66\.6/);await level(page,0.35,200);await expect(panel(page).getByRole('timer')).toHaveText('0:00 / 0:30');expect(await width()).toMatch(/^66\.6/);
 expect(await bar.evaluate(el=>getComputedStyle(el).transitionDuration)).toMatch(/^0s/);
});

test('the form fits 420 px and its parts stay visible in forced colours',async({page})=>{
 await page.setViewportSize({width:420,height:900});await page.emulateMedia({forcedColors:'active'});await open(page);await start(page);
 for(const done of [false,true]){if(done){await answer(page,'clipping',30000);await expect(button(page,'Dùng bản thu này')).toBeVisible();}
  expect(await page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  const box=(await panel(page).boundingBox())!;for(const b of await panel(page).getByRole('button').all()){const r=(await b.boundingBox())!;expect(r.x).toBeGreaterThanOrEqual(box.x-1);expect(r.x+r.width).toBeLessThanOrEqual(box.x+box.width+1);}
  if(!done){const c=await panel(page).getByRole('meter').evaluate(el=>[getComputedStyle(el).backgroundColor,getComputedStyle(el.firstElementChild!).backgroundColor,getComputedStyle(el).borderTopWidth]);expect(c[0]).not.toBe(c[1]);expect(c[2]).toBe('1px');}}
});

test('the browser preview has no recorder',async({page})=>{
 await page.goto('/');await button(page,'Cài đặt').click();await page.getByText('Thư viện giọng',{exact:true}).click();await expect(button(page,'Thu giọng')).toBeDisabled();
});
