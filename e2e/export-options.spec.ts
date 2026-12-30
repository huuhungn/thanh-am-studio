import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// The dock shows "Lưu âm thanh"; how to save (format, loudness, subtitle timing, one file per chapter, subtitles) is in the "Tùy chọn lưu" panel above it, closed until asked for.
// Tauri is mocked: every command is answered and recorded in window.__calls (in call order).
const mock=(sep?:boolean)=>{
 const w=window as any,now='2026-11-27T00:00:00Z',calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:now});
 const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+i)],selected_take_id:'t'+i,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,chapter:'P'+i,cue_start_ms:i*2000,cue_end_ms:i*2000+2000});
 const project={id:'p1',name:'Tùy chọn lưu',updated_at:now,revision:1,segments:[seg(1),seg(2)],transcript:[],dictionary:{},source_asset_id:sep?'src':null};
 const jobs:any[]=[];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:JSON.parse(JSON.stringify(args??{}))});switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:1}];case 'load_project':return project;
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'list_voices':return [];case 'list_models':return sep?[{id:'htdemucs',name:'HTDemucs',engine:'separation',installed:true,revision:'r',license:'',description:''},{id:'separation-runtime',name:'Runtime',engine:'runtime',kind:'runtime',installed:true,revision:'separation-v1',license:'',description:''}]:[];case 'get_settings':return {dictionary:{}};
   case 'list_jobs':return JSON.parse(JSON.stringify([...jobs].reverse()));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'enqueue_job':{const j={id:'j'+(jobs.length+1),kind:args.kind,project_id:'p1',payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:now,updated_at:now};jobs.push(j);return j;}
   case 'plugin:dialog|save':return 'C:\\Xuất\\bản-xuất.mp3';
   default:return null;}}};
};
const open=async(page:Page,sep?:boolean)=>{
 await page.addInitScript(mock,sep);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toBeVisible();
};
const sent=(page:Page)=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='enqueue_job').map((c:any)=>c.args));
const dock=(page:Page)=>page.locator('#audio-dock');
const group=(page:Page)=>dock(page).getByRole('button',{name:'Tùy chọn lưu',exact:true});
const save=(page:Page)=>dock(page).getByRole('button',{name:'Lưu âm thanh',exact:true});
const controls=(page:Page)=>{const d=dock(page);return {format:d.getByRole('combobox',{name:'Định dạng âm thanh'}),normalize:d.getByRole('checkbox',{name:'Cân âm lượng'}),srt:d.getByRole('button',{name:'Lưu phụ đề (SRT)',exact:true}),dub:d.getByRole('checkbox',{name:'Theo mốc phụ đề'}),keep:d.getByRole('checkbox',{name:'Giữ nhạc nền'}),chapters:d.getByRole('checkbox',{name:'Mỗi chương một tệp'})};};
const QUEUED='Đang làm 2 tệp, mỗi chương một tệp. Xong thì lưu trong Hàng đợi.';

test('the dock shows Lưu âm thanh and Tùy chọn lưu; the options keep their values while closed',async({page})=>{
 await open(page);const c=controls(page);
 await expect(save(page)).toBeVisible();await expect(group(page)).toBeVisible();
 for(const el of [c.format,c.normalize,c.srt,c.dub,c.chapters])await expect(el).toBeHidden();
 await group(page).click();
 for(const el of [c.format,c.normalize,c.srt,c.dub,c.chapters])await expect(el).toBeVisible();
 await expect(c.normalize).toBeChecked();await expect(c.keep).toHaveCount(0);
 await c.normalize.uncheck();await c.dub.check();await expect(c.keep).toBeVisible();await expect(dock(page).locator('.dub-stats')).toBeVisible();
 await group(page).click();await expect(c.normalize).toBeHidden();await expect(c.keep).toBeHidden();await group(page).click();
 await expect(c.normalize).not.toBeChecked();await expect(c.dub).toBeChecked();await expect(c.keep).toBeVisible();
 await c.dub.uncheck();await c.format.selectOption({label:'WAV'});await save(page).click();
 await expect.poll(async()=>(await sent(page)).length).toBe(1);
 const [job]=await sent(page);expect(Object.keys(job.payload).sort()).toEqual(['format','normalize','segments']);expect(job.payload).toMatchObject({format:'wav',normalize:false});
});

