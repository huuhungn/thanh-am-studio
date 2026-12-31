import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
const version=JSON.parse(readFileSync('package.json','utf8')).version;
// The "Nghe" button of a speaker in "Phân vai" lets the speaker's voice introduce itself: the clip that ships with a built-in voice (6 s at most), or up to 3 s
// of the user's own recording, cleaned when this version has cleaned it, else the file itself (looked up with get_asset). Nothing is enqueued. Tauri is mocked;
// every .wav and every shipped clip is a real 8 s tone served with range support. Spies record what the detached <audio> of the samples plays and pauses at, and
// the dock's AudioBufferSourceNode start() and stop().
const tone=()=>{const rate=8000,n=rate*8,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);for(let i=0;i<n;i++)b.writeInt16LE(Math.round(Math.sin(2*Math.PI*440*i/rate)*3000),44+i*2);return b;};
const mock=(o:{broken:string[];slow:number})=>{
 const w=window as any;w.isTauri=true;w.__calls=[];w.__resolved=[];w.__dock=[];w.__voice={played:[],paused:[]};
 const P=HTMLMediaElement.prototype,play=P.play,pause=P.pause;
 P.play=function(this:HTMLMediaElement){if(!this.isConnected)w.__voice.played.push(this.src);return play.call(this);};
 P.pause=function(this:HTMLMediaElement){if(!this.isConnected&&!this.paused)w.__voice.paused.push(this.currentTime);return pause.call(this);};
 const start=AudioBufferSourceNode.prototype.start,stop=AudioBufferSourceNode.prototype.stop;
 AudioBufferSourceNode.prototype.start=function(this:AudioBufferSourceNode,...a:any[]){w.__dock.push('start');return (start as any).apply(this,a);};
 AudioBufferSourceNode.prototype.stop=function(this:AudioBufferSourceNode,...a:any[]){w.__dock.push('stop');return (stop as any).apply(this,a);};
 const seg=(id:string,speaker:string,voice:string|null,takes:any[]=[])=>({id,text:`Câu của ${speaker}.`,normalized_text:`Câu của ${speaker}.`,voice_id:voice,speaker,gap_ms:300,takes,selected_take_id:takes[0]?.id??null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 // Người dẫn: the default voice, with a take for the dock. Bà Tư: a voice the user recorded. Cậu Hai: a voice that was removed. Cô giáo: two voices.
 const project={id:'p1',name:'Dự án một',updated_at:'2026-11-22T00:00:00Z',revision:1,transcript:[],dictionary:{},source_asset_id:null,segments:[
  seg('s1','Người dẫn',null,[{id:'t1',asset_id:'a1',path:'/takes/a1.wav',duration_ms:8000,sample_rate:8000,created_at:'2026-11-22T00:00:00Z'}]),
  seg('s2','Bà Tư','v-mine'),seg('s3','Cậu Hai','v-gone'),seg('s4','Cô giáo','Trúc Ly'),seg('s5','Cô giáo',null)]};
 const projects=[{id:'p1',name:'Dự án một',updated_at:project.updated_at,revision:1}];
 const voices=[{id:'Trúc Ly',name:'Trúc Ly',kind:'preset',reference_asset_id:null,consent:false,engine_voice_id:'Trúc Ly'},{id:'v-mine',name:'Giọng của tôi',kind:'reference',reference_asset_id:'ref-1',consent:true,engine_voice_id:null}];
 w.__jobs=[];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{w.__calls.push({cmd,args});const ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));switch(cmd){
   case 'list_projects':return ipc(projects);case 'load_project':return ipc(project);case 'list_voices':return ipc(voices);case 'list_jobs':return ipc(w.__jobs);
   case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'get_asset':if(o.slow)await new Promise(r=>setTimeout(r,o.slow));w.__resolved.push(args.id);if(o.broken.includes(args.id))throw 'ASSET_NOT_FOUND: asset missing';return {id:args.id,path:`/assets/${args.id}.wav`,name:args.id,duration_ms:8000,sample_rate:8000};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   default:return null;}}};
};
const open=async(page:Page,o:{broken?:string[];slow?:number}={})=>{
 const wav=tone();
 await page.route(/\.wav$|\/voices\/[^/]+\.webm$/,r=>{const m=/bytes=(\d+)-(\d*)/.exec(r.request().headers().range??'');if(!m)return r.fulfill({body:wav,headers:{'content-type':'audio/wav','accept-ranges':'bytes'}});const a=Number(m[1]),z=m[2]?Number(m[2]):wav.length-1;return r.fulfill({status:206,body:wav.subarray(a,z+1),headers:{'content-type':'audio/wav','accept-ranges':'bytes','content-range':`bytes ${a}-${z}/${wav.length}`}});});
 await page.addInitScript(mock,{broken:o.broken??[],slow:o.slow??0});await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').first().click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toBeVisible();
};
const voice=(page:Page)=>page.evaluate(()=>(window as any).__voice as {played:string[];paused:number[]});
const calls=(page:Page,cmd:string)=>page.evaluate(c=>((window as any).__calls as {cmd:string;args:any}[]).filter(x=>x.cmd===c).map(x=>x.args),cmd);
const resolved=(page:Page)=>page.evaluate(()=>(window as any).__resolved as string[]);
const sampleButton=(page:Page,name:string)=>page.getByRole('button',{name:new RegExp(`^(Nghe|Dừng) giọng của ${name}$`)});
const away=(page:Page)=>page.getByRole('heading',{name:'Phân vai'}).click(); // Space on a button presses it, so the dock's Space needs focus elsewhere
const CLIP=expect.stringMatching(/\/voices\/v\d+\.webm$/),RECORDING=expect.stringMatching(/\/assets\/ref-1\.wav$/);

