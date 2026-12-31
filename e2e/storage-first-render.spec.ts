import {test,expect} from '@playwright/test';
// Blocked site data (privacy settings) makes every localStorage.getItem throw: the first render must still show the reading page with the defaults.
// Tauri is mocked with one project, because the reading options sit in the panel, which only a page with text has.
const mock=()=>{
 Storage.prototype.getItem=function(){throw new Error('blocked');};
 const w=window as any;w.isTauri=true;w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const project={id:'p1',name:'Dự án thử',updated_at:'2026-01-01T00:00:00Z',revision:1,segments:[{id:'s1',text:'Câu một.',normalized_text:'Câu một.',voice_id:null,speaker:'',gap_ms:0,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string)=>{switch(cmd){
   case 'list_projects':return [project];case 'load_project':return project;case 'list_jobs':case 'list_voices':return [];case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'whisper-small',name:'Chép lời nhanh',engine:'stt',kind:'model',installed:true,revision:'r',license:'MIT',description:''}]; // installed, so "Tự nghe kiểm" shows the stored choice and not a missing pack
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   default:return null;}}};
};
test('a localStorage that throws on every read still renders the reading page with the defaults',async({page})=>{
 const errors:string[]=[];page.on('pageerror',e=>errors.push(e.message));
 await page.addInitScript(mock);await page.goto('/');
 await expect(page.locator('.topbar [aria-current=page]')).toHaveText('Đọc');
 await expect(page.getByRole('textbox',{name:'Nội dung cần đọc'})).toHaveValue('');
 await page.getByRole('button',{name:'Mở Dự án thử',exact:true}).click();
 const panel=page.getByRole('button',{name:'Chỉnh',exact:true});await expect(panel).toHaveAttribute('aria-pressed','false');await panel.click();
 await expect(page.getByRole('checkbox',{name:'Đọc từ tiếng Anh'})).not.toBeChecked();
 const check=page.getByRole('checkbox',{name:'Tự nghe kiểm'});await expect(check).toBeEnabled();await expect(check).not.toBeChecked();
 expect(errors).toEqual([]);
});
