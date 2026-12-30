import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// Round 1.0.30 B1 (audit R2, R3, R4, R6, R7). Tauri is mocked; every command is recorded in window.__calls. R7 runs in the browser preview.
type O={jobs?:object[];voiceInstalled?:boolean;withSegments?:boolean;exportError?:string};
const mock=(o:O)=>{
 const w=window as any,now='2026-11-29T00:00:00Z',calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const seg=(i:number)=>({id:String(i),text:'Câu '+i+'.',normalized_text:'Câu '+i+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 const project={id:'p1',name:'Dự án một',updated_at:now,revision:1,segments:o.withSegments?[seg(1),seg(2)]:[],transcript:[{id:'r1',start_ms:0,end_ms:2000,text:'Một'}],dictionary:{},source_asset_id:null};
 const models=[{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',installed:!!o.voiceInstalled,revision:'r',license:'Apache-2.0',description:''}];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args:JSON.parse(JSON.stringify(args??{}))});switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:1}];case 'load_project':return JSON.parse(JSON.stringify(project));
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'create_project':return {id:'p2',name:args.name,updated_at:now,revision:0,segments:[],transcript:[],dictionary:{},source_asset_id:null};
   case 'list_voices':return [];case 'list_models':return models;case 'get_settings':return {dictionary:{}};
   case 'get_asset':return {id:args.id,path:args.id+'.wav',name:args.id+'.wav',duration_ms:5000,sample_rate:16000};
   case 'list_jobs':return JSON.parse(JSON.stringify(o.jobs??[]));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|save':return 'C:\\Xuất\\bản-xuất.wav';
   case 'export_asset':if(o.exportError)throw o.exportError;return null;
   default:return null;}}};
};
const job=(id:string,kind:string,status:string,extra:object)=>({id,kind,project_id:'p1',payload:{},status,progress:0,error:null,result:null,created_at:'2026-11-29T00:00:00Z',updated_at:'2026-11-29T00:00:00Z',...extra});
const open=async(page:Page,o:O={})=>{
 await page.addInitScript(mock,o);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.locator('.topbar [aria-current=page]')).toContainText('Đọc');
};
const calls=(page:Page)=>page.evaluate(()=>(window as any).__calls as {cmd:string;args:any}[]);
const queue=(page:Page)=>page.locator('.topbar').getByRole('button',{name:/^Hàng đợi/}).click();

test('"Đọc bản này" keeps a transcript edit typed just before it, and saves it with the segments made from it',async({page})=>{
 await open(page);await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await page.getByLabel(/^Lời nói tại/).fill('Một hai');
 await page.getByRole('button',{name:'Đọc bản này'}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1'})).toHaveValue('Một hai');
 await expect.poll(async()=>(await calls(page)).some(x=>x.cmd==='save_project'&&x.args.project.id==='p1'&&x.args.project.transcript[0].text==='Một hai'&&x.args.project.segments[0]?.text==='Một hai'),{message:'p1 is saved with the edit and its segment'}).toBe(true);
 expect((await calls(page)).filter(x=>x.cmd==='create_project'),'the script stays in the same project').toHaveLength(0);
});

test('a command error with a Vietnamese message loses its code in the alert',async({page})=>{
 await open(page,{jobs:[job('r1','render','succeeded',{payload:{format:'wav',name:'Bản'},result:{asset_id:'ra'},progress:1})],exportError:'FORMAT_MISMATCH: Chọn đúng định dạng đã render.'});
 await queue(page);await page.getByRole('button',{name:'Lưu tệp'}).click();
 const alert=page.getByRole('alert');await expect(alert).toContainText('Chọn đúng định dạng đã render.');await expect(alert).not.toContainText('FORMAT_MISMATCH');
});

test('while the voice pack downloads the page says so instead of offering to download it',async({page})=>{
 await open(page,{withSegments:true,jobs:[job('d1','model_download','running',{project_id:null,payload:{model_id:'vieneu-v3'},progress:0.3})]});
 await expect(page.getByRole('button',{name:'Tạo giọng tất cả'})).toHaveAttribute('title','Đang tải giọng đọc');
 const bar=page.locator('.need-model');await expect(bar.locator('strong')).toHaveText('Đang tải giọng đọc');await expect(bar.locator('p')).toHaveText('Đọc được khi tải xong. Cứ làm việc khác trong lúc chờ.');
 await expect(bar.getByRole('button')).toHaveCount(0);
});

const sentence='Đã có bản chép lời, nhưng chưa phân biệt được người nói. Thử chép lại; nếu vẫn lỗi, hãy lưu nhật ký chẩn đoán trong Cài đặt.';
for(const [label,detail,expected] of [['English detail is left out','Diarization process exited with code 1: boom',sentence],['Vietnamese detail is appended','Không đủ bộ nhớ.',`${sentence} Chi tiết: Không đủ bộ nhớ.`]])
 test(`failed speaker separation notice: ${label}`,async({page})=>{
  await open(page,{jobs:[job('s1','stt','succeeded',{payload:{asset_id:'A1',name:'cuoc-hop',model_id:'whisper-small'},progress:1,result:{segments:[{start:0,end:1,text:'Xin chào'}],diarize_error:detail}})]});
  await queue(page);await page.locator('.job-row',{hasText:'cuoc-hop'}).getByRole('button',{name:'Dùng bản chép lời'}).click();
  const notice=page.locator('.alert.notice');await expect(notice).toHaveText(expected);await expect(notice).not.toContainText('Diarization');
 });

test('a "Gộp vào…" target that no longer exists is not kept',async({page})=>{
 const row=(i:number,speaker:number)=>({id:`r${i}`,start_ms:i*2000,end_ms:i*2000+1000,text:`Câu ${i}`,speaker});
 const project={id:'p1',name:'Dự án một',updated_at:new Date().toISOString(),revision:1,segments:[],transcript:[row(1,0),row(2,1),row(3,2)],dictionary:{},source_asset_id:null};
 await page.goto('/');await page.evaluate(p=>localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify([p])),project);await page.reload();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 await page.getByRole('combobox',{name:'Gộp Người 2 vào'}).selectOption('Người 3');
 await expect(page.getByRole('button',{name:'Gộp Người 2 vào Người 3',exact:true})).toBeEnabled();
 await page.getByRole('combobox',{name:/^Người nói tại/}).nth(2).selectOption('0'); // Người 3 had one row; it now belongs to Người 1
 await expect(page.getByRole('button',{name:'Gộp Người 2 vào Người 3'})).toHaveCount(0);
 await expect(page.getByRole('button',{name:'Gộp Người 2',exact:true})).toBeDisabled();
});
