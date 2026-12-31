import {test,expect} from '@playwright/test';
const mock=()=>{
 const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const seg={id:'1',text:'Nghe hay quá 50k nhé.',normalized_text:'Nghe hay quá 50 nghìn nhé.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0};
 let project:any={id:'p1',name:'Biểu cảm',updated_at:new Date().toISOString(),revision:1,segments:[seg],transcript:[],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':return [project];case 'load_project':return project;case 'list_jobs':case 'list_voices':return [];case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':project={...args.project,revision:args.project.revision+1};return project;default:return null;}}};
};
const open=async(page:any)=>{await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();};
// The cue and the pause are in the row's menu, which closes after each.
const insert=async(page:any,name:string)=>{await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await page.getByRole('menuitem',{name,exact:true}).click();};
const SIGH='Chèn tiếng thở dài tại con trỏ',PAUSE='Chèn khoảng nghỉ 0,5 giây tại con trỏ';
test('the sigh in the row menu goes in at the cursor or over the selection and keeps the normalized text in step',async({page})=>{
 await open(page);
 const box=page.getByRole('textbox',{name:'Nội dung đoạn 1'});
 const saved=()=>page.evaluate(()=>{const saves=(window as any).__calls.filter((c:any)=>c.cmd==='save_project');const s=saves.at(-1)?.args.project.segments[0];return s&&[s.text,s.normalized_text];});
 await page.getByRole('button',{name:'Thao tác khác cho đoạn 1',exact:true}).click();await expect(page.getByRole('menuitem',{name:SIGH,exact:true})).toHaveAttribute('title',/^Thử nghiệm/);await expect(page.getByRole('menuitem',{name:/cười|hắng giọng/i})).toHaveCount(0);await page.keyboard.press('Escape');
 await box.click();await page.keyboard.press('Control+Home');for(let i=0;i<8;i++)await page.keyboard.press('ArrowRight');
 await insert(page,SIGH);
 await expect(box).toHaveValue('Nghe hay [thở dài] quá 50k nhé.');
 await expect.poll(saved).toEqual(['Nghe hay [thở dài] quá 50k nhé.','Nghe hay [thở dài] quá 50 nghìn nhé.']);
 await box.press('Control+End');await insert(page,SIGH);
 await expect(box).toHaveValue('Nghe hay [thở dài] quá 50k nhé. [thở dài] ');
 await box.press('Control+a');await insert(page,SIGH);
 await expect(box).toHaveValue('[thở dài] ');
 await expect.poll(saved).toEqual(['[thở dài] ','[thở dài] ']);
 await page.keyboard.press('Control+z');await expect(box).not.toHaveValue('[thở dài] ');
});

test('after a sigh or a pause from the menu the caret sits behind the inserted tag, so the next tag and typing follow it',async({page})=>{
 await open(page);const box=page.getByRole('textbox',{name:'Nội dung đoạn 1'});
 const at8=async()=>{await box.click();await page.keyboard.press('Control+Home');for(let i=0;i<8;i++)await page.keyboard.press('ArrowRight');};
 await at8();await insert(page,SIGH);await insert(page,SIGH);
 await expect(box).toHaveValue('Nghe hay [thở dài] [thở dài] quá 50k nhé.');await expect(box).toBeFocused();
 await page.keyboard.type('X');await expect(box).toHaveValue('Nghe hay [thở dài] [thở dài]X quá 50k nhé.');
 await box.fill('Nghe hay quá 50k nhé.');await at8();
 await insert(page,PAUSE);await insert(page,PAUSE);
 await expect(box).toHaveValue('Nghe hay [nghỉ 0.5s] [nghỉ 0.5s] quá 50k nhé.');await expect(box).toBeFocused();
 await page.keyboard.type('X');await expect(box).toHaveValue('Nghe hay [nghỉ 0.5s] [nghỉ 0.5s]X quá 50k nhé.');
});
