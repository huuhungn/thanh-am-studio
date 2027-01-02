import {test,expect,type Page} from '@playwright/test';
import {expectHeard,listen} from './heard';
// Round 1.0.30 A1: a notice or saved-file banner that repeats with the same text is a fresh element and is said again.
// Tauri is mocked as in busy-generate.spec.ts.
const mock=()=>{
 const w=window as any;w.isTauri=true;
 const project={id:'p1',name:'Lặp thông báo',updated_at:'2026-11-29T00:00:00Z',revision:1,segments:[{id:'1',text:'Ký tên vào đây.',normalized_text:'Ký tên vào đây.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[{id:'r1',start_ms:0,end_ms:2000,text:'Xin chào.'}],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return JSON.parse(JSON.stringify(project));
   case 'list_voices':case 'list_jobs':return [];case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   default:return null;}}};
};
const open=async(page:Page)=>{
 await page.addInitScript(mock);await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toBeVisible();
};
const mark=(banner:import('@playwright/test').Locator)=>banner.evaluate(el=>el.setAttribute('data-first','1'));

test('turning the transcript into segments twice shows the same notice and says it again the second time',async({page})=>{
 await listen(page);await open(page);
 const read=async()=>{await page.getByRole('button',{name:'Chép lời',exact:true}).click();await page.getByRole('button',{name:'Đọc bản này'}).click();},banner=page.locator('.alert.notice',{hasText:'Đã thêm 1 đoạn, mỗi người nói là một nhân vật.'});
 await read();await expect(page.locator('article.segment')).toHaveCount(2);await expect(banner).toHaveCount(1);await mark(banner);
 await read();await expect(page.locator('article.segment')).toHaveCount(3);
 await expect(banner).toHaveCount(1);await expect(banner).not.toHaveAttribute('data-first','1');await expectHeard(page,'Đã thêm 1 đoạn, mỗi người nói là một nhân vật.',2);
});

test('a file saved twice under the same name shows the saved banner and says it again the second time',async({page})=>{
 await listen(page);await open(page);
 const saved=()=>page.evaluate(()=>window.dispatchEvent(new CustomEvent('vang-saved',{detail:'C:/Xuất/bản-xuất.wav'}))),banner=page.locator('.alert.notice',{hasText:'Đã lưu bản-xuất.wav'});
 await saved();await expect(banner).toHaveCount(1);await mark(banner);
 await saved();await expect(banner).toHaveCount(1);await expect(banner).not.toHaveAttribute('data-first','1');await expectHeard(page,'Đã lưu bản-xuất.wav',2);
});
