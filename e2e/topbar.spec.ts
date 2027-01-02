import {test,expect,type Page} from '@playwright/test';
// The top bar: which page is open, what the machine is doing (the queue button), and "Chỉnh", which shows the panel beside the script. The drawer itself is in queue-drawer.spec.ts,
// the clicks to every control in reachability.spec.ts. Tauri is mocked; a test puts the jobs it needs in the store before the app reads it.
test.use({storageState:{cookies:[],origins:[]}});
test.describe.configure({mode:'parallel'});
type Job={kind:string;status?:string;progress?:number;payload?:object};
type Options={jobs?:Job[];name?:string;installed?:boolean};
const mock=({jobs:first=[],name='Làng chài',installed=true}:Options)=>{
 const w=window as any,copy=(v:unknown)=>JSON.parse(JSON.stringify(v)),now='2026-12-20T05:00:00Z';w.isTauri=true;w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const seg=(n:number)=>({id:'s'+n,text:`Câu số ${n} của bài.`,normalized_text:'',voice_id:null,speaker:n%2?'Người dẫn':'Bà Tư',gap_ms:300,takes:[{id:'t'+n,asset_id:'a'+n,path:`/s${n}.wav`,duration_ms:2000,sample_rate:8000,created_at:now}],selected_take_id:'t'+n,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 let project:any={id:'p1',name,updated_at:now,revision:1,segments:[1,2,3].map(seg),transcript:[{id:'r1',start_ms:0,end_ms:2000,text:'Chào bạn.'}],dictionary:{},source_asset_id:null};
 const models=[['vieneu-v3','Giọng đọc tiếng Việt','tts',true],['whisper-small','Chép lời nhanh','stt',installed],['whisper-turbo','Whisper Large v3 Turbo','stt',false]].map(([id,name,engine,installed])=>({id,name,engine,installed,kind:'model',revision:'r1',license:'MIT',description:''}));
 w.jobs=first.map((j,i)=>({id:'j'+i,project_id:'p1',payload:{},status:'running',progress:0.4,error:null,result:null,created_at:now,updated_at:now,...j}));
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:project.revision}];case 'load_project':return copy(project);case 'save_project':project={...copy(args.project),revision:project.revision+1};return copy(project);
   case 'list_jobs':return copy(w.jobs);case 'list_models':return copy(models);case 'list_voices':return [{id:'v1',name:'Trúc Ly',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'v1'}];
   case 'get_settings':return {dictionary:{}};case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   default:return null;}}};
};
const start=async(page:Page,o:Options={},size?:[number,number])=>{if(size)await page.setViewportSize({width:size[0],height:size[1]});await page.route('**/*.wav',r=>r.fulfill({status:404}));await page.addInitScript(mock,o);await page.goto('/');};
const open=async(page:Page,o:Options={},size?:[number,number])=>{await start(page,o,size);await page.locator('.recent .row-open').click();await expect(text(page,3)).toBeVisible();};
const bar=(page:Page)=>page.locator('.topbar'),text=(page:Page,n:number)=>page.getByRole('textbox',{name:`Nội dung đoạn ${n}`,exact:true}),queue=(page:Page)=>bar(page).getByRole('button',{name:/^Hàng đợi/}),tune=(page:Page)=>bar(page).getByRole('button',{name:'Chỉnh',exact:true}),panel=(page:Page)=>page.getByRole('complementary',{name:'Chỉnh'}),voice=(page:Page,n:number)=>page.getByRole('combobox',{name:`Giọng đoạn ${n}`,exact:true});
const go=(page:Page,name:string)=>bar(page).getByRole('button',{name,exact:true}).click(),KEYS='Control+Shift+F',saved=(page:Page)=>page.evaluate(()=>localStorage.getItem('thanh-am-panel'));

