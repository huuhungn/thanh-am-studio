import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
import {expectHeard,listen} from './heard';
// Round 1.0.26 S3a: "Hàng đợi" in the top bar opens the queue as a drawer, never as a page: a column beside the page above 1200 px, an overlay over its right side at 1200 px
// and below, which closes when focus or a pointer press goes outside it. Escape inside the drawer closes it and gives focus back to the button; Escape elsewhere leaves it open.
// The chapter notice ("Đang làm N tệp, mỗi chương một tệp…") clears when the drawer opens, its "Mở hàng đợi" opens the drawer, a repeat is a new status element (read again),
// an export while the drawer is open shows none, and opening another project clears it. Tauri is mocked as in export-in-place.spec.ts; commands are recorded in window.__calls.
const mock=()=>{
 const w=window as any,now='2026-11-27T00:00:00Z',calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:now});
 const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+i)],selected_take_id:'t'+i,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,chapter:'P'+i});
 const projects=[{id:'p1',name:'Xuất tại chỗ',updated_at:now,revision:1,segments:[seg(1),seg(2)],transcript:[],dictionary:{},source_asset_id:null},{id:'p2',name:'Dự án khác',updated_at:now,revision:1,segments:[seg(3)],transcript:[],dictionary:{},source_asset_id:null}];
 const job=(id:string,kind:string,status:string,payload:object)=>({id,kind,project_id:'p1',payload,status,progress:status==='running'?.4:status==='succeeded'?1:0,error:null,result:status==='succeeded'?{asset_id:'r'+id}:null,created_at:now,updated_at:now});
 const jobs:any[]=[job('j1','render','succeeded',{format:'wav',name:'Bản cũ'}),job('j2','tts','running',{segment_id:'1',text:'Câu 1.'})];
 if(w.__extra){jobs[1].status='succeeded';for(const [id,kind,status,segment_id,at] of [['f0','tts','failed','1','01'],['f1','tts','failed','1','02'],['f2','tts','interrupted','2','03'],['f3','render','failed','','04'],['q1','tts','queued','x','05'],['q2','render','queued','','06']])jobs.push({...job(id,kind,status,{segment_id,text:'x'}),created_at:`2026-11-27T00:00:${at}Z`});}
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:JSON.parse(JSON.stringify(args??{}))});if(cmd==='list_jobs')await w.__gate;switch(cmd){
   case 'cancel_queued':{const q=jobs.filter(j=>j.status==='queued');for(const j of q)j.status='cancelled';return q.length;}
   case 'retry_job':{const j=jobs.find(j=>j.id===args.id);j.status='queued';return j;}
   case 'cancel_job':{const j=jobs.find(j=>j.id===args.id);if(j)j.status='cancelled';return null;}
   case 'list_projects':return projects.map(p=>({id:p.id,name:p.name,updated_at:now,revision:1}));case 'load_project':return JSON.parse(JSON.stringify(projects.find(p=>p.id===args.id)));
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'list_voices':return [];case 'list_models':return w.__extra?[{id:'vieneu-v3',name:'VieNeu',engine:'vieneu',installed:true,revision:'1',license:'',description:''}]:[];case 'get_settings':return {dictionary:{}};
   case 'list_jobs':return JSON.parse(JSON.stringify([...jobs].reverse()));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'enqueue_job':{const j={...job('n'+jobs.length,args.kind,'queued',args.payload),created_at:new Date().toISOString()};jobs.push(j);return j;}
   default:return null;}}};
};
const open=async(page:Page,project='Xuất tại chỗ')=>{
 await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();
 await page.locator('.rows .row',{hasText:project}).locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
};
const queueButton=(page:Page)=>page.locator('.topbar').getByRole('button',{name:/^Hàng đợi/});
const drawerOf=(page:Page)=>page.getByRole('complementary',{name:'Hàng đợi'});
const current=(page:Page)=>page.locator('.topbar [aria-current=page]');
const enqueued=(page:Page)=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='enqueue_job').length as number);
const box=async(page:Page,selector:string)=>(await page.locator(selector).boundingBox())!;
const perChapter=async(page:Page)=>{await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();await page.getByRole('checkbox',{name:'Mỗi chương một tệp'}).check();};
const exportAudio=(page:Page)=>page.getByRole('button',{name:'Lưu âm thanh',exact:true});
const notice=(page:Page)=>page.locator('.alert.notice').filter({hasText:'Đang làm 2 tệp, mỗi chương một tệp. Xong thì lưu trong Hàng đợi.'});

