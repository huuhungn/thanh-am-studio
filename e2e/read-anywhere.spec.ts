import {test,expect,type Page} from '@playwright/test';
import {readingRests} from '../src/reading';
// As the app starts WebView2 (browser_args in lib.rs): sound without a click first.
test.use({launchOptions:{args:['--autoplay-policy=no-user-gesture-required']}});
// The host as the reader window and the settings see it: the test sets the selected text and how the reading goes, and can fire window events.
const mock=(o:{text?:string|null;fail?:string;seconds?:number;settings?:any;active?:boolean;label?:string;project?:boolean;refused?:boolean;stays?:boolean;bits?:number})=>{
 const w=window as any,calls:any[]=[],callbacks:any[]=[];w.isTauri=true;w.__calls=calls;w.__text=o.text??null;let settings:any={dictionary:{TTS:'tê tê ét'},...o.settings};
 // Only the newest listener: the mock never drops one the page has removed.
 w.__fire=(event:string,payload:any)=>callbacks[calls.filter(c=>c.cmd==='plugin:event|listen'&&c.args.event===event).at(-1)?.args.handler]?.({event,id:1,payload});
 const wav=(s:number,lead=0,tail=0)=>{const n=Math.round(8000*s),v=new DataView(new ArrayBuffer(44+n*2)),str=(at:number,t:string)=>[...t].forEach((c,i)=>v.setUint8(at+i,c.charCodeAt(0)));str(0,'RIFF');v.setUint32(4,36+n*2,true);str(8,'WAVEfmt ');v.setUint32(16,16,true);v.setUint16(20,1,true);v.setUint16(22,1,true);v.setUint32(24,8000,true);v.setUint32(28,16000,true);v.setUint16(32,2,true);v.setUint16(34,16,true);str(36,'data');v.setUint32(40,n*2,true);for(let i=8000*lead;i<n-8000*tail;i++)v.setInt16(44+i*2,i&1?8000:-8000,true);return v.buffer;};
 const seg={id:'1',text:'Xin chào.',normalized_text:'Xin chào.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0},label=o.label??'reader';
 let project:any={id:'p1',name:'Bài',updated_at:new Date().toISOString(),revision:1,segments:[seg],transcript:[],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(cb:any)=>callbacks.push(cb)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label},currentWebview:{label,windowLabel:label}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'read_take':if(w.__waiting)throw 'NOT_ASKED';if(o.fail==='CLIPBOARD_KEPT')throw o.fail;return w.__text;case 'read_active':return o.active??true;
   case 'read_speak':if(o.fail)throw o.fail;{let index=0;const say=(message:ArrayBuffer)=>callbacks[args.onAudio.id]({index:index++,message}),bits=o.bits??1;for(const _ of args.texts){for(let b=0;b<bits;b++)say(wav((o.seconds??.4)/bits,b?0:.05,b<bits-1?0:.1));say(new ArrayBuffer(0));}return null;}
   case 'list_jobs':case 'list_models':return [];case 'list_voices':return [{id:'Ngọc Linh',name:'Ngọc Linh',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'Ngọc Linh'}];
   case 'list_projects':return o.project?[project]:[];case 'load_project':return project;case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
   case 'get_settings':return settings;case 'save_settings':settings={...settings,...args.settings};if(o.refused)throw 'AUTOSTART: Access is denied. (os error 5)';return settings;
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:'',reader_stays:!!o.stays};default:return null;}}};
};
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const reader=async(page:Page,o:Parameters<typeof mock>[0])=>{await page.setViewportSize({width:460,height:84});await page.addInitScript(mock,o);await page.goto('/reader.html');};