test('the bar marks the one page that is open, in its look too, and is the only navigation',async({page})=>{
 await open(page);const marked=()=>page.locator('[aria-current=page]').evaluateAll(l=>l.map(e=>e.getAttribute('aria-label')||e.textContent)),look=(name:string)=>bar(page).getByRole('button',{name,exact:true}).evaluate(e=>getComputedStyle(e).backgroundColor);
 for(const [name,other] of [['Chép lời','Đọc'],['Đọc','Chép lời'],['Cài đặt','Đọc'],['Thư viện','Đọc']]){await go(page,name);await expect.poll(marked).toEqual([name]);if(name!=='Thư viện')await expect.poll(async()=>await look(name)===await look(other)).toBe(false);}
 await expect(page.getByRole('navigation')).toHaveCount(1);
});
test('Tab goes through the bar from left to right',async({page})=>{
 await open(page);const stops:[string,number][]=[];await bar(page).getByRole('button',{name:'Thư viện',exact:true}).focus();
 for(let i=0;i<20;i++){const s=await page.evaluate(()=>{const a=document.activeElement as HTMLElement;return a.closest('.topbar')?[a.getAttribute('aria-label')||a.textContent,Math.round(a.getBoundingClientRect().left)] as [string,number]:null;});if(!s)break;stops.push(s);await page.keyboard.press('Tab');}
 expect(stops.map(s=>s[0])).toEqual(['Thư viện','Tên dự án','Đã lưu','Đọc','Chép lời','Giọng','Hoàn tác (Ctrl+Z)','Làm lại (Ctrl+Shift+Z)','Lịch sử phiên bản','Hàng đợi','Chỉnh','Cài đặt']);
 expect(stops.map(s=>s[1])).toEqual(stops.map(s=>s[1]).sort((a,b)=>a-b));
});

test('with nothing running the queue button is just "Hàng đợi": no ring, no number',async({page})=>{
 await open(page,{jobs:[{kind:'tts',status:'succeeded'},{kind:'stt',status:'failed'}]});await expect(queue(page)).toHaveAccessibleName('Hàng đợi');await expect(queue(page)).toHaveText('Hàng đợi');await expect(queue(page).locator('.ring')).toHaveCount(0);
});
for(const [what,jobs,says,count,ring] of [
 ['a voice',[{kind:'tts'}],'Đang tạo giọng 33 %',1,(0.4-.1)/.9],
 ['a transcription, with its file',[{kind:'stt',payload:{name:'phong-van.wav'},progress:0.62}],'Đang chép lời phong-van.wav 62 %',1,0.62],
 ['a file being written',[{kind:'render',payload:{name:'Chương 1'},progress:0.125}],'Đang lưu tệp Chương 1 13 %',1,0.125],
 ['the background music being taken out',[{kind:'separate',progress:0.5}],'Đang tách nhạc nền 50 %',1,0.5],
 ['a voice sample being cleaned',[{kind:'clone_preview',progress:0.5}],'Đang làm sạch mẫu giọng 50 %',1,0.5],
 ['a download, by the name the settings give the pack',[{kind:'model_download',project_id:null,payload:{model_id:'whisper-turbo'},progress:0.07}],'Đang tải Chép lời chính xác 7 %',1,0.07],
 ['a check of a pack that is there, which has no percentage',[{kind:'model_download',project_id:null,payload:{model_id:'whisper-small'}}],'Đang kiểm tra Chép lời nhanh',1,0.4],
 ['only waiting jobs',[{kind:'tts',status:'queued',progress:0},{kind:'tts',status:'queued',progress:0}],'Đang chờ',2,0.05],
 ['one running and two waiting: the running one',[{kind:'tts',status:'queued',progress:0},{kind:'stt',progress:0.3},{kind:'tts',status:'queued',progress:0}],'Đang chép lời 30 %',3,0.3],
] as [string,Job[],string,number,number][])test(`the queue button says ${what}`,async({page})=>{
 await start(page,{jobs});await expect(queue(page)).toHaveAccessibleName(`Hàng đợi (${count}): ${says}`);await expect(queue(page)).toHaveText(says);await expect(queue(page)).toHaveAttribute('title',says);
 await expect(queue(page).locator('.ring circle').last()).toHaveAttribute('stroke-dasharray',`${ring} 1`);
});
test('the ring and the text follow the job without announcing each step, and end with it',async({page})=>{
 await open(page,{jobs:[{kind:'render',progress:0.2}]});await expect(queue(page)).toHaveText('Đang lưu tệp 20 %');
 await page.evaluate(()=>{(window as any).jobs[0].progress=0.8;});await expect(queue(page)).toHaveText('Đang lưu tệp 80 %');await expect(queue(page).locator('.ring circle').last()).toHaveAttribute('stroke-dasharray','0.8 1');
 expect(await queue(page).evaluate(e=>!!e.closest('[aria-live],[role=status],[role=alert]')||!!e.querySelector('[aria-live],[role=status],[role=alert]')),'a live region would read every percent aloud').toBe(false);
 await page.evaluate(()=>{(window as any).jobs[0].status='succeeded';});await expect(queue(page)).toHaveAccessibleName('Hàng đợi');
});
test('the queue button says whether its drawer is open, and stays on the page',async({page})=>{
 await open(page,{jobs:[{kind:'tts'}]});await expect(queue(page)).toHaveAttribute('aria-expanded','false');await queue(page).click();await expect(queue(page)).toHaveAttribute('aria-expanded','true');
 await expect(page.locator('#'+await queue(page).getAttribute('aria-controls'))).toBeVisible();await expect(page.locator('.topbar [aria-current=page]')).toHaveText('Đọc');await queue(page).click();await expect(queue(page)).toHaveAttribute('aria-expanded','false');
});