test('the default voice plays the clip that ships with it, stops by itself within 6 s and enqueues nothing',async({page})=>{
 await open(page);
 const button=sampleButton(page,'Người dẫn');
 await expect(button).toHaveAccessibleName('Nghe giọng của Người dẫn');await expect(button).not.toHaveAttribute('aria-pressed');
 await button.click();
 await expect(button).toHaveAccessibleName('Dừng giọng của Người dẫn');await expect(button).not.toHaveAttribute('aria-pressed');
 await expect.poll(async()=>(await voice(page)).played).toEqual([CLIP]);
 await expect.poll(async()=>(await voice(page)).paused.length,{timeout:9000}).toBe(1);
 const at=(await voice(page)).paused[0];
 expect(at,'seconds played before the pause').toBeGreaterThanOrEqual(5.9);expect(at,'seconds played before the pause').toBeLessThanOrEqual(6.5);
 await expect(button).toHaveAccessibleName('Nghe giọng của Người dẫn');await expect(button).not.toHaveAttribute('aria-pressed');
 expect(await calls(page,'enqueue_job')).toEqual([]);expect(await calls(page,'get_asset')).toEqual([]);
});

test('pressing the playing sample again stops it at once',async({page})=>{
 await open(page);
 const button=sampleButton(page,'Người dẫn');
 await button.click();await expect.poll(async()=>(await voice(page)).played.length).toBe(1);
 await page.waitForTimeout(500);await button.click();
 await expect(button).toHaveAccessibleName('Nghe giọng của Người dẫn');
 const v=await voice(page);expect(v.paused).toHaveLength(1);expect(v.paused[0]).toBeLessThan(1.5);expect(v.played).toHaveLength(1);
});

