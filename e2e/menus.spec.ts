import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
// The two kinds of menu button. A `disclosure` (aria-expanded, aria-controls, no menu roles, because its items are native fields) holds "Tùy chọn lưu" in the dock and "Tùy chọn" on the transcribing page;
// a `menu` is the segment menu (from "Kind menu" on). The reading choices that once sat in such a disclosure are plain checkboxes in the "Chỉnh" panel. Tauri is mocked with the 12-segment fixture.
const PROJECT=JSON.parse(readFileSync('e2e/fixtures/script-12.json','utf8'));
const mock=(o:{project:string;whisper:boolean}):void=>{
 const w=window as any;w.isTauri=true;w.__clicks=0;w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 addEventListener('click',e=>{if(e.isTrusted&&(e as MouseEvent).detail>0)w.__clicks++;},true); // a trusted mouse click; Enter and Space on a button have detail 0
 const project:any=JSON.parse(o.project),ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return ipc(project);
   case 'list_voices':case 'list_jobs':return [];
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',kind:'model',installed:true,revision:'r',license:'Apache-2.0',description:''},{id:'whisper-small',name:'Chép lời nhanh',engine:'stt',kind:'model',installed:o.whisper,revision:'r',license:'MIT',description:''}];
   case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,message:''};
   case 'save_project':return {...ipc(args.project),revision:args.project.revision+1};
   default:return null;}}};
};
const open=async(page:Page,d:{whisper?:boolean;reduce?:boolean;width?:number}={})=>{
 await page.setViewportSize({width:d.width??1440,height:960});
 if(d.reduce)await page.emulateMedia({reducedMotion:'reduce'});
 await page.addInitScript(mock,{project:JSON.stringify(PROJECT),whisper:d.whisper??true});await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 12'})).toBeAttached();
 await page.evaluate(()=>{(window as any).__clicks=0;}); // the scenario starts here, not at the setup clicks
};
const dock=(page:Page)=>page.locator('#audio-dock');
const options=(page:Page)=>dock(page).getByRole('button',{name:'Tùy chọn lưu',exact:true});
const format=(page:Page)=>page.getByRole('combobox',{name:'Định dạng âm thanh'});
const loudness=(page:Page)=>page.getByRole('checkbox',{name:'Cân âm lượng'});
const subtitles=(page:Page)=>page.getByRole('button',{name:'Lưu phụ đề (SRT)'});
const english=(page:Page)=>page.getByRole('checkbox',{name:'Đọc từ tiếng Anh'});
const whisper=(page:Page)=>page.getByRole('checkbox',{name:'Tự nghe kiểm'});
const panelButton=(page:Page)=>page.getByRole('button',{name:'Chỉnh',exact:true});
const clicks=(page:Page)=>page.evaluate(()=>(window as any).__clicks as number);
const stored=(page:Page,key:string)=>page.evaluate(k=>localStorage.getItem(k),key);

test('the save options: each one in 2 clicks, state kept; Escape returns focus',async({page})=>{
 await open(page);
 await expect(options(page)).toHaveAttribute('aria-expanded','false');await expect(dock(page).getByRole('button',{name:'Lưu âm thanh',exact:true})).toBeVisible();
 for(const hidden of [format(page),loudness(page),subtitles(page)])await expect(hidden,'a closed panel leaves its options out of the page').toHaveCount(0);
 // A disclosure, not a menu: aria-controls names the panel and nothing carries a menu role or aria-haspopup.
 await options(page).click();await expect(options(page)).toHaveAttribute('aria-expanded','true');
 const panel=page.locator(`[id="${await options(page).getAttribute('aria-controls')}"]`);
 await expect(panel).toBeVisible();await expect(panel.getByRole('combobox')).toHaveCount(1);await expect(panel.getByRole('checkbox')).toHaveCount(1);await expect(panel.getByRole('button')).toHaveCount(1);
 await expect(dock(page).locator('.export-controls').locator('[role=menu],[role=menuitem],[aria-haspopup]')).toHaveCount(0);
 // Each option costs the opening click plus one: 2 clicks in all.
 const was=await loudness(page).isChecked();await loudness(page).click();expect(await clicks(page)).toBe(2);await expect(loudness(page)).toBeChecked({checked:!was});
 await format(page).selectOption('wav');
 await expect(options(page),'choosing an option leaves the panel open').toHaveAttribute('aria-expanded','true');
 // Escape closes it and returns focus to the button; the choices are kept when it opens again.
 await loudness(page).focus();await page.keyboard.press('Escape');
 await expect(options(page)).toBeFocused();await expect(options(page)).toHaveAttribute('aria-expanded','false');await expect(loudness(page)).toHaveCount(0);
 await options(page).click();
 await expect(format(page)).toHaveValue('wav');await expect(loudness(page)).toBeChecked({checked:!was});
 // A click outside closes it too, and focus that was in the panel goes back to the button instead of to nothing.
 await loudness(page).focus();await page.mouse.click(5,400);
 await expect(options(page)).toHaveAttribute('aria-expanded','false');await expect(options(page)).toBeFocused();
});