test('"Chỉnh" is there only when there is a script to change: not on the start page and not on the other pages',async({page})=>{
 await start(page);await expect(page.getByRole('textbox',{name:'Nội dung cần đọc'})).toBeVisible();await expect(tune(page)).toHaveCount(0);await page.keyboard.press(KEYS);expect(await saved(page)).toBeNull();
 await page.getByRole('button',{name:'Mở Làng chài'}).click();await expect(tune(page)).toBeVisible();
 for(const name of ['Chép lời','Giọng','Thư viện','Cài đặt']){await go(page,name);await expect(tune(page)).toHaveCount(0);await page.keyboard.press(KEYS);}
 expect(await saved(page)).toBeNull();await go(page,'Đọc');await expect(panel(page)).toHaveCount(0);
});
test('the button, Ctrl+Shift+F and the palette each open and close the panel, and the button says which',async({page})=>{
 await open(page);await expect(tune(page)).toHaveAttribute('aria-pressed','false');await expect(panel(page)).toHaveCount(0);expect(await tune(page).getAttribute('title')).toContain('Ctrl+Shift+F');
 const palette=async(name:string)=>{await page.keyboard.press('Control+k');await page.getByRole('option',{name,exact:true}).click();};
 for(const [on,off] of [[()=>tune(page).click(),()=>tune(page).click()],[()=>page.keyboard.press(KEYS),()=>page.keyboard.press(KEYS)],[()=>palette('Mở Chỉnh (Ctrl+Shift+F)'),()=>palette('Đóng Chỉnh')]]){
  await on();await expect(panel(page)).toBeVisible();await expect(tune(page)).toHaveAttribute('aria-pressed','true');expect(await saved(page)).toBe('1');
  await off();await expect(panel(page)).toHaveCount(0);await expect(tune(page)).toHaveAttribute('aria-pressed','false');expect(await saved(page)).toBe('0');
 }
});
test('the panel is as it was left after a reload, open or closed',async({page})=>{
 await open(page);const again=async()=>{await page.reload();await page.locator('.recent .row-open').click();await expect(text(page,3)).toBeVisible();};
 await tune(page).click();await again();await expect(panel(page)).toBeVisible();await expect(tune(page)).toHaveAttribute('aria-pressed','true');
 await tune(page).click();await again();await expect(tune(page)).toHaveAttribute('aria-pressed','false');await expect(panel(page)).toHaveCount(0);
});
test('a storage that refuses reads and writes leaves the panel working for the session',async({page})=>{
 await page.addInitScript(()=>{const get=Storage.prototype.getItem,set=Storage.prototype.setItem,no=()=>{throw new Error('blocked');};Storage.prototype.getItem=function(k:string){return k==='thanh-am-panel'?no():get.call(this,k);};Storage.prototype.setItem=function(k:string,v:string){return k==='thanh-am-panel'?no():set.call(this,k,v);};});
 await open(page);await tune(page).click();await expect(panel(page)).toBeVisible();await page.keyboard.press(KEYS);await expect(panel(page)).toHaveCount(0);await expect(page.getByRole('alert')).toHaveCount(0);
});
test('Ctrl+Shift+F while typing types nothing and keeps the caret; the shortcut sheet lists it',async({page})=>{
 await open(page);await text(page,2).focus();await text(page,2).evaluate((t:HTMLTextAreaElement)=>t.setSelectionRange(3,3));await page.keyboard.press(KEYS);await expect(panel(page)).toBeVisible();
 await expect(text(page,2)).toBeFocused();await expect(text(page,2)).toHaveValue('Câu số 2 của bài.');expect(await text(page,2).evaluate((t:HTMLTextAreaElement)=>t.selectionStart)).toBe(3);
 await page.locator('main').click({position:{x:2,y:2}});await page.keyboard.press('?');await expect(page.getByRole('dialog',{name:'Phím tắt'})).toContainText('Ctrl+Shift+F');
});
test('Ctrl+Shift+F does nothing over a dialog',async({page})=>{
 await open(page);await bar(page).getByRole('button',{name:'Lịch sử phiên bản'}).click();await expect(page.getByRole('dialog')).toBeVisible();await page.keyboard.press(KEYS);
 await page.keyboard.press('Escape');await expect(page.getByRole('dialog')).toHaveCount(0);await expect(panel(page)).toHaveCount(0);await expect(tune(page)).toHaveAttribute('aria-pressed','false');
});
test('a held Ctrl+Shift+F toggles once',async({page})=>{
 await open(page);for(const k of ['Control','Shift','F','F','F'])await page.keyboard.down(k); // a key that is already down sends keydown with repeat:true
 for(const k of ['F','Shift','Control'])await page.keyboard.up(k);await expect(panel(page)).toBeVisible();
});
for(const [width,height] of [[1440,900],[800,720]] as const){
 test(`at ${width} px closing the panel from inside it puts the focus on the text of the open segment`,async({page})=>{
  await open(page,{},[width,height]);await text(page,2).click();await tune(page).click();await voice(page,2).focus();await page.keyboard.press(KEYS);await expect(voice(page,2)).toHaveCount(0);await expect(text(page,2)).toBeFocused();
 });
 test(`at ${width} px "Chi tiết đoạn 2" opens the panel on that segment, with the focus on its voice`,async({page})=>{
  await open(page,{},[width,height]);await text(page,2).click();await page.getByRole('button',{name:'Chi tiết đoạn 2',exact:true}).click();await expect(voice(page,2)).toBeFocused();await expect(tune(page)).toHaveAttribute('aria-pressed','true');
 });
}
test('with reduced motion the panel opens with no movement',async({page})=>{
 await page.emulateMedia({reducedMotion:'reduce'});await open(page);await tune(page).click();await expect(panel(page)).toBeVisible();
 expect(await panel(page).evaluate(e=>e.getAnimations({subtree:true}).filter(a=>a.playState==='running'&&Number(a.effect!.getComputedTiming().duration)>1).length)).toBe(0);
});