test("the user's own voice plays 3 s of its recording after get_asset",async({page})=>{
 await open(page);
 const button=sampleButton(page,'Bà Tư');
 await button.click();
 await expect.poll(async()=>(await voice(page)).played).toEqual([RECORDING]);
 expect(await calls(page,'get_asset')).toEqual([{id:'ref-1'}]);
 await expect.poll(async()=>(await voice(page)).paused.length,{timeout:6000}).toBe(1);
 const at=(await voice(page)).paused[0];
 expect(at,'seconds played before the pause').toBeGreaterThanOrEqual(2.9);expect(at,'seconds played before the pause').toBeLessThanOrEqual(3.3);
 await expect(button).toHaveAccessibleName('Nghe giọng của Bà Tư');expect(await calls(page,'enqueue_job')).toEqual([]);
});

test('a blocked sample says why in its accessible description and plays nothing',async({page})=>{
 await open(page);
 for(const [name,why] of [['Cậu Hai','Giọng này chưa có mẫu để nghe'],['Cô giáo','Các đoạn của nhân vật này đang dùng nhiều giọng khác nhau.']]){
  const button=sampleButton(page,name);
  await expect(button).toHaveAttribute('aria-disabled','true');await expect(button).toHaveAccessibleDescription(why);
  await button.click({force:true});await button.focus();await page.keyboard.press('Enter'); // force: Playwright waits for aria-disabled controls to enable
  await expect(button).toHaveAccessibleName(`Nghe giọng của ${name}`);
 }
 expect((await voice(page)).played).toEqual([]);expect(await calls(page,'get_asset')).toEqual([]);
});

test('Space on the dock pauses the sample, and the sample stops the dock',async({page})=>{
 await open(page);
 const button=sampleButton(page,'Người dẫn'),dock=page.locator('.play-button');
 await button.click();await expect(button).toHaveAccessibleName('Dừng giọng của Người dẫn');await expect.poll(async()=>(await voice(page)).played.length).toBe(1);
 await away(page);await page.keyboard.press('Space');
 await expect(dock).toHaveAccessibleName('Dừng');await expect.poll(()=>page.evaluate(()=>(window as any).__dock)).toEqual(['start']);
 await expect(button).toHaveAccessibleName('Nghe giọng của Người dẫn');expect((await voice(page)).paused).toHaveLength(1);
 await button.click();
 await expect(dock).toHaveAccessibleName('Nghe');await expect.poll(()=>page.evaluate(()=>(window as any).__dock)).toEqual(['start','stop']);
 await expect(button).toHaveAccessibleName('Dừng giọng của Người dẫn');await expect.poll(async()=>(await voice(page)).played.length).toBe(2);
});

test('selecting another segment keeps the sample, switching page stops it',async({page})=>{
 await open(page);
 const button=sampleButton(page,'Người dẫn');
 await button.click();await expect(button).toHaveAccessibleName('Dừng giọng của Người dẫn');await expect.poll(async()=>(await voice(page)).played.length).toBe(1);
 await page.locator('article.segment').nth(1).click();await expect(page.locator('article.segment').nth(1)).toHaveClass(/selected/);
 await expect(button).toHaveAccessibleName('Dừng giọng của Người dẫn');expect((await voice(page)).paused).toEqual([]);
 await page.getByRole('button',{name:'Cài đặt',exact:true}).click();
 await expect.poll(async()=>(await voice(page)).paused.length).toBe(1);expect((await voice(page)).paused[0],'stopped by the page switch, not at the 6 s limit').toBeLessThan(5);
 await page.locator('.topbar').getByRole('button',{name:'Đọc'}).click();
 await expect(button).toHaveAccessibleName('Nghe giọng của Người dẫn');await expect(button).not.toHaveAttribute('aria-pressed');
});

test('when the recording cannot be found, the error says so in Vietnamese, not with the backend code',async({page})=>{
 await open(page,{broken:['ref-1']});
 const button=sampleButton(page,'Bà Tư');
 await button.click();
 await expect(page.getByRole('alert')).toContainText('Không phát được âm thanh này: tệp không còn hoặc định dạng không được hỗ trợ.');
 await expect(page.getByRole('alert')).not.toContainText('ASSET_NOT_FOUND');
 await expect(button).toHaveAccessibleName('Nghe giọng của Bà Tư');
 expect(await calls(page,'get_asset')).toEqual([{id:'ref-1'}]);expect((await voice(page)).played).toEqual([]);
});