test('keyboard: Enter opens, Tab walks the options and the next Tab leaves and closes the panel',async({page})=>{
 await open(page);await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const more=page.locator('.stt-options').getByRole('button',{name:'Tùy chọn',exact:true}),speakers=page.getByRole('checkbox',{name:'Phân biệt người nói'});
 await speakers.check();await page.evaluate(()=>{(window as any).__clicks=0;});
 await speakers.focus();await page.keyboard.press('Tab');await expect(more).toBeFocused();
 await page.keyboard.press('Enter');await expect(more).toHaveAttribute('aria-expanded','true');await expect(more).toBeFocused();
 for(const name of ['Ngôn ngữ chép lời','Độ chính xác chép lời','Số người nói']){await page.keyboard.press('Tab');await expect(page.getByRole('combobox',{name})).toBeFocused();}
 await expect(more).toHaveAttribute('aria-expanded','true');
 await page.keyboard.press('Tab');await expect(page.getByRole('button',{name:'Tự gõ từng dòng'})).toBeFocused();
 await expect(more).toHaveAttribute('aria-expanded','false');
 expect(await clicks(page),'no mouse click was needed').toBe(0);
});

test('the reading choices are checkboxes in the "Chỉnh" panel and are kept; Whisper needs its pack; Ctrl+Shift+F toggles the panel',async({page})=>{
 await open(page);
 await expect(page.locator('label.check',{has:english(page)})).toHaveAttribute('title',/^Từ tiếng Anh xen trong câu/);
 await english(page).check();await whisper(page).check();expect(await stored(page,'thanh-am-codeswitch')).toBe('1');expect(await stored(page,'thanh-am-check')).toBe('1');
 await expect(panelButton(page)).toHaveAttribute('title',/\(Ctrl\+Shift\+F\)$/);await expect(panelButton(page)).toHaveAttribute('aria-pressed','true');
 await page.keyboard.press('Control+Shift+F');await expect(panelButton(page)).toHaveAttribute('aria-pressed','false');await expect(english(page)).toHaveCount(0);expect(await stored(page,'thanh-am-panel')).toBe('0');
 await page.keyboard.press('Control+Shift+F');await expect(panelButton(page)).toHaveAttribute('aria-pressed','true');await expect(english(page)).toBeChecked();await expect(whisper(page)).toBeChecked();
});
test('without its pack "Tự nghe kiểm" is off and says which pack it needs',async({page})=>{
 await open(page,{whisper:false});
 await expect(whisper(page)).toBeDisabled();await expect(whisper(page)).not.toBeChecked();await expect(page.locator('label.check',{has:whisper(page)})).toHaveAttribute('title','Cần gói Chép lời nhanh: tải trong Cài đặt');
});

test('Ctrl+K from an option opens the palette and Escape gives focus back to the option',async({page})=>{
 await open(page);await options(page).click();
 await loudness(page).focus();await page.keyboard.press('Control+k');
 const palette=page.getByRole('dialog',{name:'Bảng lệnh'});await expect(palette).toBeVisible();
 await page.keyboard.press('Escape');await expect(palette).toHaveCount(0);await expect(loudness(page)).toBeFocused();
});

test('"?" from an option opens the shortcut sheet and Escape gives focus back to the option',async({page})=>{
 await open(page);await options(page).click();
 await subtitles(page).focus();await page.keyboard.press('?');
 const sheet=page.getByRole('dialog',{name:'Phím tắt'});await expect(sheet).toBeVisible();
 await page.keyboard.press('Escape');await expect(sheet).toHaveCount(0);await expect(subtitles(page)).toBeFocused();
});

test('a click inside the palette opened from an option keeps the panel, and Escape gives focus back to the option',async({page})=>{
 await open(page);await options(page).click();
 await loudness(page).focus();await page.keyboard.press('Control+k');
 const palette=page.getByRole('dialog',{name:'Bảng lệnh'});await expect(palette).toBeVisible();
 await palette.getByRole('combobox').click();
 await page.keyboard.press('Escape');await expect(palette).toHaveCount(0);await expect(loudness(page)).toBeFocused();
});

test('with reduced motion the panel animates nothing, and the focus ring is drawn on an option',async({page})=>{
 await open(page,{reduce:true});
 await options(page).click();
 const motion=await dock(page).locator('.menu-panel').evaluate(p=>{const c=getComputedStyle(p);return [c.transitionDuration,c.animationName] as const;});
 expect(motion[0].split(',').every(d=>parseFloat(d)===0),`transition ${motion[0]}`).toBe(true);expect(motion[1]).toBe('none');
 await page.keyboard.press('Tab');await expect(format(page)).toBeFocused();
 expect(await format(page).evaluate(e=>getComputedStyle(e).outlineStyle),'focus ring on an option').toBe('solid');
});

