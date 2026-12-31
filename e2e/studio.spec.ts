import {readFileSync} from 'node:fs';
import {test,expect,type Page} from '@playwright/test';
// The words put in the empty page's box become the script, one segment per line.
const write=async(page:Page,text:string)=>{await page.getByRole('textbox',{name:'Nội dung cần đọc'}).fill(text);await page.getByRole('button',{name:'Thêm vào bài'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();};
test('browser preview edits and persists a real project without pretending inference',async({page})=>{
 await page.goto('/');await expect(page.getByText('Bản xem thử trong trình duyệt',{exact:false})).toBeVisible();
 await write(page,'Chuyện của tôi.');
 const text=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await text.fill('Xin chào Việt Nam. Đây là câu chuyện của tôi.');
 await expect(page.getByRole('button',{name:'Tạo giọng tất cả'})).toBeDisabled();
 await expect(page.getByRole('button',{name:'Đã lưu'})).toBeVisible();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await expect(page.getByRole('button',{name:'Mở Chuyện của tôi',exact:true})).toBeVisible();
 await page.reload();await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Xin chào Việt Nam. Đây là câu chuyện của tôi.');
});
test('script import, dictionary and segment controls remain functional',async({page})=>{
 await page.goto('/');await write(page,'Xin chào TP.HCM');await page.getByRole('button',{name:'Dán nhiều đoạn',exact:true}).click();await page.getByRole('textbox',{name:'Nội dung cần thêm'}).fill('Chúng ta kể chuyện.');await page.getByRole('button',{name:'Thêm 1 đoạn',exact:true}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Chúng ta kể chuyện.');await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).click();await page.getByText('Từ điển phát âm',{exact:true}).click();await page.getByRole('textbox',{name:'Từ gốc',exact:true}).fill('TP.HCM');await page.getByRole('textbox',{name:'Cách đọc',exact:true}).fill('Thành phố Hồ Chí Minh');await page.getByRole('button',{name:'Thêm cách đọc'}).click();
 await page.getByText('Chữ sẽ được đọc',{exact:true}).click();await expect(page.locator('.normalization p')).toHaveText('Xin chào Thành phố Hồ Chí Minh (Từ điển phát âm: “TP.HCM” → “Thành phố Hồ Chí Minh”)');await expect(page.locator('.normalization p')).toBeVisible();
 await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await page.getByRole('menuitem',{name:'Đưa đoạn xuống',exact:true}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Chúng ta kể chuyện.');
});
test('Escape closes the add-content dialog and keeps what was typed',async({page})=>{
 await page.goto('/');await write(page,'Một câu.');const open=page.getByRole('button',{name:'Dán nhiều đoạn',exact:true}),dialog=page.getByRole('dialog',{name:'Dán nhiều đoạn'}),box=page.getByRole('textbox',{name:'Nội dung cần thêm'});
 await open.click();await box.fill('Một câu chưa thêm.');await page.keyboard.press('Escape');await expect(dialog).toHaveCount(0);
 await open.click();await expect(box).toHaveValue('Một câu chưa thêm.');
 await dialog.getByText('Mỗi dòng là một đoạn',{exact:false}).click();await expect(page.locator('body')).toBeFocused();await page.keyboard.press('Escape');await expect(dialog).toHaveCount(0);
});
test('navigation, theme and screen sizes have no overflow',async({page})=>{
 await page.goto('/');for(const name of ['Chép lời','Hàng đợi','Thư viện','Cài đặt']){await page.getByRole('button',{name,exact:true}).click();if(name==='Hàng đợi')await expect(page.getByRole('complementary',{name})).toBeVisible();else await expect(page.locator('.topbar [aria-current=page]')).toHaveAccessibleName(name);} // the queue is a drawer, not a page (S3a)
 await expect(page.locator('main h1')).toHaveText('Cài đặt');
 await page.getByText('Thư viện giọng',{exact:true}).click();await expect(page.locator('.voice-form')).toBeVisible(); // the voice library is a section of the settings page; it stays open for the overflow checks below
 await page.getByRole('group',{name:'Giao diện'}).getByRole('button',{name:'Tối',exact:true}).click();await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 for(const width of [1440,1280,960,640]){await page.setViewportSize({width,height:900});expect(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);}
});
test('app dictionary persists, applies to every project and loses to the project dictionary',async({page})=>{
 const shared=async()=>{await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await page.getByText('Từ điển phát âm chung',{exact:true}).click();};
 await page.goto('/');await shared();
 await page.getByRole('textbox',{name:'Từ gốc',exact:true}).fill('TP.HCM');await page.getByRole('textbox',{name:'Cách đọc',exact:true}).fill('Thành phố Hồ Chí Minh');await page.getByRole('button',{name:'Thêm cách đọc'}).click();
 await expect(page.getByText('TP.HCM → Thành phố Hồ Chí Minh')).toBeVisible();await page.reload();await shared();await expect(page.getByText('TP.HCM → Thành phố Hồ Chí Minh')).toBeVisible();
 await page.getByRole('button',{name:'Đọc',exact:true}).click();await write(page,'Xin chào TP.HCM');
 await page.getByText('Chữ sẽ được đọc',{exact:true}).click();await expect(page.locator('.normalization p')).toHaveText('Xin chào Thành phố Hồ Chí Minh (Từ điển phát âm: “TP.HCM” → “Thành phố Hồ Chí Minh”)');await expect(page.locator('.normalization p')).toBeVisible();
 await page.getByText('Từ điển phát âm',{exact:true}).click();await page.getByRole('textbox',{name:'Từ gốc',exact:true}).fill('TP.HCM');await page.getByRole('textbox',{name:'Cách đọc',exact:true}).fill('Sài Gòn');await page.getByRole('button',{name:'Thêm cách đọc'}).click();
 await expect(page.locator('.normalization p')).toHaveText('Xin chào Sài Gòn (Từ điển phát âm: “TP.HCM” → “Sài Gòn”)');await expect(page.locator('.normalization p')).toBeVisible();
});
test('speaker panel, split, merge and undo/redo edit the script',async({page})=>{
 await page.goto('/');await write(page,'Người dẫn: Câu một. Câu hai.\nMai: Dòng sau.');
 await expect(page.getByRole('combobox',{name:'Giọng của Người dẫn'})).toBeVisible();await expect(page.getByRole('combobox',{name:'Giọng của Mai'})).toBeVisible();
 await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await page.getByRole('menuitem',{name:'Chia đoạn tại con trỏ'}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Câu một.');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Câu hai.');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 3'})).toHaveValue('Dòng sau.');
 await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await page.getByRole('menuitem',{name:'Gộp với đoạn sau'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Câu một. Câu hai.');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Dòng sau.');
 await page.keyboard.press('Control+z');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 3'})).toHaveValue('Dòng sau.');
 await page.keyboard.press('Control+Shift+z');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Dòng sau.');
 await page.getByRole('button',{name:'Hoàn tác (Ctrl+Z)'}).click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 3'})).toBeVisible();await expect(page.getByRole('button',{name:'Làm lại (Ctrl+Shift+Z)'})).toBeEnabled();
});
test('transcript rows can be added and deleted and invalid times are rejected',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Tự gõ từng dòng'}).click();await page.getByRole('button',{name:'Thêm dòng'}).click();
 const times=page.locator('.tr-time');await expect(times).toHaveCount(2);await expect(times.nth(0)).toHaveAccessibleName('0:00,000 – 0:01,000');await expect(times.nth(1)).toHaveAccessibleName('0:01,000 – 0:02,000');
 await times.nth(0).click();const end=page.getByLabel('Kết thúc');await end.fill('0:00,000');await end.press('Enter');await expect(end).toHaveAttribute('aria-invalid','true');await expect(page.getByText('Bắt đầu phải nhỏ hơn kết thúc.')).toBeVisible();await expect(page.getByRole('alert')).toHaveCount(0);await end.press('Escape');await expect(times.nth(0)).toHaveAccessibleName('0:00,000 – 0:01,000');await expect(times.nth(0)).toBeFocused();
 await page.getByRole('button',{name:'Xóa dòng'}).first().click();await expect(times).toHaveCount(1);
});
test('transcript find and replace changes every match in one undo step',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Tự gõ từng dòng'}).click();await page.getByRole('button',{name:'Thêm dòng'}).click();
 const texts=page.getByLabel(/^Lời nói tại/);await texts.nth(0).fill('chợ biến thành');await texts.nth(1).fill('Chợ Biến Thành đông vui');
 await page.keyboard.press('Control+f');await expect(page.getByLabel('Tìm trong bản chép lời')).toBeFocused();await page.keyboard.type('biến thành');
 await page.getByLabel('Thay bằng').fill('Bến Thành');await page.getByRole('button',{name:'Thay 2 chỗ',exact:true}).click();
 await expect(page.getByRole('status')).toContainText('Đã thay 2 chỗ');await expect(texts.nth(0)).toHaveValue('chợ Bến Thành');await expect(texts.nth(1)).toHaveValue('Chợ Bến Thành đông vui');
 await page.getByLabel('Tìm trong bản chép lời').fill('');await texts.nth(0).focus();await page.keyboard.press('Control+z');await expect(texts.nth(0)).toHaveValue('chợ biến thành');
});
test('a pause mark is inserted at the cursor',async({page})=>{
 await page.goto('/');await write(page,'Câu một. Câu hai.');
 const box=page.getByRole('textbox',{name:'Nội dung đoạn 1'});await box.click();await page.keyboard.press('Control+Home');for(let i=0;i<8;i++)await page.keyboard.press('ArrowRight');
 await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await page.getByRole('menuitem',{name:'Chèn khoảng nghỉ 0,5 giây tại con trỏ'}).click();await expect(box).toHaveValue('Câu một. [nghỉ 0.5s] Câu hai.');
});
test('project dictionary imports a semicolon CSV in one undo step and exports it with a BOM',async({page})=>{
 await page.goto('/');await write(page,'Một câu.');await page.getByText('Từ điển phát âm',{exact:true}).click();await expect(page.getByRole('button',{name:'Lưu CSV'})).toBeDisabled();
 const chooser=page.waitForEvent('filechooser');await page.getByRole('button',{name:'Nhập CSV'}).click();
 await (await chooser).setFiles({name:'tu-dien.csv',mimeType:'text/csv',buffer:Buffer.from('\uFEFFTừ gốc;Cách đọc\r\nTP.HCM;Thành phố Hồ Chí Minh\r\n"AI; ML";trí tuệ nhân tạo\r\nchỉ một cột\r\n')});
 await expect(page.getByText('Đã nhập CSV: thêm 2, cập nhật 0, bỏ qua 1 dòng không hợp lệ (dòng 4).',{exact:false})).toBeVisible();await expect(page.getByText('TP.HCM → Thành phố Hồ Chí Minh')).toBeVisible();
 const download=page.waitForEvent('download');await page.getByRole('button',{name:'Lưu CSV'}).click();
 expect(readFileSync(await (await download).path(),'utf8')).toBe('\uFEFFTừ gốc,Cách đọc\r\nTP.HCM,Thành phố Hồ Chí Minh\r\n"AI; ML",trí tuệ nhân tạo\r\n');
 await page.keyboard.press('Control+z');await expect(page.getByText('TP.HCM → Thành phố Hồ Chí Minh')).toHaveCount(0);await expect(page.getByText('AI; ML → trí tuệ nhân tạo')).toHaveCount(0);
});
test('speaker panel summarizes diarized rows and merges one speaker into another in one undo step',async({page})=>{
 const row=(i:number,speaker:number,start_ms:number,end_ms:number)=>({id:`r${i}`,start_ms,end_ms,text:`Câu ${i}`,speaker});
 const project={id:'p1',name:'Phỏng vấn',updated_at:new Date().toISOString(),revision:1,segments:[],transcript:[row(1,0,0,4000),row(2,1,4000,6000),row(3,2,6000,9000),row(4,0,9000,10000),row(5,2,10000,11000)],dictionary:{},source_asset_id:null};
 await page.goto('/');await page.evaluate(p=>localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify([p])),project);await page.reload();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const panel=page.getByRole('group',{name:'Người nói'});await expect(panel).toContainText('Người 1');await expect(panel).toContainText('2 dòng · 5 giây');await expect(panel).toContainText('Người 3');
 await expect(page.getByRole('button',{name:'Nghe mẫu Người 1 (cần tệp gốc)'})).toBeDisabled();
 await page.getByRole('combobox',{name:'Gộp Người 3 vào'}).selectOption('Người 1');await page.getByRole('button',{name:'Gộp Người 3 vào Người 1'}).click();
 await expect(page.getByText('Đã gộp 2 dòng của Người 3 vào Người 1.',{exact:false})).toBeVisible();await expect(page.getByRole('combobox',{name:'Gộp Người 3 vào'})).toHaveCount(0);
 await expect(panel).toContainText('4 dòng · 9 giây');
 const chips=page.getByRole('combobox',{name:/^Người nói tại/});await expect(chips.nth(2)).toHaveValue('0');await expect(chips.nth(4)).toHaveValue('0');
 await page.keyboard.press('Control+z');await expect(chips.nth(2)).toHaveValue('2');await expect(page.getByRole('combobox',{name:'Gộp Người 3 vào'})).toBeVisible();
});
test('a half-made "Gộp vào…" choice does not follow you into another project',async({page})=>{
 const row=(i:number,speaker:number)=>({id:`r${i}`,start_ms:i*2000,end_ms:i*2000+1000,text:`Câu ${i}`,speaker});
 const mk=(id:string,name:string)=>({id,name,updated_at:new Date().toISOString(),revision:1,segments:[],transcript:[row(1,0),row(2,1),row(3,2)],dictionary:{},source_asset_id:null});
 await page.goto('/');await page.evaluate(p=>localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify(p)),[mk('p1','Dự án một'),mk('p2','Dự án hai')]);await page.reload();
 const open=async(name:string)=>{await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.rows .row',{hasText:name}).locator('.row-open').click();await page.getByRole('button',{name:'Chép lời',exact:true}).click();};
 await open('Dự án một');await page.getByRole('combobox',{name:'Gộp Người 1 vào'}).selectOption('Người 2');
 await expect(page.getByRole('button',{name:'Gộp Người 1 vào Người 2',exact:true})).toBeEnabled();
 await open('Dự án hai');
 await expect(page.getByRole('combobox',{name:'Gộp Người 1 vào'})).toHaveValue('');await expect(page.getByRole('button',{name:'Gộp Người 1',exact:true})).toBeDisabled();
});
test('pasting a script with "Tên:" labels creates one role per speaker and drops the prefix',async({page})=>{
 await page.goto('/');await write(page,'Mai: Chào anh.\nAnh vẫn khỏe chứ?\n[Nam]: Khỏe, cảm ơn.\nLúc 8:30 gặp lại.');
 await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 1'})).toHaveValue('Mai');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Chào anh.');
 await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 2'})).toHaveValue('Mai');await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 3'})).toHaveValue('Nam');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 3'})).toHaveValue('Khỏe, cảm ơn.');
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 4'})).toHaveValue('Lúc 8:30 gặp lại.');await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 4'})).toHaveValue('Nam');
});
test('overlap marker shows in the transcript',async({page})=>{
 const take={id:'t1',asset_id:'a1',path:'a.wav',duration_ms:1000,sample_rate:24000,created_at:new Date().toISOString(),check:{model:'whisper-small',heard:'xin chào',mismatches:[]}};
 const seg={id:'s1',text:'Xin chào',normalized_text:'Xin chào',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take],selected_take_id:'t1',trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0};
 const project={id:'p1',name:'Họp nhóm',updated_at:new Date().toISOString(),revision:1,segments:[seg],transcript:[{id:'r1',start_ms:0,end_ms:2000,text:'Một',speaker:0,overlap_speaker:1},{id:'r2',start_ms:2000,end_ms:4000,text:'Hai',speaker:1,overlap_speaker:null},{id:'r3',start_ms:4000,end_ms:6000,text:'Ba',speaker:1}],dictionary:{},source_asset_id:null};
 await page.goto('/');await page.evaluate(p=>localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify([p])),project);await page.reload();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const chip=page.getByTitle('Có người nói chồng: Người 2');await expect(chip).toHaveCount(1);await expect(chip).toHaveText('+ Người 2');await expect(page.locator('.overlap-chip')).toHaveCount(1);
});
test('speaker count range is sent as min/max speakers and a fixed count stays a single number',async({page})=>{
 await page.addInitScript(()=>{
  const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;let project:any=null;
  const models=[{id:'whisper-small',installed:true},{id:'diarization',installed:true}];
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return project?[project]:[];case 'list_jobs':case 'list_voices':return [];case 'list_models':return models;case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'create_project':project={id:'p1',name:args.name,updated_at:new Date().toISOString(),revision:0,segments:[],transcript:[],dictionary:{},source_asset_id:null};return project;
    case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
    case 'plugin:dialog|open':return ['C:/a.wav'];case 'import_asset':return {id:'a1',path:args.path,name:'a.wav',duration_ms:1000,sample_rate:16000};
    case 'enqueue_job':return {id:'j1'};default:return null;}}};
 });
 await page.goto('/');await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const options=page.getByRole('button',{name:'Tùy chọn',exact:true}),count=page.getByRole('combobox',{name:'Số người nói'});await options.click();await expect(count).toBeDisabled();await page.getByRole('checkbox',{name:'Phân biệt người nói'}).check();await expect(count).toHaveCount(0); // a click outside closed the options
 const payloads=()=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='enqueue_job').map((c:any)=>c.args.payload));
 for(const [value,expected] of [['3-4',{min_speakers:3,max_speakers:4}],['4-6',{min_speakers:4,max_speakers:6}],['3',{num_speakers:3}],['0',{num_speakers:null}]] as const){
  await options.click();await count.selectOption(value);const before=(await payloads()).length;await page.getByRole('button',{name:'Chọn tệp để chép lời'}).click();
  await expect.poll(async()=>(await payloads()).length).toBe(before+1);const sent=(await payloads()).at(-1);expect(sent).toMatchObject({diarize:true,...expected});
  if('min_speakers' in expected)expect(sent).not.toHaveProperty('num_speakers');else expect(sent).not.toHaveProperty('min_speakers');
 }
});
test('an imported SRT keeps its cue times and audio export can follow them',async({page})=>{
 await page.addInitScript(()=>{
  const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;
  const take=(id:string,duration_ms:number)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms,sample_rate:48000,created_at:new Date().toISOString()});
  const seg=(id:string,text:string,duration_ms:number,cue_start_ms:number,cue_end_ms:number)=>({id,text,normalized_text:text,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+id,duration_ms)],selected_take_id:'t'+id,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,cue_start_ms,cue_end_ms});
  let project:any={id:'p1',name:'Lồng tiếng',updated_at:new Date().toISOString(),revision:1,segments:[seg('1','Một.',3000,0,2000),seg('2','Hai.',1000,2000,3000)],transcript:[],dictionary:{},source_asset_id:null};
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return [project];case 'load_project':return project;case 'list_jobs':case 'list_voices':return [];case 'list_models':return [];case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
    case 'plugin:dialog|open':return ['C:/phụ đề.srt'];case 'read_text_file':return '1\n00:00:05,000 --> 00:00:06,500\nBa.\n';
    case 'enqueue_job':return {id:'j1'};case 'plugin:dialog|save':return 'C:/x/ban-xuat.wav';default:return null;}}};
 });
 await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();const dub=page.getByRole('checkbox',{name:'Theo mốc phụ đề'});await dub.check();
 // 3 s in a 2 s cue is read 1.5x faster and ends at 2 s, so the second take starts 50 ms late.
 await expect(page.getByText('1 đoạn đọc nhanh hơn · 1 đoạn bị lùi (tối đa 0,05 s)')).toBeVisible();
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 const render=()=>page.evaluate(()=>(window as any).__calls.filter((c:any)=>c.cmd==='enqueue_job').map((c:any)=>c.args.payload));
 await expect.poll(async()=>(await render()).length).toBe(1);const sent=(await render())[0];
 expect(sent).toMatchObject({timeline:true,pad_to_ms:3050});expect(sent.segments.map((s:any)=>[s.dub_at_ms,s.dub_rate])).toEqual([[0,1.5],[2050,1]]);
 await page.locator('.topbar').getByRole('button',{name:/^Đọc/}).click();await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect.poll(()=>page.evaluate(()=>{const saves=(window as any).__calls.filter((c:any)=>c.cmd==='save_project');return saves.at(-1)?.args.project.segments.at(-1);})).toMatchObject({text:'Ba.',cue_start_ms:5000,cue_end_ms:6500});
});
test('an imported Word script is split like typed text and never read as subtitles',async({page})=>{
 await page.addInitScript(()=>{
  const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;let project:any=null;
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return project?[project]:[];case 'load_project':return project;case 'list_jobs':case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'create_project':project={id:'p1',name:args.name,updated_at:new Date().toISOString(),revision:1,segments:[],transcript:[],dictionary:{},source_asset_id:null};return project;
    case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
    case 'plugin:dialog|open':return ['C:/kịch bản.docx'];case 'read_text_file':return 'Mai: Chào anh.\nNam: Khỏe, cảm ơn.';
    default:return null;}}};
 });
 await page.goto('/');await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(page.getByRole('textbox',{name:'Nhân vật đoạn 2'})).toHaveValue('Nam');await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Khỏe, cảm ơn.');
 expect(await page.evaluate(()=>(window as any).__calls.find((c:any)=>c.cmd==='read_text_file').args)).toEqual({path:'C:/kịch bản.docx'});
 await expect.poll(()=>page.evaluate(()=>{const saves=(window as any).__calls.filter((c:any)=>c.cmd==='save_project');return saves.at(-1)?.args.project.segments.map((s:any)=>[s.speaker,s.text,s.cue_start_ms??null]);})).toEqual([['Mai','Chào anh.',null],['Nam','Khỏe, cảm ơn.',null]]);
});
for(const [file,code,message] of [['hỏng.docx','INVALID_DOCX','Không đọc được tệp Word này. Hãy mở bằng Word rồi lưu lại dạng .docx.'],['khóa.pdf','PDF_LOCKED','Tệp PDF này có mật khẩu. Hãy lưu một bản không có mật khẩu rồi mở lại.'],['quét.pdf','PDF_NO_TEXT','Tệp PDF này không có chữ để đọc, có thể là bản quét hoặc ảnh chụp trang giấy.']])test(`${file}, which the app cannot read, shows a short Vietnamese message instead of the raw code`,async({page})=>{
 await page.addInitScript(({file,code})=>{
  const w=window as any;w.isTauri=true;
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string)=>{switch(cmd){
    case 'list_projects':case 'list_jobs':case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'create_project':return {id:'p1',name:'x',updated_at:new Date().toISOString(),revision:1,segments:[],transcript:[],dictionary:{},source_asset_id:null};
    case 'plugin:dialog|open':return ['C:/'+file];case 'read_text_file':throw code;
    default:return null;}}};
 },{file,code});
 await page.goto('/');await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(page.getByText(message)).toBeVisible();await expect(page.getByText(code)).toHaveCount(0);
});
test('transcript search ignores tone marks, counts matches and marks them in the rows',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Tự gõ từng dòng'}).click();for(let i=0;i<2;i++)await page.getByRole('button',{name:'Thêm dòng'}).click();
 const texts=page.getByLabel(/^Lời nói tại/);await texts.nth(0).fill('Mua cá thu tươi');await texts.nth(1).fill('Cá Thu và cá thu nữa');await texts.nth(2).fill('Không liên quan');
 const box=page.getByLabel('Tìm trong bản chép lời'),count=page.locator('.search-count'),marks=page.locator('.match-preview mark');
 await texts.nth(0).focus(); // a row without a hit stays listed only while focus is inside it; this one matches anyway
 await box.fill('ca thu');await expect(texts).toHaveCount(2);await expect(count).toHaveText('1/3 kết quả');await expect(marks).toHaveText(['cá thu','Cá Thu','cá thu']);
 await box.fill('CÁ THU');await expect(texts).toHaveCount(2);
 await box.fill('xyz');await expect(texts).toHaveCount(0);await expect(count).toHaveText('0 kết quả'); // focus is in the search field now, so no row without a hit is kept
 // Replace stays exact: the toneless query matches rows, but nothing is rewritten.
 await box.fill('ca thu');await page.getByLabel('Thay bằng').fill('cá basa');const replace=page.getByRole('button',{name:'Thay 0 chỗ',exact:true});
 await expect(replace).toBeDisabled();await expect(replace).toHaveAttribute('title',/chỉ khớp đúng dấu/);await expect(texts.nth(0)).toHaveValue('Mua cá thu tươi');
 await box.fill('');await expect(texts).toHaveCount(3);await expect(count).toHaveText('');await expect(marks).toHaveCount(0);
});
test('the dictionary add and remove buttons keep focus in the form when pressed with Enter',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await page.getByText('Từ điển phát âm chung',{exact:true}).click();
 const key=page.getByRole('textbox',{name:'Từ gốc',exact:true}),add=page.getByRole('button',{name:'Thêm cách đọc'});
 for(const [k,v] of [['TP.HCM','Thành phố Hồ Chí Minh'],['HN','Hà Nội']]){
  await key.fill(k);await page.getByRole('textbox',{name:'Cách đọc',exact:true}).fill(v);await add.focus();await page.keyboard.press('Enter');
  await expect(page.getByText(`${k} → ${v}`)).toBeVisible();await expect(key).toBeFocused();await expect(key).toHaveValue('');
 }
 await page.getByRole('button',{name:'Xóa TP.HCM'}).focus();await page.keyboard.press('Enter');
 await expect(page.getByText('TP.HCM →')).toHaveCount(0);await expect(page.getByRole('button',{name:'Xóa HN'})).toBeFocused();
 await page.keyboard.press('Enter');
 await expect(page.getByText('HN →')).toHaveCount(0);await expect(key).toBeFocused();
});
