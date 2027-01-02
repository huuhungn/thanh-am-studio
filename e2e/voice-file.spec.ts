import {test,expect,type Page} from '@playwright/test';
import {expectHeard,listen} from './heard';
// One voice as a file: saved from the voices page, and opened there into the form of a new voice. Tauri is mocked; `import_voice` answers what the test put in `__voiceFile`.
const mock=()=>{
 const w=window as any,calls:any[]=[],callbacks:any[]=[];w.isTauri=true;w.__calls=calls;w.__listeners={};
 const asset=(id:string,name=`${id}.m4a`)=>({id,path:`C:\\assets\\${id}.m4a`,name,duration_ms:null,sample_rate:null});let voices:any[]=[{id:'own1',name:'Mẹ: kể/chuyện',kind:'reference',reference_asset_id:'a9',consent:true,engine_voice_id:null},{id:'An',name:'An',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'An'}];
 w.__voiceFile={name:'Giọng bà',recordings:[asset('b1','bà kể.m4a'),asset('b2','bà hát.m4a')]};w.__save='D:\\usb\\Mẹ kể chuyện.vangvoice';w.__open='D:\\usb\\Giọng bà.vangvoice';
 HTMLMediaElement.prototype.play=()=>Promise.resolve();HTMLMediaElement.prototype.pause=()=>{};
 w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:any)=>callbacks.push(f)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':case 'list_jobs':return [];case 'get_settings':return {dictionary:{}};case 'list_voices':return structuredClone(voices);
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:event|listen':w.__listeners[args.event]=callbacks[args.handler];return 1;
   case 'plugin:dialog|save':return w.__save;case 'plugin:dialog|open':return w.__open;
   case 'export_voice':if(w.__refuse)throw w.__refuse;return null;
   case 'record_start':setTimeout(()=>callbacks[args.onLevel.id]({index:0,message:[0.3,100]}));return new Promise(r=>{w.__taken=()=>r({duration_ms:11000,problem:null,code:null});});case 'record_stop':w.__taken();return null;case 'record_audio':return new Uint8Array(44).buffer;case 'record_keep':return asset('rec','Giọng thu.wav');
   case 'import_voice':if(w.__hold)await new Promise<void>(r=>{w.__go=r;});if(args.path===w.__slow)await new Promise(r=>setTimeout(r,500));if(w.__refuse)throw w.__refuse;return structuredClone(w.__files?.[args.path]??w.__voiceFile);
   case 'import_asset':if(args.path===w.__slow)await new Promise(r=>setTimeout(r,500));return asset('mic',args.path.split('\\').pop());case 'get_asset':return asset(args.id);
   case 'match_recordings':return {recordings:args.assetIds.map(()=>({odd:false,error:null})),best:0,similarity:[]};
   case 'save_voice':voices=[args.voice,...voices];return args.voice;
   default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const set=(page:Page,values:Record<string,unknown>)=>page.evaluate(v=>{Object.assign(window,v);},values);
const button=(page:Page,name:string|RegExp)=>typeof name==='string'?page.getByRole('button',{name,exact:true}):page.getByRole('button',{name});
const drop=(page:Page,...paths:string[])=>page.evaluate(paths=>(window as any).__listeners['tauri://drag-drop']({event:'tauri://drag-drop',id:1,payload:{type:'drop',paths,position:{x:1,y:1}}}),paths);
const voices=async(page:Page)=>{await page.addInitScript(mock);await page.goto('/');await button(page,'Giọng').click();await expect(button(page,'Mở tệp giọng')).toBeEnabled();};
const rows=(page:Page)=>page.getByRole('list',{name:'Các bản thu'}).getByRole('listitem');
const consent=(page:Page)=>page.getByRole('checkbox',{name:/^Tôi có quyền/});
const maker=(page:Page)=>page.getByRole('heading',{level:1,name:'Tạo giọng'});
const own=(page:Page)=>button(page,/^Mẹ: kể/).click();
const file=(name:string,...ids:string[])=>({name,recordings:ids.map(id=>({id,path:`C:\\assets\\${id}.m4a`,name:`${id}.m4a`,duration_ms:null,sample_rate:null}))});
/** Answers the next question and gives what it said. */
const answer=(page:Page,yes:boolean)=>new Promise<string>(r=>page.once('dialog',async d=>{r(d.message());await (yes?d.accept():d.dismiss());}));