test('reads the selected text with the last voice, shows the words being said and closes when it is done',async({page})=>{
 await page.addInitScript(()=>localStorage.setItem('thanh-am-voice','Ngọc Linh'));
 await reader(page,{text:'Câu đầu. '+'Đây là một câu khá dài để đầy phần thứ nhất. '.repeat(3)+'\nTTS ở cuối.'});
 await expect(page.locator('.reader p')).toHaveText(/^Câu đầu\./);await expect(page.getByRole('button',{name:'Tạm dừng'})).toBeVisible();
 await expect(page.locator('.reader p')).toHaveText('TTS ở cuối.');
 const [ask]=await calls(page,'read_speak');expect(ask.voiceId).toBe('Ngọc Linh');expect(ask.texts.at(-1)).toContain('tê tê ét');
 await expect.poll(()=>calls(page,'read_close')).toEqual([{openMain:false}]);expect((await calls(page,'read_done')).length).toBe(1);
 expect(await calls(page,'read_place')).toEqual([{scale:1}]);
});
test('a part that comes in bits sounds as one, and the quiet at its ends counts in the rest before the next part',async({page})=>{
 await page.addInitScript(()=>{const w=window as any;w.__starts=[];const start=AudioBufferSourceNode.prototype.start;AudioBufferSourceNode.prototype.start=function(at=0){w.__starts.push([at,this.buffer!.duration,this.context.sampleRate]);return start.call(this,at);};});
 await reader(page,{seconds:.6,bits:3,text:'Một câu khá dài để không gộp vào phần đầu tiên của bài đọc này. '.repeat(4)});
 const rest=readingRests('Một câu khá dài để không gộp vào phần đầu tiên của bài đọc này. '.repeat(4))[0];expect(rest).toBeGreaterThan(.2);
 const starts=()=>page.evaluate(()=>(window as any).__starts as number[][]);await expect.poll(async()=>(await starts()).length).toBeGreaterThanOrEqual(6);
 const s=await starts(),pause=(i:number)=>s[i][0]-s[i-1][0]-s[i-1][1];expect(s[0][2]).toBe(48000);
 for(const i of [1,2,4,5])expect(Math.abs(pause(i))).toBeLessThan(1e-6);expect(pause(3)).toBeCloseTo(rest-.05-.1,2);
});
test('asks for a long text in batches, not all at once',async({page})=>{
 await reader(page,{seconds:3,text:Array.from({length:24},(_,i)=>`Đoạn số ${i} ${'dài '.repeat(30)}`).join('\n')});
 await expect(page.locator('.reader p')).toContainText('Đoạn số 0');expect((await calls(page,'read_speak')).map((a:any)=>a.texts.length)).toEqual([8]);
 // The next ones when 20 of the 27 or so seconds are left, and then none for as long again.
 await expect.poll(async()=>(await calls(page,'read_speak')).length,{timeout:15000}).toBe(2);await page.waitForTimeout(2000);expect(await calls(page,'read_speak')).toHaveLength(2);
});
test('does not ask for more while the sound it got is still being decoded',async({page})=>{
 await page.addInitScript(()=>{const decode=BaseAudioContext.prototype.decodeAudioData;BaseAudioContext.prototype.decodeAudioData=async function(wav:ArrayBuffer){await new Promise(r=>setTimeout(r,120));return decode.call(this,wav);};});
 await reader(page,{seconds:3,text:Array.from({length:24},(_,i)=>`Đoạn số ${i} ${'dài '.repeat(30)}`).join('\n')});
 await expect(page.locator('.reader p')).toContainText('Đoạn số 0');await page.waitForTimeout(1500);expect((await calls(page,'read_speak')).map((a:any)=>a.texts.length)).toEqual([8]);
});
test('short lines go together, so the voice does not wait for the next batch',async({page})=>{
 await reader(page,{seconds:.3,text:Array.from({length:60},(_,i)=>`Mục ${i}`).join('\n')});await expect(page.locator('.reader p')).toHaveText('Mục 1');
 expect((await calls(page,'read_speak')).map((a:any)=>a.texts.length)).toEqual([60]);
});
test('pauses and goes on, and a new press reads the new text',async({page})=>{
 await reader(page,{seconds:3,text:'Một.\nHai.\nBa.'});await expect(page.locator('.reader p')).toHaveText('Một.');
 await page.getByRole('button',{name:'Tạm dừng'}).click();await page.waitForTimeout(3500);await expect(page.locator('.reader p')).toHaveText('Một.');
 await page.getByRole('button',{name:'Đọc tiếp'}).click();await expect(page.locator('.reader p')).toHaveText('Hai.');
 await page.evaluate(()=>{(window as any).__text='Khác hẳn.';(window as any).__fire('read',null);});await expect(page.locator('.reader p')).toHaveText('Khác hẳn.');
 await page.waitForTimeout(400);await page.getByRole('button',{name:'Đóng'}).click();expect((await calls(page,'read_close')).length).toBeGreaterThan(0);
});
test('a window made before the press waits in silence, and again once it is put away',async({page})=>{
 await page.addInitScript(()=>{(window as any).__waiting=true;});await reader(page,{seconds:3,text:'Một câu để nghe.'});const line=page.locator('.reader p');
 const press=(waiting:boolean)=>page.evaluate(on=>{const w=window as any;w.__waiting=on;w.__fire('read');},waiting);
 await expect.poll(async()=>(await calls(page,'read_take')).length).toBe(1);await expect(line).toHaveText('Đang lấy chữ…');
 // What was chosen in Vang meanwhile counts: the voice and the theme.
 await page.evaluate(()=>{localStorage.setItem('thanh-am-voice','Ngọc Linh');localStorage.setItem('thanh-am-theme','dark');});
 await press(false);await expect(line).toHaveText('Một câu để nghe.');expect((await calls(page,'read_speak')).map((a:any)=>a.voiceId)).toEqual(['Ngọc Linh']);await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 const placed=(await calls(page,'read_place')).length;expect(placed).toBeGreaterThanOrEqual(2);
 await press(true);await expect(line).toHaveText('Đang lấy chữ…');await expect(page.getByRole('button',{name:'Tạm dừng'})).toHaveCount(0);await page.waitForTimeout(600);
 expect(await calls(page,'read_speak')).toHaveLength(1);expect(await calls(page,'read_close')).toHaveLength(0);
});
test('says why nothing is read',async({page,browser})=>{
 await reader(page,{text:null});await expect(page.getByRole('alert')).toHaveText('Không thấy chữ nào được bôi đen.');await expect.poll(async()=>(await calls(page,'read_close')).length).toBe(1);
 const other=await (await browser.newContext()).newPage();await reader(other,{text:'Chữ.',fail:'MODEL_MISSING'});await expect(other.getByRole('alert')).toHaveText('Cần tải gói giọng đọc trước. Bấm phím lại để mở Vang.');
 await other.getByRole('button',{name:'Mở Vang'}).click();expect(await calls(other,'read_close')).toEqual([{openMain:true}]);
 await other.evaluate(()=>(window as any).__fire('read',null));await expect.poll(()=>calls(other,'read_close')).toEqual([{openMain:true},{openMain:true}]);await other.context().close();
 const kept=await (await browser.newContext()).newPage();await reader(kept,{fail:'CLIPBOARD_KEPT'});await expect(kept.getByRole('alert')).toContainText('Clipboard đang giữ');
 expect(await kept.getByRole('alert').evaluate(p=>p.scrollHeight<=p.clientHeight+1)).toBe(true);await kept.context().close();
});
test('the reader keeps its size with the longest words, in both themes',async({page})=>{
 for(const theme of ['light','dark']){
  await page.addInitScript(t=>localStorage.setItem('thanh-am-theme',t),theme);await reader(page,{seconds:20,text:'https://vi.example.org/mot-duong-dan-rat-dai/khong-co-cho-ngat/'+'a'.repeat(120)+' và phần còn lại của câu này dài thêm nữa'});
  await expect(page.getByRole('button',{name:'Tạm dừng'})).toBeVisible();
  expect(await page.evaluate(()=>({over:document.documentElement.scrollWidth>innerWidth||document.documentElement.scrollHeight>innerHeight,close:document.querySelector('[aria-label="Đóng"]')!.getBoundingClientRect().right<=innerWidth-8,ground:getComputedStyle(document.body).backgroundColor}))).toEqual({over:false,close:true,ground:'rgba(0, 0, 0, 0)'});
 }
});