test('Hàng đợi opens the drawer beside the current page; Escape inside closes it; Escape elsewhere does not',async({page})=>{
 await open(page);const button=queueButton(page),drawer=drawerOf(page);
 await expect(button).toHaveAttribute('aria-expanded','false');await expect(drawer).toBeHidden();
 await button.click();
 await expect(drawer).toBeVisible();await expect(button).toHaveAttribute('aria-expanded','true');
 expect(await button.getAttribute('aria-controls')).toBe(await drawer.getAttribute('id'));
 await expect(drawer).toBeFocused();await expect(current(page)).toHaveAccessibleName('Đọc'); // the page stays; focus moves into the drawer
 await expect(drawer.locator('.job-row')).toHaveCount(2);await expect(drawer.getByRole('button',{name:'Lưu tệp'})).toBeVisible();await expect(drawer.getByRole('button',{name:'Hủy'})).toBeVisible();
 const d=await box(page,'#queue-drawer');for(const part of ['.script-panel','.inspector','#audio-dock']){const m=await box(page,part);expect(d.x,`the drawer starts where ${part} ends`).toBeGreaterThanOrEqual(m.x+m.width-1);}
 await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).click();await page.keyboard.press('Escape');
 await expect(drawer,'Escape in the script leaves the drawer open').toBeVisible();await expect(button).toHaveAttribute('aria-expanded','true');
 await drawer.getByRole('button',{name:'Làm mới'}).focus();await page.keyboard.press('Escape');
 await expect(drawer).toBeHidden();await expect(button).toHaveAttribute('aria-expanded','false');await expect(button).toBeFocused();
});

test('the Queue button keeps the running count and toggles the drawer; "Đóng hàng đợi" closes it and gives focus back to the button',async({page})=>{
 await open(page);const button=queueButton(page),drawer=drawerOf(page);
 await expect(button).toHaveAccessibleName('Hàng đợi (1): Đang tạo giọng 33 %');await expect(button).toHaveText('Đang tạo giọng 33 %');await expect(button).not.toHaveAttribute('aria-current');
 await button.click();await expect(drawer).toBeVisible();
 await drawer.getByRole('button',{name:'Đóng hàng đợi',exact:true}).click();
 await expect(drawer).toBeHidden();await expect(button).toBeFocused();await expect(button).toHaveAttribute('aria-expanded','false');
 await button.click();await expect(drawer).toBeVisible();await button.click();await expect(drawer).toBeHidden();await expect(button).toBeFocused();
});

test('the palette command "Mở Hàng đợi" opens the drawer on the page the user is on and moves focus into it',async({page})=>{
 await open(page);await page.locator('.topbar').getByRole('button',{name:'Chép lời',exact:true}).click();
 await page.keyboard.press('Control+k');await page.getByRole('dialog',{name:'Bảng lệnh'}).getByRole('option',{name:'Mở Hàng đợi',exact:true}).click();
 await expect(drawerOf(page)).toBeVisible();await expect(drawerOf(page)).toBeFocused();await expect(current(page)).toHaveAccessibleName('Chép lời');
});

test('at 1024 px the drawer lies over the page: a press inside keeps it, a press outside or focus moving outside closes it',async({page})=>{
 await page.setViewportSize({width:1024,height:720});await open(page);const button=queueButton(page),drawer=drawerOf(page);
 await button.click();await expect(drawer).toBeFocused();
 const m=await box(page,'main');await expect.poll(async()=>(await box(page,'#queue-drawer')).x,{message:'the drawer, once it has slid in, lies over the page'}).toBeLessThan(m.x+m.width);
 await drawer.locator('.job-row').first().click();await expect(drawer).toBeVisible();
 await page.locator('.script-footer').click({position:{x:5,y:40}});await expect(drawer).toBeHidden();await expect(button).toHaveAttribute('aria-expanded','false');
 await button.click();await expect(drawer).toBeFocused();
 await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).focus();await expect(drawer).toBeHidden();
});

