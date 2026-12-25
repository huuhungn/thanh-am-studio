import {test,expect} from '@playwright/test';
// Two saves that wait for a slow one: the second must see what the first saved, or the backend refuses its old revision. Tauri is mocked.
test('two saves that waited for a slow one do not send the same revision',async({page})=>{
 await page.addInitScript(()=>{
  const w=window as any;w.isTauri=true;w.__saves=[];w.__release=[];
  let project:any={id:'p1',name:'Lưu chậm',updated_at:'2026-12-01T00:00:00Z',revision:1,segments:[{id:'s1',text:'Câu một.',normalized_text:'Câu một.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null};
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{switch(cmd){
    case 'list_projects':return [project];case 'load_project':return project;
    case 'save_project':w.__saves.push(args.project.revision);await new Promise(r=>w.__release.push(r));
     if(args.project.revision!==project.revision)throw 'REVISION_CONFLICT: Dự án đã thay đổi. Hãy tải lại trước khi lưu.';
     project={...args.project,revision:project.revision+1};return project;
    case 'list_voices':case 'list_models':case 'list_jobs':return [];case 'get_settings':return {dictionary:{}};
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};default:return null;}}};
 });
 await page.goto('/');await page.getByRole('button',{name:'Dự án',exact:true}).click();await page.getByRole('button',{name:'Mở dự án',exact:true}).click();
 const box=page.getByRole('textbox',{name:'Nội dung đoạn 1'}),saves=()=>page.evaluate(()=>(window as any).__saves),release=()=>page.evaluate(()=>(window as any).__release.splice(0).forEach((r:()=>void)=>r()));
 await box.fill('Câu một, sửa lần một.');await page.keyboard.press('Control+s');await expect.poll(saves).toEqual([1]);
 await box.fill('Câu một, sửa lần hai.');await page.keyboard.press('Control+s');await page.keyboard.press('Control+s');
 await release();await expect.poll(async()=>(await saves()).length).toBeGreaterThan(1);await release();
 await expect(page.getByText('Đã lưu',{exact:true}).first()).toBeVisible();
 expect(await saves()).toEqual([1,2]);await expect(page.getByRole('alert')).toHaveCount(0);
});