const app=async(page:Page,o:Parameters<typeof mock>[0]={})=>{await page.addInitScript(mock,{label:'main',...o});await page.goto('/');};
test('the start page names the key, and not when it is off',async({page,browser})=>{
 await app(page);await expect(page.locator('.start-hotkey')).toContainText('Ctrl + Alt + G');
 const off=await (await browser.newContext()).newPage();await app(off,{settings:{hotkey:''}});await expect(off.locator('.start-links')).toBeVisible();await expect(off.locator('.start-hotkey')).toHaveCount(0);await off.context().close();
});
test('the key can be changed, refuses what other applications need, and can be turned off',async({page})=>{
 await app(page);await page.getByRole('button',{name:'Cài đặt'}).click();const box=page.locator('.read-anywhere'),key=box.getByRole('button');
 await expect(key).toHaveText('Ctrl + Alt + G');await key.click();await expect(key).toHaveText('Bấm phím mới…');
 await page.keyboard.press('Control+c');await expect(box.getByRole('alert')).toContainText('dễ trùng');await page.keyboard.press('Control+Shift+KeyR');await expect(key).toHaveText('Ctrl + Shift + R');await expect(box.getByRole('alert')).toHaveCount(0);
 await key.click();await page.keyboard.press('Escape');await expect(key).toHaveText('Ctrl + Shift + R');
 await box.getByRole('checkbox',{name:/Bôi đen chữ/}).uncheck();await expect(key).toHaveCount(0);
 expect((await calls(page,'save_settings')).map((a:any)=>a.settings.hotkey)).toEqual(['Ctrl+Shift+R','']);
});
test('starting with Windows is offered only while Vang stays in the background',async({page})=>{
 await app(page);await page.getByRole('button',{name:'Cài đặt'}).click();const box=page.locator('.read-anywhere'),start=box.getByRole('checkbox',{name:/Mở cùng Windows/}),stay=box.getByRole('checkbox',{name:/chạy cạnh đồng hồ/});
 await expect(stay).not.toBeChecked();await expect(start).toHaveCount(0);await stay.check();await expect(start).not.toBeChecked();await start.check();
 await stay.uncheck();await expect(start).toHaveCount(0);await stay.check();await expect(start).toBeChecked();
 expect((await calls(page,'save_settings')).map((a:any)=>[a.settings.background,a.settings.autostart])).toEqual([[true,undefined],[undefined,true],[false,undefined],[true,undefined]]);
});
test('the voice stays in memory when the computer has room for it, until the user says otherwise',async({page,browser})=>{
 await app(page,{stays:true});await page.getByRole('button',{name:'Cài đặt'}).click();const keep=page.locator('.read-anywhere').getByRole('checkbox',{name:/Giữ sẵn giọng đọc/});
 await expect(keep).toBeChecked();await keep.uncheck();await expect(keep).not.toBeChecked();await keep.check();
 expect((await calls(page,'save_settings')).map((a:any)=>a.settings.keep_reader)).toEqual([false,true]);
 const small=await (await browser.newContext()).newPage();await app(small);await small.getByRole('button',{name:'Cài đặt'}).click();await expect(small.locator('.read-anywhere').getByRole('checkbox',{name:/Giữ sẵn giọng đọc/})).not.toBeChecked();await small.context().close();
});
test('a start entry that Windows refuses is explained, and the boxes show what was saved',async({page})=>{
 await app(page,{refused:true});await page.getByRole('button',{name:'Cài đặt'}).click();const stay=page.locator('.read-anywhere').getByRole('checkbox',{name:/chạy cạnh đồng hồ/});
 await stay.click();await expect(page.getByRole('alert').filter({hasText:'Windows không cho đổi'})).toBeVisible();await expect(stay).toBeChecked();
});
test('a key another application holds is named as the reason',async({page})=>{
 await app(page,{active:false});await expect(page.locator('.start-links')).toBeVisible();await expect(page.locator('.start-hotkey')).toHaveCount(0);await page.getByRole('button',{name:'Cài đặt'}).click();await expect(page.locator('.read-anywhere').getByRole('alert')).toHaveText('Phím này đang được ứng dụng khác dùng. Chọn phím khác.');
});
test('closing the window only hides it when Vang stays in the background, and Quit still ends it',async({page})=>{
 await app(page,{settings:{background:true},project:true});await expect(page.locator('.start-links,.segment').first()).toBeVisible();
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));await expect.poll(async()=>(await calls(page,'plugin:window|hide')).length).toBe(1);expect(await calls(page,'plugin:window|destroy')).toEqual([]);
 await page.evaluate(()=>(window as any).__fire('quit',null));await expect.poll(async()=>(await calls(page,'plugin:window|close')).length).toBe(1);
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));await expect.poll(async()=>(await calls(page,'plugin:window|destroy')).length).toBe(1);expect((await calls(page,'plugin:window|hide')).length).toBe(1);
});