// Probe P1 (1.0.23 review, mutant E1): get_asset answers late, and the sample was stopped (or the dock started) in the meantime. The late answer must play nothing.
// The mock records each get_asset answer in `__resolved`, so the test waits for that event, then two frames, instead of a fixed time.
const afterLookup=async(page:Page,id:string)=>{await expect.poll(()=>resolved(page)).toEqual([id]);await page.evaluate(()=>new Promise<void>(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))));};

test('a sample stopped while its asset is still being looked up plays nothing when the lookup ends',async({page})=>{
 await open(page,{slow:1500});
 const button=sampleButton(page,'Bà Tư');
 await button.click();await expect(button).toHaveAccessibleName('Dừng giọng của Bà Tư');expect(await resolved(page)).toEqual([]);
 await button.click();await expect(button).toHaveAccessibleName('Nghe giọng của Bà Tư');
 await afterLookup(page,'ref-1');
 expect((await voice(page)).played).toEqual([]);await expect(button).toHaveAccessibleName('Nghe giọng của Bà Tư');
});

test('a sample still being looked up when the dock starts plays nothing, and the dock keeps playing',async({page})=>{
 await open(page,{slow:1500});
 const button=sampleButton(page,'Bà Tư'),dock=page.locator('.play-button');
 await button.click();await expect(button).toHaveAccessibleName('Dừng giọng của Bà Tư');expect(await resolved(page)).toEqual([]);
 await away(page);await page.keyboard.press('Space');
 await expect(dock).toHaveAccessibleName('Dừng');await expect(button).toHaveAccessibleName('Nghe giọng của Bà Tư');
 await afterLookup(page,'ref-1');
 expect((await voice(page)).played).toEqual([]);await expect(dock).toHaveAccessibleName('Dừng');expect(await page.evaluate(()=>(window as any).__dock)).toEqual(['start']);
});

test("once a poll brings this version's cleaned sample of the recording, that plays instead, without a lookup",async({page})=>{
 await open(page);
 const button=sampleButton(page,'Bà Tư');
 const cleaned=(id:string,by:string)=>page.evaluate(([id,by])=>{const w=window as any,at='2026-11-23T12:00:00Z';w.__jobs.unshift({id,kind:'clone_preview',project_id:null,payload:{asset_id:'ref-1',name:'Giọng của tôi',version:by},status:'succeeded',progress:1,error:null,result:{asset_id:id,path:`/takes/${id}.wav`},created_at:at,updated_at:at});},[id,by]);
 const polled=async()=>{const n=(await calls(page,'list_jobs')).length;await expect.poll(async()=>(await calls(page,'list_jobs')).length,{timeout:8000}).toBeGreaterThanOrEqual(n+2);}; // the poll runs every 2.5 s
 await cleaned('old','0.0.1');await polled();
 await button.click();await expect.poll(async()=>(await voice(page)).played).toEqual([RECORDING]);await button.click(); // cleaned by another version: not used
 await cleaned('clean',version);await polled();
 await button.click();await expect.poll(async()=>(await voice(page)).played).toEqual([RECORDING,expect.stringMatching(/\/takes\/clean\.wav$/)]);
 expect(await calls(page,'get_asset')).toEqual([{id:'ref-1'}]);
});