test('the drawer is not modal: nothing goes inert, its controls show the focus ring, and with reduced motion it does not slide in',async({page})=>{
 await open(page);const drawer=drawerOf(page);
 await queueButton(page).click();await expect(drawer).toBeVisible();
 expect(await drawer.evaluate(d=>getComputedStyle(d).animationName)).toBe('drawer-in');
 for(const s of ['.topbar','main'])await expect(page.locator(s)).toHaveJSProperty('inert',false);
 await page.keyboard.press('Tab');const first=drawer.getByRole('button').first();await expect(first).toBeFocused();
 expect(await first.evaluate(e=>`${getComputedStyle(e).outlineStyle} ${getComputedStyle(e).outlineWidth}`)).toBe('solid 2px');
 await page.keyboard.press('Escape');await page.emulateMedia({reducedMotion:'reduce'});await queueButton(page).click();await expect(drawer).toBeVisible();
 expect(await drawer.evaluate(d=>getComputedStyle(d).animationName)).toBe('none');
});

test('the chapter notice: a repeat is a new element and is said again, "Mở hàng đợi" opens the drawer and clears it, and closing the drawer does not bring it back',async({page})=>{
 await listen(page);await open(page);await perChapter(page);
 await exportAudio(page).click();await expect(notice(page)).toBeVisible();await expect.poll(()=>enqueued(page)).toBe(2);
 const first=await notice(page).elementHandle();await expect(exportAudio(page)).toBeEnabled();
 await exportAudio(page).click();await expect.poll(()=>enqueued(page)).toBe(4);
 await expect(notice(page)).toBeVisible();expect(await first!.evaluate(e=>e.isConnected),'the repeated notice is a new element, so a screen reader reads it again').toBe(false);await expectHeard(page,'Đang làm 2 tệp, mỗi chương một tệp.',2);
 await notice(page).getByRole('button',{name:'Mở hàng đợi',exact:true}).click();
 await expect(drawerOf(page)).toBeVisible();await expect(drawerOf(page)).toBeFocused();await expect(notice(page)).toHaveCount(0);await expect(current(page)).toHaveAccessibleName('Đọc');
 await page.keyboard.press('Escape');await expect(drawerOf(page)).toBeHidden();await expect(notice(page)).toHaveCount(0);
});

test('opening the drawer clears the chapter notice, and an export from the palette while it is open shows none',async({page})=>{
 await open(page);await perChapter(page);
 await exportAudio(page).click();await expect(notice(page)).toBeVisible();
 await queueButton(page).click();await expect(drawerOf(page)).toBeVisible();await expect(notice(page)).toHaveCount(0);
 await page.keyboard.press('Control+k');await page.getByRole('dialog',{name:'Bảng lệnh'}).getByRole('option',{name:'Lưu âm thanh',exact:true}).click();
 await expect.poll(()=>enqueued(page)).toBe(4);await page.waitForTimeout(300);
 await expect(drawerOf(page)).toBeVisible();await expect(notice(page)).toHaveCount(0);
 await queueButton(page).click();await expect(drawerOf(page)).toBeHidden();await expect(notice(page)).toHaveCount(0);
});

test('opening another project clears the chapter notice',async({page})=>{
 await open(page);await perChapter(page);
 await exportAudio(page).click();await expect(notice(page)).toBeVisible();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.rows .row',{hasText:'Dự án khác'}).locator('.row-open').click();
 await expect(page.locator('.topbar h1').getByRole('textbox',{name:'Tên dự án'})).toHaveValue('Dự án khác');await expect(notice(page)).toHaveCount(0);
});

// Review of #341: the drawer must never cover the focused control (WCAG 2.4.11), also after the window narrows from column to overlay width.
const sweep=async(page:Page,tabs=60)=>{const covered:string[]=[];for(let i=0;i<tabs;i++){await page.keyboard.press('Tab');const name=await page.evaluate(()=>{const a=document.activeElement as HTMLElement,d=document.getElementById('queue-drawer')!;if(d.hidden||d.contains(a)||a===document.body)return '';const r=a.getBoundingClientRect(),q=d.getBoundingClientRect();return r.right>q.left&&r.left<q.right&&r.bottom>q.top&&r.top<q.bottom?(a.getAttribute('aria-label')||a.textContent||a.tagName).trim():'';});if(name)covered.push(name);}return covered;};

test('a drawer open as a column closes when the window narrows to overlay width with focus on the page, and Tab never reaches a control under it',async({page})=>{
 await open(page);const drawer=drawerOf(page);
 await queueButton(page).click();await expect(drawer).toBeVisible();
 await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).focus();await page.setViewportSize({width:1024,height:720});
 await expect.soft(drawer,'focus is on the page, so the overlay would cover it').toBeHidden();
 expect(await sweep(page),'controls focused while the drawer covered them').toEqual([]);
 await page.setViewportSize({width:1440,height:1000});await queueButton(page).click();await expect(drawer).toBeFocused();
 await page.setViewportSize({width:1024,height:720});await expect(drawer,'focus is in the drawer, so it stays open over the page').toBeVisible();
 expect(await sweep(page),'controls focused while the drawer covered them').toEqual([]);
});