for(const width of [456,1440])test(`the panel stays inside the window at ${width} px`,async({page})=>{
 await open(page,{width});await options(page).click();
 const box=(await dock(page).locator('.menu-panel').boundingBox())!;
 expect(box.x,'left edge').toBeGreaterThanOrEqual(0);expect(box.x+box.width,'right edge').toBeLessThanOrEqual(width);expect(box.y,'top edge').toBeGreaterThanOrEqual(0);
});

// Kind `menu`: the menu button of a segment holds these six items.
const NAMES=['Chia đoạn tại con trỏ','Gộp với đoạn sau','Chèn khoảng nghỉ 0,5 giây tại con trỏ','Chèn tiếng thở dài tại con trỏ','Đưa đoạn lên','Đưa đoạn xuống'];
const row=(page:Page,n:number)=>page.locator('.segment').nth(n-1);
const more=(page:Page,n:number)=>row(page,n).getByRole('button',{name:`Thao tác khác cho đoạn ${n}`,exact:true});
const item=(page:Page,n:number,name:string)=>row(page,n).getByRole('menuitem',{name,exact:true});
const area=(page:Page,n:number)=>page.getByRole('textbox',{name:`Nội dung đoạn ${n}`,exact:true});
const expanded=(page:Page,n:number,v:'true'|'false')=>expect(more(page,n)).toHaveAttribute('aria-expanded',v);

test('menu: an aria-disabled item keeps the menu open and focus where it is, by click, Enter and Space',async({page})=>{
 await open(page);
 await more(page,12).click();await expanded(page,12,'true');
 const merge=item(page,12,'Gộp với đoạn sau');await expect(merge).toHaveAttribute('aria-disabled','true');await expect(merge).toHaveAccessibleDescription('Không có đoạn sau để gộp');
 await merge.focus();await merge.click({force:true});await page.keyboard.press('Enter');await page.keyboard.press('Space');
 await expanded(page,12,'true');await expect(merge).toBeFocused();await expect(page.locator('.segment')).toHaveCount(12);
 await page.keyboard.press('Escape');await expanded(page,12,'false');await expect(more(page,12)).toBeFocused(); // Escape still closes it
});

test('menu: focus goes back to the button only when it was still inside the menu',async({page})=>{
 await open(page);
 // Inside the menu, then a click on a spot that takes no focus: the focus would be lost, so it returns to the button.
 await more(page,6).click();await expect(item(page,6,NAMES[0])).toBeFocused();await page.locator('.script-footer>span').click();
 await expanded(page,6,'false');await expect(more(page,6)).toBeFocused();
 // A click on another field closes the menu and keeps the focus where the click put it.
 await more(page,6).click();await area(page,9).click();
 await expanded(page,6,'false');await expect(area(page,9)).toBeFocused();
 // An item that moves focus on purpose keeps it: the pause item puts the caret back in the text.
 await area(page,6).click();await more(page,6).click();await item(page,6,NAMES[2]).click();
 await expanded(page,6,'false');await expect(area(page,6)).toBeFocused();await expect(area(page,6)).toHaveValue(/\[nghỉ 0\.5s\]/);
});

test('menu: the items are not tab stops; Tab leaves and closes the menu, and so does Shift+Tab, which lands on the button',async({page})=>{
 await open(page);
 await more(page,6).focus();await page.keyboard.press('Enter');await expect(row(page,6).getByRole('menuitem')).toHaveCount(6);
 expect(await row(page,6).getByRole('menuitem').evaluateAll(l=>l.map(i=>(i as HTMLElement).tabIndex))).toEqual([-1,-1,-1,-1,-1,-1]);
 await page.keyboard.press('Tab');
 await expanded(page,6,'false');expect(await page.evaluate(()=>!!document.activeElement?.closest('.menu-panel')),'focus is outside the menu').toBe(false);await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 7',exact:true})).toBeFocused(); // the next stop after the toolbar
 await more(page,6).focus();await page.keyboard.press('Enter');await expect(item(page,6,NAMES[0])).toBeFocused();
 await page.keyboard.press('ArrowDown');await page.keyboard.press('ArrowDown');await page.keyboard.press('Shift+Tab'); // from the third item, not only from the first
 await expanded(page,6,'false');await expect(more(page,6)).toBeFocused();
});