// The most the bar ever holds: a long project name, a job with a long file name, every button. Widths on both sides of each breakpoint and between them, down to a 1026x720 window at 225 %.
const LONG='Truyện dài kỳ về những người giữ rừng ngập mặn cuối đất, tập mười hai';
for(const [width,height] of [[1440,900],[1200,800],[1101,800],[1100,800],[921,720],[920,720],[660,720],[641,720],[640,720],[521,480],[520,480],[456,320]])test(`at ${width}x${height} the full bar fits: nothing scrolls sideways, no control is cut, covered or under 24 px`,async({page})=>{
 await open(page,{name:LONG,jobs:[{kind:'stt',payload:{name:'phong-van-co-giao-lang-chai-buoi-sang.wav'}}]},[width,height]);await tune(page).click();await expect(voice(page,1)).toBeVisible();
 for(const name of ['Đọc','Chép lời','Giọng','Thư viện','Cài đặt']){
  await go(page,name);await expect(page.locator('.topbar [aria-current=page]')).toHaveCount(1);
  expect(await page.evaluate(()=>document.documentElement.scrollWidth-innerWidth),`${name}: sideways scroll`).toBeLessThanOrEqual(0);
  expect(await page.evaluate(()=>{
   const l=[...document.querySelectorAll<HTMLElement>('.topbar button,.topbar input')].filter(e=>e.getClientRects().length).map(e=>({e,r:e.getBoundingClientRect(),n:e.getAttribute('aria-label')||e.textContent}));
   return l.flatMap(({e,r,n},i)=>{const at=document.elementFromPoint(r.left+r.width/2,r.top+r.height/2),out:string[]=[];
    if(r.left<0||r.right>innerWidth||r.top<0)out.push(`${n} is outside`);if(r.width<24||r.height<24)out.push(`${n} is ${Math.round(r.width)}x${Math.round(r.height)}`);if(!at||!e.contains(at))out.push(`${n} is covered`);
    for(const o of l.slice(i+1))if(Math.min(r.right,o.r.right)-Math.max(r.left,o.r.left)>1&&Math.min(r.bottom,o.r.bottom)-Math.max(r.top,o.r.top)>1)out.push(`${n} overlaps ${o.n}`);
    if(e.matches('.modes button')&&e.scrollWidth>e.clientWidth)out.push(`${n} is cut`);return out;});
  }),name).toEqual([]);
  await expect(queue(page),'the whole text stays in the name and the tooltip').toHaveAttribute('title','Đang chép lời phong-van-co-giao-lang-chai-buoi-sang.wav 40 %');await expect(queue(page).locator('.ring')).toBeVisible();
 }
});
// Windows text size 225 % turns the smallest window into 320 x 249 CSS px, less 15 px for the scroll bar that headless Chromium hides.
test('at 320 px no control of the bar covers another and no page scrolls sideways',async({page})=>{
 await open(page,{},[305,249]);
 for(const name of ['Đọc','Chỉnh','Chép lời','Giọng','Thư viện','Cài đặt']){
  await go(page,name);
  const found=await page.evaluate(()=>{
   const d=document.documentElement,b=[...document.querySelectorAll('.topbar button,.topbar .wordmark')].map(e=>({name:e.getAttribute('aria-label')||e.textContent,r:e.getBoundingClientRect()})).filter(x=>x.r.width>1);
   const covers=b.flatMap((x,i)=>b.slice(i+1).filter(y=>x.r.left<y.r.right-1&&y.r.left<x.r.right-1&&x.r.top<y.r.bottom-1&&y.r.top<x.r.bottom-1).map(y=>`${x.name} / ${y.name}`));
   const wide=d.scrollWidth>d.clientWidth?[...document.querySelectorAll('body *')].filter(e=>e.getBoundingClientRect().right>d.clientWidth+1).map(e=>e.tagName+'.'+e.className).slice(0,8):[];
   return {covers,wide,out:b.filter(x=>x.r.left<0||x.r.right>d.clientWidth).map(x=>x.name),over:d.scrollWidth-d.clientWidth};});
  expect(found,name).toEqual({covers:[],wide:[],out:[],over:0});
 }
});