test('a voice of one\'s own is saved as a file, with a word about whom to give it to',async({page})=>{
 await listen(page);await voices(page);await button(page,/^An/).click();await expect(button(page,'Lưu ra tệp'),'a built-in voice is on every computer').toHaveCount(0);
 await own(page);const save=button(page,'Lưu ra tệp');await save.focus();await page.keyboard.press('Enter');
 await expect.poll(()=>calls(page,'export_voice')).toEqual([{id:'own1',path:'D:\\usb\\Mẹ kể chuyện.vangvoice'}]);
 expect(await calls(page,'plugin:dialog|save')).toMatchObject([{options:{defaultPath:'Mẹ kể chuyện.vangvoice',filters:[{extensions:['vangvoice']}]}}]);
 await expect(page.getByRole('main').getByText('Đã lưu Mẹ kể chuyện.vangvoice')).toBeVisible();await expect(page.getByRole('main').getByText('Chỉ đưa cho người bạn tin.')).toBeVisible();
 await expectHeard(page,'Đã lưu Mẹ kể chuyện.vangvoice');await expectHeard(page,'Chỉ đưa cho người bạn tin.');
 await button(page,'Chép lời').click();await expect(page.getByRole('main').getByText('Chỉ đưa cho người bạn tin.'),'it was said where it was done').toHaveCount(0);
});
test('a cancelled or failed save says nothing of a saved file',async({page})=>{
 await voices(page);await own(page);await set(page,{__save:null});await button(page,'Lưu ra tệp').click();await expect(button(page,'Lưu ra tệp')).toBeEnabled();expect(await calls(page,'export_voice')).toEqual([]);
 await set(page,{__save:'D:\\x.vangvoice',__refuse:'VOICE_FILE_TOO_LARGE'});await button(page,'Lưu ra tệp').click();await expect(page.getByRole('alert')).toContainText('vượt 500 MB');
 await expect(page.getByText(/^Đã lưu/)).toHaveCount(0);await expect(page.getByRole('main').getByText('Chỉ đưa cho người bạn tin.')).toHaveCount(0);
});
test('a voice file fills the form and only the user saves it, by keyboard alone',async({page})=>{
 await voices(page);await button(page,'Mở tệp giọng').focus();await page.keyboard.press('Enter');
 await expect(maker(page)).toBeFocused();expect(await calls(page,'import_voice')).toEqual([{path:'D:\\usb\\Giọng bà.vangvoice'}]);expect(await calls(page,'import_asset')).toEqual([]);
 await expect(page.getByLabel('Tên giọng')).toHaveValue('Giọng bà');await expect(rows(page)).toHaveText([/bà kể\.m4a/,/bà hát\.m4a/]);expect(await calls(page,'match_recordings')).toEqual([{assetIds:['b1','b2']}]);
 await expect(consent(page)).not.toBeChecked();await expect(button(page,'Thêm giọng')).toHaveAttribute('aria-disabled','true');await button(page,'Thêm giọng').focus();await page.keyboard.press('Enter');expect(await calls(page,'save_voice')).toEqual([]);
 await consent(page).focus();await page.keyboard.press('Space');await button(page,'Thêm giọng').focus();await page.keyboard.press('Enter');
 await expect.poll(()=>calls(page,'save_voice')).toEqual([{voice:{id:expect.any(String),name:'Giọng bà',kind:'reference',engine_voice_id:null,reference_asset_id:'b1',more_asset_ids:['b2'],consent:true}}]);
 await expect(page.getByRole('main').getByText('Đã thêm giọng Giọng bà.')).toBeVisible();
});
test('a voice file dropped on any page opens the same form, one at a time',async({page})=>{
 await voices(page);await button(page,'Chép lời').click();await drop(page,'C:\\a.vangvoice','C:\\b.vangvoice');await expect(page.getByRole('alert')).toContainText('Mỗi lần chỉ mở được một tệp giọng.');expect(await calls(page,'import_voice')).toEqual([]);
 await set(page,{__voiceFile:{name:'Một',recordings:[{id:'b1',path:'C:\\assets\\b1.m4a',name:'một.m4a',duration_ms:null,sample_rate:null}]}});
 await drop(page,'C:\\A.VANGVOICE');await expect(maker(page)).toBeVisible();await expect(page.getByLabel('Tên giọng')).toHaveValue('Một');await expect(page.getByText('một.m4a')).toBeVisible();await expect(rows(page)).toHaveCount(0);
 expect(await calls(page,'enqueue_job'),'cleaned like any sample, not transcribed').toMatchObject([{kind:'clone_preview',payload:{asset_id:'b1'}}]);
});
test('a voice that is there already is named and no form opens; a damaged or newer file says so',async({page})=>{
 await listen(page);await voices(page);const voice={id:'own1',name:'Mẹ: kể/chuyện',kind:'reference',reference_asset_id:'a9',consent:true,engine_voice_id:null};
 for(const [restored,said] of [[false,'Giọng này đã có trong Vang, tên là “Mẹ: kể/chuyện”.'],[true,'Đã lấy lại bản ghi âm của giọng “Mẹ: kể/chuyện” từ tệp này.']] as const){await set(page,{__voiceFile:{voice,restored}});
  await button(page,'Mở tệp giọng').click();await expect(page.getByRole('main').getByText(said)).toBeVisible();await expectHeard(page,said);await expect(maker(page)).toHaveCount(0);}
 for(const [code,said] of [['INVALID_VOICE_FILE','tệp đã hỏng hoặc không phải tệp giọng của Vang'],['VOICE_FILE_NEWER','do một bản Vang mới hơn tạo ra'],
  ['There is not enough space on the disk. (os error 112)','Ổ đĩa đã đầy. Hãy dọn bớt rồi thử lại.'],['i/o error: There is not enough space on the disk. (os error 112)','Ổ đĩa đã đầy.'],['The system cannot find the file specified. (os error 2)','Không tìm thấy tệp hoặc thư mục'],['The system cannot find the path specified. (os error 3)','ổ đĩa đã được rút ra'],['The device is not ready. (os error 21)','ổ đĩa đã được rút ra']]){
  await set(page,{__refuse:code});await button(page,'Mở tệp giọng').click();await expect(page.getByRole('alert')).toContainText(said);await expect(maker(page)).toHaveCount(0);}
});
test('a voice file takes the place of a voice that is not saved yet, never mixes with it, and asks first',async({page})=>{
 const name=page.getByLabel('Tên giọng');await voices(page);await drop(page,'C:\\thu.m4a');await name.fill('Giọng dì');await consent(page).check();
 let asked=answer(page,false);await drop(page,'C:\\a.vangvoice');expect(await asked).toBe('Giọng đang tạo chưa được lưu và sẽ được thay bằng giọng trong tệp này. Tiếp tục?');
 await expect(name).toHaveValue('Giọng dì');await expect(consent(page)).toBeChecked();await expect(page.getByText('thu.m4a')).toBeVisible();expect(await calls(page,'import_voice'),'nothing is taken in after a no').toEqual([]);
 await set(page,{__refuse:'INVALID_VOICE_FILE'});asked=answer(page,true);await drop(page,'C:\\a.vangvoice');await asked;await expect(page.getByRole('alert')).toContainText('tệp đã hỏng');await expect(name,'a file that cannot be opened replaces nothing').toHaveValue('Giọng dì');await set(page,{__refuse:null});
 asked=answer(page,true);await drop(page,'C:\\a.vangvoice');await asked;await expect(name).toHaveValue('Giọng bà');await expect(rows(page)).toHaveText([/bà kể/,/bà hát/]);await expect(consent(page),'the agreement was for the other voice').not.toBeChecked();
 // The same for a form that was left for the list, or for another page.
 await button(page,'Tất cả giọng').click();await set(page,{__voiceFile:file('Giọng ông','o1','o2')});asked=answer(page,true);await button(page,'Mở tệp giọng').click();await asked;await expect(name).toHaveValue('Giọng ông');await expect(rows(page)).toHaveText([/o1/,/o2/]);
 await button(page,'Chép lời').click();asked=answer(page,false);await drop(page,'C:\\a.vangvoice');await asked;await expect(maker(page),'a no leaves the page as well').toHaveCount(0);
 await set(page,{__voiceFile:file('Giọng dượng','d1')});asked=answer(page,true);await drop(page,'C:\\a.vangvoice');await asked;await expect(name).toHaveValue('Giọng dượng');await expect(page.getByText('d1.m4a')).toBeVisible();await expect(rows(page)).toHaveCount(0);
});
test('a recording made while a voice file is still being read is not lost to it without a question',async({page})=>{
 await voices(page);await button(page,/^Tạo giọng/).click();await button(page,'Thu giọng').click();await button(page,'Bắt đầu thu').click();await button(page,'Dừng thu').click();
 await set(page,{__hold:true});await drop(page,'C:\\a.vangvoice');await expect.poll(()=>page.evaluate(()=>!!(window as any).__go)).toBe(true);
 await button(page,'Dùng bản thu này').click();await expect(page.getByText('Giọng thu.wav')).toBeVisible();
 const asked=answer(page,false);await page.evaluate(()=>(window as any).__go());await asked;await expect(page.getByText('Giọng thu.wav')).toBeVisible();await expect(rows(page)).toHaveCount(0);
});
test('a name alone is no voice yet: a voice file brings its own without a question',async({page})=>{
 await voices(page);await page.locator('.voice-new').click();await page.getByLabel('Tên giọng').fill('Giọng dì');await drop(page,'C:\\a.vangvoice');await expect(page.getByLabel('Tên giọng')).toHaveValue('Giọng bà');await expect(rows(page)).toHaveCount(2);
});
for(const first of ['C:\\ông.vangvoice','C:\\thu.m4a'])test(`of two files dropped one right after the other, ${first.slice(3)} and a voice file, the last one is the voice`,async({page})=>{
 await voices(page);await set(page,{__slow:first,__files:{'C:\\ông.vangvoice':file('Giọng ông','o1','o2')}});const asked=answer(page,true);
 await drop(page,first);await drop(page,'C:\\bà.vangvoice');expect(await asked).toContain('chưa được lưu');await expect(page.getByLabel('Tên giọng')).toHaveValue('Giọng bà');await expect(rows(page)).toHaveText([/bà kể/,/bà hát/]);
});
test('the page with its new actions stays inside a narrow window, in the dark too',async({page})=>{
 for(const scheme of ['light','dark'] as const){await page.emulateMedia({colorScheme:scheme,reducedMotion:'reduce'});await voices(page);await own(page);
  for(const width of [1280,360]){await page.setViewportSize({width,height:800});await expect(button(page,'Mở tệp giọng')).toBeVisible();await expect(button(page,'Lưu ra tệp')).toBeVisible();
   expect(await page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth),`${scheme} ${width} px`).toBeLessThanOrEqual(0);
   const tops=await page.locator('.stage-actions>button').evaluateAll(b=>b.map(x=>{const r=x.getBoundingClientRect();return Math.round(r.top+r.height/2);}));expect(Math.max(...tops)-Math.min(...tops),'the actions of a voice stay on one line').toBeLessThanOrEqual(1);}
  await page.setViewportSize({width:1280,height:800});}
});