test('Tùy chọn lưu is closed at first, closes with Escape or a click elsewhere, and its choices outlive a page change',async({page})=>{
 await open(page);const c=controls(page);
 await expect(group(page)).toHaveAttribute('aria-expanded','false');await group(page).click();await expect(group(page)).toHaveAttribute('aria-expanded','true');
 await c.normalize.uncheck();await page.keyboard.press('Escape');await expect(group(page)).toHaveAttribute('aria-expanded','false');await expect(group(page)).toBeFocused();
 await group(page).click();await expect(c.normalize).toBeVisible();await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).click();await expect(c.normalize).toBeHidden();
 await page.locator('.topbar').getByRole('button',{name:/^Chép lời/}).click();await expect(page.locator('.topbar [aria-current=page]')).toContainText('Chép lời');
 await page.locator('.topbar').getByRole('button',{name:/^Đọc/}).click();
 await group(page).click();await expect(c.normalize).toBeVisible();await expect(c.normalize).not.toBeChecked();
});

test('the queued-chapters notice shows while Tùy chọn lưu is closed',async({page})=>{
 await open(page);await group(page).click();await controls(page).chapters.check();await group(page).click();
 await expect(group(page)).toHaveAttribute('aria-expanded','false');
 await save(page).click();
 await expect(page.getByRole('status').filter({hasText:QUEUED})).toBeVisible();await expect(page.getByRole('button',{name:'Mở hàng đợi'})).toBeVisible();
});

test('the per-chapter tooltip points at the Chương field in Chỉnh âm',async({page})=>{
 await open(page);await group(page).click();
 await expect(dock(page).locator('label.check',{hasText:'Mỗi chương một tệp'})).toHaveAttribute('title',/ô Chương trong Chỉnh âm/);
});

// The options open over the page, so the dock stays as low as it was (the page keeps scroll-padding-bottom for it: past that, focused controls would sit under it).
for(const [width,height] of [[1024,720],[800,720],[1440,1000],[640,720]] as const)test(`the open options stay inside the window and leave the dock as it was at ${width} px`,async({page})=>{
 await page.setViewportSize({width,height});await open(page,true);const tall=()=>dock(page).evaluate(d=>d.getBoundingClientRect().height),closed=await tall();
 await group(page).click();await controls(page).dub.check();await controls(page).keep.check();
 const m=await page.evaluate(()=>{const el=document.documentElement,out=[...document.querySelectorAll('#audio-dock button,#audio-dock select,#audio-dock label,#audio-dock .menu-panel')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&(r.left<0||r.top<0||r.right>innerWidth||r.bottom>innerHeight);}).map(e=>e.textContent);
  return {over:el.scrollWidth-el.clientWidth,out,pad:parseFloat(getComputedStyle(el).scrollPaddingBottom)};});
 expect(m.over).toBeLessThanOrEqual(0);expect(m.out,'controls outside the window').toEqual([]);
 expect(await tall()).toBe(closed);expect(closed,'dock height').toBeLessThanOrEqual(m.pad);
});

// The save button's tooltip names the format and the options that differ from their defaults, whether the options are open or closed.
test('the save button names the format and the non-default options in on-screen order, open or closed',async({page})=>{
 await open(page,true);const c=controls(page),says=(text:string)=>expect(save(page)).toHaveAttribute('title',text);
 await says('Lưu thành MP3');await group(page).click();await says('Lưu thành MP3');
 await c.normalize.uncheck();await says('Lưu thành MP3 · Không cân âm lượng');
 await c.dub.check();await c.format.selectOption('wav');await says('Lưu thành WAV · Không cân âm lượng, Theo mốc phụ đề');
 await c.keep.check();await says('Lưu thành WAV · Không cân âm lượng, Theo mốc phụ đề, Giữ nhạc nền');
 await group(page).click();await expect(c.normalize).toBeHidden();await says('Lưu thành WAV · Không cân âm lượng, Theo mốc phụ đề, Giữ nhạc nền');
 await group(page).click();await c.dub.uncheck();await c.chapters.check();await says('Lưu thành WAV · Không cân âm lượng, Mỗi chương một tệp');
 await c.normalize.check();await says('Lưu thành WAV · Mỗi chương một tệp');
 await c.chapters.uncheck();await says('Lưu thành WAV');
});

test('closing the queued-chapters notice with Enter leaves focus on the page, not on nothing',async({page})=>{
 await open(page);await group(page).click();await controls(page).chapters.check();await group(page).click();
 await save(page).click();
 const notice=page.getByRole('status').filter({hasText:QUEUED});await expect(notice).toBeVisible();
 await notice.getByRole('button',{name:'Đóng thông báo hàng đợi'}).focus();await page.keyboard.press('Enter');
 await expect(notice).toHaveCount(0);await expect(page.locator('main')).toBeFocused();
});
