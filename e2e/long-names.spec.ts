import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// Round 1.0.29: the backend rejects a project or voice name over 512 bytes (INVALID_NAME) and a dictionary word or reading over 512 bytes (INVALID_SETTINGS: dictionary).
// The alert now says it in words, and the inputs stop at 170 characters (170 Vietnamese characters are at most 510 bytes). Tauri is mocked: the host rejects with the bare code.
const TOO_LONG_NAME='Tên quá dài. Hãy rút gọn còn dưới 170 ký tự rồi thử lại.',TOO_LONG_ENTRY='Cách đọc quá dài: mỗi từ gốc và cách đọc cần dưới 170 ký tự.';
const mock=()=>{
 const w=window as any;w.isTauri=true;
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string)=>{switch(cmd){
   case 'list_projects':case 'list_jobs':case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'create_project':throw 'INVALID_NAME';case 'save_settings':throw 'INVALID_SETTINGS: dictionary';
   default:return null;}}};
};
const alertText=(page:Page)=>page.getByRole('alert').locator('p');
const long='ệ'.repeat(171); // 513 bytes
const dictionary=async(page:Page)=>{await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await page.getByText('Từ điển phát âm chung',{exact:true}).click();return page.locator('.app-dictionary');};

test('a project name the host rejects as too long shows the plain sentence, not the code',async({page})=>{
 await page.addInitScript(mock);await page.goto('/');
 // The first words of the box name the project that reading it makes.
 const box=page.getByRole('textbox',{name:'Nội dung cần đọc'});await box.fill('Một câu mở đầu.');await page.locator('.composer').getByRole('button',{name:'Đọc',exact:true}).click();
 await expect(alertText(page)).toHaveText(TOO_LONG_NAME);await expect(page.getByText('INVALID_NAME')).toHaveCount(0);await expect(box).toHaveValue('Một câu mở đầu.');
});
test('a dictionary entry the host rejects as too long shows the plain sentence, not the code',async({page})=>{
 await page.addInitScript(mock);await page.goto('/');
 const d=await dictionary(page);
 await d.getByRole('textbox',{name:'Từ gốc'}).fill('UBND');await d.getByRole('textbox',{name:'Cách đọc'}).fill('ủy ban nhân dân');await d.getByRole('button',{name:'Thêm cách đọc'}).click();
 await expect(alertText(page)).toHaveText(TOO_LONG_ENTRY);await expect(page.getByText('INVALID_SETTINGS')).toHaveCount(0);
});
test('the browser preview rejects a project name over 512 bytes the way the host does',async({page})=>{
 await page.goto('/');await page.getByRole('textbox',{name:'Nội dung cần đọc'}).fill('Một câu.');await page.getByRole('button',{name:'Thêm vào bài'}).click();
 const name=page.getByRole('textbox',{name:'Tên dự án'});await expect(name).toHaveValue('Một câu');await name.evaluate(e=>e.removeAttribute('maxlength'));await name.fill(long);await name.press('Enter');
 await expect(alertText(page)).toContainText(TOO_LONG_NAME);
});
test('the browser preview rejects a dictionary word over 512 bytes the way the host does',async({page})=>{
 await page.goto('/');const d=await dictionary(page);
 const word=d.getByRole('textbox',{name:'Từ gốc'});await word.evaluate(e=>e.removeAttribute('maxlength'));await word.fill(long);await d.getByRole('textbox',{name:'Cách đọc'}).fill('x');await d.getByRole('button',{name:'Thêm cách đọc'}).click();
 await expect(alertText(page)).toHaveText(TOO_LONG_ENTRY);
});
test('the field of a voice name stops at 170 characters',async({page})=>{
 await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Giọng',exact:true}).click();await page.getByRole('button',{name:/^Tạo giọng/}).click();await expect(page.getByLabel('Tên giọng')).toHaveAttribute('maxlength','170');
});
test('the inputs whose text becomes a project name or a dictionary entry stop at 170 characters',async({page})=>{
 await page.setViewportSize({width:1440,height:900});await page.goto('/');
 const app=await dictionary(page);
 for(const name of ['Từ gốc','Cách đọc'])await expect(app.getByRole('textbox',{name})).toHaveAttribute('maxlength','170');
 await page.getByRole('button',{name:'Đọc',exact:true}).click();
 await page.getByRole('textbox',{name:'Nội dung cần đọc'}).fill('Một câu.');await page.getByRole('button',{name:'Thêm vào bài'}).click();await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveAttribute('maxlength','170');
 await page.getByText('Từ điển phát âm',{exact:true}).click();
 const project=page.locator('.inspector');for(const name of ['Từ gốc','Cách đọc'])await expect(project.getByRole('textbox',{name})).toHaveAttribute('maxlength','170');
});
