import {test,expect} from '@playwright/test';
import {expectHeard,listen} from './heard';
import type {Page} from '@playwright/test';
const palette=(page:Page)=>page.getByRole('dialog',{name:'Bảng lệnh'}),box=(page:Page)=>page.getByRole('combobox',{name:'Gõ để tìm lệnh'}),sheet=(page:Page)=>page.getByRole('dialog',{name:'Phím tắt'});
const composer=(page:Page)=>page.getByRole('textbox',{name:'Nội dung cần đọc'}),current=(page:Page)=>page.locator('.topbar [aria-current=page]');
const withSegment=async(page:Page)=>{await page.goto('/');await composer(page).fill('Một câu.');await page.getByRole('button',{name:'Thêm vào bài'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();};

test('? opens the shortcut sheet outside text fields only, lists the real shortcuts, and Escape returns focus',async({page})=>{
 await withSegment(page);const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});
 await text.fill('');await page.keyboard.type('Hỏi?');await expect(text).toHaveValue('Hỏi?');await expect(sheet(page)).toHaveCount(0);
 const speaker=page.getByRole('textbox',{name:'Nhân vật đoạn 1'});await speaker.focus();await page.keyboard.type('?');await expect(sheet(page)).toHaveCount(0);
 await page.getByRole('button',{name:'Cài đặt',exact:true}).focus();await page.keyboard.press('Shift+Slash');await expect(sheet(page)).toBeVisible();
 await expect(sheet(page).locator('dt')).toHaveText(['Ctrl+K','Ctrl+P','?','Ctrl+S','Ctrl+Z','Ctrl+Shift+Z hoặc Ctrl+Y','Esc','Ctrl+V','Space','1–9','Alt+↑ hoặc Alt+↓','Ctrl+Enter','Ctrl+Shift+Enter','Ctrl+Shift+F','← hoặc →','Esc','Ctrl+F','Enter hoặc Shift+Enter','Space','Ctrl+bấm','Ctrl+Enter','Enter hoặc Ctrl+S','Esc']);
 await expect(sheet(page)).toContainText('Mở bảng lệnh');await expect(sheet(page)).toContainText('Tìm trong bản chép lời');
 await page.keyboard.press('Escape');await expect(sheet(page)).toHaveCount(0);await expect(page.getByRole('button',{name:'Cài đặt',exact:true})).toBeFocused();
});
test('the shortcuts the sheet lists work: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z and Ctrl+F on the transcript page',async({page})=>{
 await withSegment(page);const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'}),start=composer(page);
 await page.keyboard.press('Control+z');await expect(text).toHaveCount(0);await expect(start).toBeVisible();
 await page.keyboard.press('Control+y');await expect(text).toBeVisible();
 await page.keyboard.press('Control+z');await expect(text).toHaveCount(0);await page.keyboard.press('Control+Shift+z');await expect(text).toBeVisible();
 // Deleting the only segment ends on the same page with the focus in its box, where Ctrl+Z still brings the segment back. Words typed in that box have an undo of their own.
 await page.getByRole('button',{name:'Xóa đoạn',exact:true}).focus();await page.keyboard.press('Enter');await expect(start).toBeFocused();await page.keyboard.press('Control+z');await expect(text).toBeVisible();
 await page.keyboard.press('Control+z');await expect(start).toBeFocused();await page.keyboard.type('a');await page.keyboard.press('Control+z');await expect(start).toHaveValue('');await expect(text).toHaveCount(0);await page.keyboard.press('Control+y');await expect(start).toHaveValue('a');
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Tự gõ từng dòng'}).click();await page.keyboard.press('Control+f');await expect(page.getByLabel('Tìm trong bản chép lời')).toBeFocused();
});
test('Ctrl+K opens the palette, filters without tone marks, runs with arrows and Enter, and Escape returns focus',async({page})=>{
 await listen(page);await withSegment(page);const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});
 await text.focus();await page.keyboard.press('Control+k');await expect(palette(page)).toBeVisible();await expect(box(page)).toBeFocused();
 await expect(palette(page).getByRole('option')).toHaveCount(20);await expect(palette(page)).not.toContainText('Nhấn ?');
 await box(page).fill('cai dat');await expect(palette(page).getByRole('option')).toHaveText(['Mở Cài đặt']);
 await box(page).fill('giong');await expect(palette(page).getByRole('option').locator('>span')).toHaveText(['Đi tới Giọng','Tạo giọng của bạn','Tạo giọng tất cả']);await expect(palette(page).getByRole('option').first()).toHaveAttribute('aria-selected','true');
 await box(page).fill('HANG doi');await expect(palette(page).getByRole('option')).toHaveText(['Mở Hàng đợi']);
 await box(page).fill('xyz');await expect(palette(page).getByRole('option')).toHaveCount(0);await expect(palette(page)).toContainText('Không có lệnh nào khớp');await expectHeard(page,'Không có lệnh nào khớp');
 await page.keyboard.press('Escape');await expect(palette(page)).toHaveCount(0);await expect(text).toBeFocused();
 await page.keyboard.press('Control+k');await box(page).fill('');await page.keyboard.press('ArrowDown');await page.keyboard.press('ArrowDown');
 await expect(palette(page).getByRole('option').nth(2)).toHaveAttribute('aria-selected','true');await expect(box(page)).toHaveAttribute('aria-activedescendant',/.+/);
 await page.keyboard.press('ArrowUp');await page.keyboard.press('ArrowUp');await page.keyboard.press('ArrowUp');await expect(palette(page).getByRole('option').last()).toHaveAttribute('aria-selected','true');
 await box(page).fill('chep loi');await page.keyboard.press('Enter');await expect(palette(page)).toHaveCount(0);await expect(current(page)).toHaveAccessibleName('Chép lời');
 await page.keyboard.press('Control+k');await page.keyboard.press('Control+k');await expect(palette(page)).toHaveCount(0);
});
test('the palette goes to each page, opens the queue and the voice library, and adds a segment from any page',async({page})=>{
 await page.goto('/');await expect(page.getByRole('navigation')).toBeVisible();
 for(const [query,name] of [['chep loi','Chép lời'],['di toi giong','Giọng'],['tao giong cua ban','Giọng'],['hang doi','Giọng'],['mo thu vien','Thư viện'],['cai dat','Cài đặt'],['di toi doc','Đọc']]){
  await page.keyboard.press('Control+k');await box(page).fill(query);await page.keyboard.press('Enter');await expect(current(page)).toHaveAccessibleName(name);
  if(query==='hang doi')await expect(page.getByRole('complementary',{name:'Hàng đợi'})).toBeVisible(); // "Mở Hàng đợi" opens the queue drawer on the page the user is on
  if(query==='tao giong cua ban')await expect(page.getByRole('heading',{name:'Tạo giọng',exact:true})).toBeFocused();
 }
 await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await page.keyboard.press('Control+k');await box(page).fill('them doan');await page.keyboard.press('Enter');
 await expect(current(page)).toHaveAccessibleName('Đọc');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.keyboard.press('Control+k');await box(page).fill('them doan');await palette(page).getByRole('option',{name:'Thêm đoạn',exact:true}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toBeVisible();
});
test('commands the app would disable show the same reason and do nothing',async({page})=>{
 await withSegment(page);
 await page.keyboard.press('Control+k');
 const gen=palette(page).getByRole('option',{name:/Tạo giọng tất cả/}),one=palette(page).getByRole('option',{name:/Tạo thêm một bản đọc cho đoạn đang chọn/}),out=palette(page).getByRole('option',{name:/Lưu âm thanh/});
 for(const o of [gen,one])await expect(o).toHaveAttribute('aria-disabled','true');await expect(out).toHaveAttribute('aria-disabled','true');
 await expect(gen).toContainText('Cần bản desktop để tạo giọng');await expect(out).toContainText('Cần bản desktop để lưu');
 await expect(page.getByRole('button',{name:'Tạo giọng tất cả'})).toBeDisabled();await expect(page.getByRole('button',{name:'Lưu âm thanh',exact:true})).toBeDisabled();
 await expect(palette(page).getByRole('option',{name:'Thêm đoạn',exact:true})).not.toHaveAttribute('aria-disabled','true');
 await box(page).fill('luu am thanh');await page.keyboard.press('Enter');await expect(palette(page)).toBeVisible();
 await out.click({force:true});await expect(palette(page)).toBeVisible();
});
test('the palette and the sheet do not open over another dialog',async({page})=>{
 await withSegment(page);await page.getByRole('button',{name:'Dán nhiều đoạn',exact:true}).click();const add=page.getByRole('dialog',{name:'Dán nhiều đoạn'});await expect(add).toBeVisible();
 await page.keyboard.press('Control+k');await expect(palette(page)).toHaveCount(0);await page.getByRole('button',{name:'Đóng dán nhiều đoạn'}).focus();await page.keyboard.press('Shift+Slash');await expect(sheet(page)).toHaveCount(0);
 await expect(add).toBeVisible();
 // The same keys do work once the dialog is closed, so the checks above are about the dialog and not about dead keys.
 await page.getByRole('button',{name:'Đóng dán nhiều đoạn'}).click();await expect(add).toHaveCount(0);
 await page.keyboard.press('Control+k');await expect(palette(page)).toBeVisible();await page.keyboard.press('Escape');
 await page.getByRole('button',{name:'Cài đặt',exact:true}).focus();await page.keyboard.press('Shift+Slash');await expect(sheet(page)).toBeVisible();
});
test('enabled commands call the existing generate and save handlers',async({page})=>{
 await page.addInitScript(()=>{
  // The two segments start without audio; a voice job ends at once and adds its take to the stored project, as the host does.
  const w=window as any,calls:any[]=[],jobs:any[]=[],copy=(v:unknown)=>JSON.parse(JSON.stringify(v));w.isTauri=true;w.__calls=calls;
  const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:'2026-01-01T00:00:00Z'});
  const seg=(id:string)=>({id,text:'Câu '+id+'.',normalized_text:'Câu '+id+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[] as any[],selected_take_id:null as string|null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
  const project={id:'p1',name:'Bảng lệnh',updated_at:'2026-01-01T00:00:00Z',revision:1,segments:[seg('1'),seg('2')],transcript:[],dictionary:{},source_asset_id:null};
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){case 'list_projects':return [project];case 'load_project':return copy(project);case 'list_jobs':return copy(jobs);case 'list_voices':return [];
    case 'list_models':return [{id:'vieneu-v3',name:'VieNeu',engine:'vieneu',installed:true,revision:'1',license:'',description:''}];case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};case 'save_project':return {...copy(args.project),revision:++project.revision};
    case 'enqueue_job':{const j={id:'j'+calls.length,kind:args.kind,project_id:'p1',payload:args.payload,status:'succeeded',progress:1,error:null,result:null,created_at:'2026-01-01T00:00:00Z',updated_at:'2026-01-01T00:00:00Z'},s=args.kind==='tts'&&project.segments.find(x=>x.id===args.payload.segment_id);
     if(s){const t=take(j.id);s.takes.push(t);s.selected_take_id??=t.id;project.revision++;}jobs.unshift(j);return copy(j);}
    case 'plugin:dialog|save':return 'C:/x/ban-xuat.wav';default:return null;}}};
 });
 const jobs=()=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='enqueue_job').map((c:any)=>[c.args.kind,c.args.payload.segment_id??null]));
 await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toBeVisible();
 await page.keyboard.press('Control+k');await expect(palette(page).getByRole('option',{name:/Tạo giọng tất cả/})).not.toHaveAttribute('aria-disabled','true');
 await box(page).fill('tao giong tat ca');await page.keyboard.press('Enter');await expect.poll(jobs).toEqual([['tts','1'],['tts','2']]);
 await expect(page.getByRole('button',{name:'Tạo bản đọc mới',exact:true})).toHaveCount(2); // both takes have arrived
 await page.getByRole('textbox',{name:'Nội dung đoạn 2'}).click();await page.keyboard.press('Control+k');await box(page).fill('tao them');await page.keyboard.press('Enter');
 await expect.poll(jobs).toEqual([['tts','1'],['tts','2'],['tts','2']]);
 await page.keyboard.press('Control+k');await box(page).fill('luu am thanh');await page.keyboard.press('Enter');
 await expect.poll(jobs).toEqual([['tts','1'],['tts','2'],['tts','2'],['render',null]]);
});
test('? typed with AltGr (Ctrl+Alt on Windows) opens the sheet, while Ctrl+? or Alt+? alone and AltGr+? in a text field do not',async({page})=>{
 await withSegment(page);await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).focus();await page.keyboard.press('Control+Alt+?');await expect(sheet(page)).toHaveCount(0);
 const nav=page.getByRole('button',{name:'Cài đặt',exact:true});await nav.focus();
 for(const combo of ['Control+?','Alt+?']){await page.keyboard.press(combo);await expect(sheet(page)).toHaveCount(0);}
 await page.keyboard.press('Control+Alt+?');await expect(sheet(page)).toBeVisible();
 await page.keyboard.press('Escape');await expect(sheet(page)).toHaveCount(0);await expect(nav).toBeFocused();
});
test('Ctrl+K closes the palette from its close button too, not only from the filter',async({page})=>{
 await withSegment(page);const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await text.focus();
 await page.keyboard.press('Control+k');await expect(box(page)).toBeFocused();await page.keyboard.press('Shift+Tab');await expect(palette(page).getByRole('button',{name:'Đóng bảng lệnh'})).toBeFocused();
 await page.keyboard.press('Control+k');await expect(palette(page)).toHaveCount(0);await expect(text).toBeFocused();
});
test('Ctrl+Alt+K (AltGr+K) neither opens nor closes the palette, and Meta+? does not open the sheet',async({page})=>{
 await withSegment(page);await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).focus();
 await page.keyboard.press('Control+Alt+k');await expect(palette(page)).toHaveCount(0);
 await page.keyboard.press('Control+k');await expect(box(page)).toBeFocused();
 await page.keyboard.press('Control+Alt+k');await expect(palette(page)).toBeVisible();await page.keyboard.press('Control+k');await expect(palette(page)).toHaveCount(0);
 await page.getByRole('button',{name:'Cài đặt',exact:true}).focus();await page.keyboard.press('Meta+?');await expect(sheet(page)).toHaveCount(0);
 await page.keyboard.press('Shift+Slash');await expect(sheet(page)).toBeVisible();
});
test('End highlights the last command and Home the first, and aria-activedescendant follows',async({page})=>{
 await withSegment(page);await page.keyboard.press('Control+k');await expect(palette(page).getByRole('option').first()).toBeVisible();
 const options=palette(page).getByRole('option');
 await page.keyboard.press('End');await expect(options.last()).toHaveAttribute('aria-selected','true');await expect(box(page)).toHaveAttribute('aria-activedescendant',(await options.last().getAttribute('id'))!);
 await page.keyboard.press('Home');await expect(options.first()).toHaveAttribute('aria-selected','true');await expect(box(page)).toHaveAttribute('aria-activedescendant',(await options.first().getAttribute('id'))!);
 await expect(palette(page).locator('[aria-selected=true]')).toHaveCount(1);
});
