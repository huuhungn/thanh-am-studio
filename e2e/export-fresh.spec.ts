import {test,expect} from '@playwright/test';
// The voices are still being made when the user saves: the save waits for them and uses the takes the store then has. Tauri is mocked: load_project and list_jobs show the takes once the
// test calls window.__made().
test('a save while the voices are being made waits for them, asks for no second copy and uses their takes',async({page})=>{
 await page.addInitScript(()=>{
  const w=window as any,calls:any[]=[],now='2026-12-31T00:00:00Z';w.isTauri=true;w.__calls=calls;let made=false;w.__made=()=>{made=true;};
  const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:now});
  const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:made?[take('t'+i)]:[],selected_take_id:made?'t'+i:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
  const project=()=>({id:'p1',name:'Mới tạo',updated_at:now,revision:1,segments:[1,2].map(seg),transcript:[],dictionary:{},source_asset_id:null});
  const job=(id:string,kind:string,payload:object,asset:string,done:boolean)=>({id,kind,project_id:'p1',payload,status:done?'succeeded':'running',progress:done?1:.5,error:null,result:done?{asset_id:asset}:null,created_at:now,updated_at:now});
  const renders:any[]=[],tts=()=>[1,2].map(i=>job('v'+i,'tts',{segment_id:String(i),text:'Câu '+i+'.',voice_id:null,speed:1},'at'+i,made));
  w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
    case 'list_projects':return [project()];case 'load_project':return project();case 'save_project':return {...args.project,revision:args.project.revision+1};case 'list_voices':return [];case 'get_settings':return {dictionary:{}};
    case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:true,revision:'r',license:'Apache-2.0',description:''}];
    case 'list_jobs':return [...renders,...tts()];
    case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
    case 'enqueue_job':{const j=job('j'+(renders.length+1),args.kind,args.payload,'r1',true);renders.unshift(j);return j;}
    case 'plugin:dialog|save':return 'C:/x/ban-luu.mp3';default:return null;}}};
 });
 await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2'})).toHaveValue('Câu 2.');
 const calls=(cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 await expect(page.locator('.dock-time')).toHaveText('Đang tạo giọng, còn 2 đoạn, khoảng 1 phút');await page.waitForTimeout(1500);expect(await calls('enqueue_job'),'nothing is asked for while the voices are on their way').toEqual([]);
 await page.evaluate(()=>(window as any).__made());
 await expect.poll(async()=>(await calls('enqueue_job')).length,{timeout:8000}).toBe(1);
 const [sent]=await calls('enqueue_job');
 expect(sent.kind).toBe('render');expect(sent.payload.segments.map((s:any)=>s.selected_take_id)).toEqual(['t1','t2']);
 await page.waitForTimeout(1000);expect(await calls('enqueue_job')).toHaveLength(1);expect(await calls('plugin:dialog|save'),'asked where once').toHaveLength(1);
 await expect(page.getByRole('alert')).toHaveCount(0);
});