test('menu: the items exist only while it is open, and aria-controls always names the panel',async({page})=>{
 await open(page);
 const id=await more(page,6).getAttribute('aria-controls');expect(id).toBeTruthy();
 const panel=page.locator(`[id="${id}"]`);
 await expect(panel).toHaveCount(1);await expect(panel).toBeHidden();await expect(panel).toHaveAttribute('role','menu');await expect(panel).toHaveAttribute('aria-label','Thao tác khác cho đoạn 6');
 expect(await panel.evaluate(p=>p.childElementCount),'a closed menu holds nothing').toBe(0);await expect(page.getByRole('menuitem')).toHaveCount(0);
 await more(page,6).click();
 await expect(panel).toBeVisible();expect(await panel.evaluate(p=>p.childElementCount)).toBe(6);
 expect(await row(page,6).getByRole('menuitem').evaluateAll(l=>l.map(i=>i.textContent))).toEqual(NAMES);
 await page.keyboard.press('Escape');
 await expect(panel).toHaveCount(1);await expect(panel).toBeHidden();expect(await panel.evaluate(p=>p.childElementCount)).toBe(0);
});

test('menu: ArrowDown opens on the first item and ArrowUp on the last; Home, End and the arrows move inside; the focus ring is drawn',async({page})=>{
 await open(page);
 await more(page,6).focus();await page.keyboard.press('ArrowUp');
 await expanded(page,6,'true');await expect(item(page,6,NAMES[5])).toBeFocused();
 expect(await item(page,6,NAMES[5]).evaluate(e=>getComputedStyle(e).outlineStyle),'focus ring on an item').toBe('solid');
 await page.keyboard.press('Home');await expect(item(page,6,NAMES[0])).toBeFocused();
 await page.keyboard.press('End');await expect(item(page,6,NAMES[5])).toBeFocused();
 await page.keyboard.press('ArrowDown');await expect(item(page,6,NAMES[0])).toBeFocused();
 await page.keyboard.press('ArrowUp');await expect(item(page,6,NAMES[5])).toBeFocused();
 await page.keyboard.press('ArrowUp');await expect(item(page,6,NAMES[4])).toBeFocused();
 await page.keyboard.press('Escape');await expanded(page,6,'false');await expect(more(page,6)).toBeFocused();
 await page.keyboard.press('ArrowDown');await expanded(page,6,'true');await expect(item(page,6,NAMES[0])).toBeFocused();
});

test('menu: Home and End on the closed button open nothing; the toolbar around it moves along its buttons',async({page})=>{
 await open(page);
 await more(page,6).focus();await page.keyboard.press('Home');
 await expect(row(page,6).getByRole('button',{name:'Tạo bản đọc mới',exact:true})).toBeFocused();await expanded(page,6,'false');
 await page.keyboard.press('End');await expect(more(page,6)).toBeFocused();await expanded(page,6,'false');
 await expect(page.getByRole('menuitem')).toHaveCount(0);
});

// Every item that changes or moves the row leaves focus on something sensible, never <body>: the button of the row the item ends in (a row that moves keeps its focus too), the text for the pause mark.
const AFTER:[string,(n:number)=>string,number][]=[ // [item, the button that holds focus afterwards, segments afterwards]
 [NAMES[0],n=>`Thao tác khác cho đoạn ${n}`,13],[NAMES[1],n=>`Thao tác khác cho đoạn ${n}`,11],[NAMES[4],n=>`Thao tác khác cho đoạn ${n-1}`,12],[NAMES[5],n=>`Thao tác khác cho đoạn ${n+1}`,12]];
for(const [name,button,count] of AFTER)test(`menu: after "${name}" the menu is closed and focus is on the button of the row, not on the page`,async({page})=>{
 await open(page);
 await area(page,5).click();await page.keyboard.press('Control+Home');for(let i=0;i<10;i++)await page.keyboard.press('ArrowRight'); // the caret is inside the text, for the split
 await more(page,5).click();await item(page,5,name).click();
 await expect(page.locator('.segment')).toHaveCount(count);
 await expect(page.getByRole('menuitem')).toHaveCount(0);
 await expect(page.getByRole('button',{name:button(5),exact:true})).toBeFocused();
 expect(await page.evaluate(()=>document.activeElement===document.body)).toBe(false);
});
for(const [name,mark] of [[NAMES[2],/\[nghỉ 0\.5s\] ?X/],[NAMES[3],/\[thở dài\] ?X/]] as const)test(`menu: after "${name}" the menu is closed and the caret is in the text, after the mark`,async({page})=>{
 await open(page);
 await area(page,5).click();await page.keyboard.press('Control+Home');for(let i=0;i<10;i++)await page.keyboard.press('ArrowRight');
 await more(page,5).click();await item(page,5,name).click();
 await expect(page.getByRole('menuitem')).toHaveCount(0);await expect(area(page,5)).toBeFocused();
 await page.keyboard.type('X');await expect(area(page,5)).toHaveValue(mark);
});