// B1's bubble on a blocked "Phân vai" button, in the browser preview. Helpers copied from blocked-feedback.spec.ts.
const FIXTURE=JSON.parse(readFileSync('e2e/fixtures/script-12.json','utf8'));for(const s of FIXTURE.segments)if(s.speaker==='Cô giáo')s.voice_id='v-gone';
const settle=(page:Page)=>page.evaluate(()=>new Promise<void>(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))));
const ratio=(a:string,b:string)=>{const lum=(c:string)=>{const [r,g,b]=c.match(/[\d.]+/g)!.slice(0,3).map(v=>{const x=Number(v)/255;return x<=0.03928?x/12.92:((x+0.055)/1.055)**2.4;});return 0.2126*r+0.7152*g+0.0722*b;};const [x,y]=[lum(a),lum(b)].sort((p,q)=>q-p);return (x+0.05)/(y+0.05);};
const measure=(page:Page)=>page.evaluate(()=>{
 const b=document.querySelector<HTMLElement>('.reason-bubble');if(!b)return null;
 const r=b.getBoundingClientRect(),f=document.activeElement!.getBoundingClientRect(),vw=document.documentElement.clientWidth,vh=document.documentElement.clientHeight,s=getComputedStyle(b);
 let opacity=1;for(let e:Element|null=b;e;e=e.parentElement)opacity*=Number(getComputedStyle(e).opacity);
 b.style.pointerEvents='auto';const topmost=document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)===b;b.style.pointerEvents=''; // the bubble lets clicks through, so it is hit-testable just for this check
 return {text:b.textContent,visible:s.visibility!=='hidden'&&r.width>0&&r.height>0,inside:r.left>=0&&r.top>=0&&r.right<=vw&&r.bottom<=vh,topmost,overlaps:r.left<f.right&&f.left<r.right&&r.top<f.bottom&&f.top<r.bottom,fg:s.color,bg:s.backgroundColor,page:getComputedStyle(document.documentElement).backgroundColor,opacity};
});
const drawn=(m:{fg:string;bg:string;page:string;opacity:number})=>{
 const rgba=(c:string)=>{const [r,g,b,a=1]=c.match(/[\d.]+/g)!.map(Number);return {c:[r,g,b],a};},over=(top:number[],under:number[],a:number)=>top.map((v,i)=>v*a+under[i]*(1-a));
 const page=rgba(m.page).c,bg=over(rgba(m.bg).c,page,rgba(m.bg).a),fg=over(rgba(m.fg).c,bg,rgba(m.fg).a);
 return [over(fg,page,m.opacity),over(bg,page,m.opacity)].map(c=>`rgb(${c.join(',')})`) as [string,string];
};
for(const theme of ['light','dark'] as const)test(`a focused blocked "Phân vai" sample shows its reason in a readable bubble, ${theme}`,async({page})=>{
 await page.goto('/');await page.evaluate(([p,t])=>{localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify([p]));localStorage.setItem('thanh-am-theme',t);},[FIXTURE,theme] as const);await page.reload();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 const button=sampleButton(page,'Cô giáo'),why='Giọng này chưa có mẫu để nghe';
 await expect(button).toHaveAttribute('aria-disabled','true');await expect(button).toHaveAccessibleDescription(why);
 await button.focus();await settle(page);
 const m=await measure(page);
 expect(m,'a bubble').not.toBeNull();
 expect(m!).toMatchObject({text:why,visible:true,inside:true,topmost:true,overlaps:false});
 expect(ratio(...drawn(m!)),`contrast of ${m!.fg} on ${m!.bg} at opacity ${m!.opacity}`).toBeGreaterThanOrEqual(4.5);
});

test('the "Phân vai" rows do not scroll sideways at 1024 and 1440 px',async({page})=>{
 await open(page);
 for(const width of [1024,1440]){
  await page.setViewportSize({width,height:720});await settle(page);
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=document.documentElement.clientWidth),`${width} px`).toBe(true);
  const box=await sampleButton(page,'Người dẫn').boundingBox(),select=await page.getByRole('combobox',{name:'Giọng của Người dẫn'}).boundingBox();
  expect(box!.width,`${width} px: target width`).toBeGreaterThanOrEqual(24);expect(box!.height,`${width} px: target height`).toBeGreaterThanOrEqual(24);
  expect(Math.abs(box!.y+box!.height/2-(select!.y+select!.height/2)),`${width} px: centred on its select`).toBeLessThanOrEqual(3);
 }
});