test('with the drawer open as a column, the undo toast and the busy indicator sit left of it',async({page})=>{
 await open(page);const drawer=drawerOf(page);
 await queueButton(page).click();await expect(drawer).toBeVisible();await drawer.evaluate(d=>Promise.all(d.getAnimations().map(a=>a.finished)));const d=await box(page,'#queue-drawer');
 await page.getByRole('button',{name:'Xóa đoạn',exact:true}).first().click();await expect(page.locator('.toast')).toBeVisible();
 const t=await box(page,'.toast');expect(t.x+t.width,'the toast ends left of the drawer').toBeLessThanOrEqual(d.x);
 await page.evaluate(()=>{const w=window as any;w.__gate=new Promise(r=>{w.__open=r;});});
 await drawer.getByRole('button',{name:'Làm mới'}).click();await expect(page.locator('.busy-indicator')).toBeVisible();
 const b=await box(page,'.busy-indicator');await page.evaluate(()=>(window as any).__open());
 expect(b.x+b.width,'the busy indicator ends left of the drawer').toBeLessThanOrEqual(d.x);
});

test('when a focused drawer button goes away ("Hủy" becomes "Thử lại"), focus stays in the drawer, so Escape still closes it',async({page})=>{
 await open(page);const drawer=drawerOf(page);
 await queueButton(page).click();await expect(drawer).toBeVisible();
 await drawer.getByRole('button',{name:'Hủy',exact:true}).focus();await page.keyboard.press('Enter');
 await expect(drawer.getByRole('button',{name:'Thử lại'})).toBeVisible();await expect(drawer).toBeFocused();
 await page.keyboard.press('Escape');await expect(drawer).toBeHidden();await expect(queueButton(page)).toBeFocused();
});

test('at 1024 px a press on a dialog backdrop does not close the drawer behind the dialog',async({page})=>{
 await page.setViewportSize({width:1024,height:720});await open(page);const drawer=drawerOf(page);
 await queueButton(page).click();await expect(drawer).toBeFocused();
 await page.keyboard.press('Control+k');const palette=page.getByRole('dialog',{name:'Bảng lệnh'});await expect(palette).toBeVisible();
 await page.mouse.click(5,300);await expect(palette).toBeVisible();await expect(drawer).toBeVisible();
 await page.keyboard.press('Escape');await expect(palette).toBeHidden();await expect(drawer).toBeVisible();
});

test('two or more waiting jobs can be cancelled together after a question, and the newest failed takes made again together',async({page})=>{
 await page.addInitScript(()=>{(window as any).__extra=true;});
 await open(page);const drawer=drawerOf(page);await queueButton(page).click();
 const stop=drawer.getByRole('button',{name:'Hủy 2 việc đang chờ'}),again=drawer.getByRole('button',{name:'Tạo lại 2 đoạn lỗi'});
 await expect(stop).toBeVisible();await expect(again).toBeVisible();
 const sent=(cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args.id),cmd);
 page.once('dialog',d=>{expect(d.message()).toContain('Hủy 2 việc đang chờ?');void d.dismiss();});
 await stop.click();await expect(stop).toBeVisible();expect(await sent('cancel_queued')).toHaveLength(0);
 page.once('dialog',d=>void d.accept());
 await stop.click();await expect(stop).toBeHidden();expect(await sent('cancel_queued')).toHaveLength(1);expect(await sent('cancel_job')).toHaveLength(0);
 await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Câu đã sửa.');
 await again.click();await expect(again).toBeHidden();
 const made=await page.evaluate(()=>(window as any).__calls.filter((x:any)=>x.cmd==='enqueue_job').map((x:any)=>[x.args.kind,x.args.payload.segment_id,x.args.payload.text]));
 expect(made,'each failed segment once, with its text as it is now').toEqual([['tts','1','Câu đã sửa.'],['tts','2','Câu 2.']]);expect(await sent('retry_job')).toHaveLength(0);
 await expect(drawer).toBeVisible();
});
test('one waiting or failed job keeps only its own buttons',async({page})=>{
 await open(page);const drawer=drawerOf(page);await queueButton(page).click();await expect(drawer.locator('.job-row')).toHaveCount(2);
 await expect(drawer.locator('.queue-bulk')).toHaveCount(0);
});
