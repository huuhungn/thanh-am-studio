import {test,expect,type Page} from '@playwright/test';
// Round 1.0.29 audit fixes R1, R3, R5, R7 and R10. Tauri is mocked: save_project rejects what store.rs rejects (segment ranges), cancel_job loses a race with the job finishing,
// and the calls and list_jobs polls are counted. The poll runs every 2.5 s, so the cancel test clicks right after a poll and asserts within 1.5 s: only a refresh caused by the click can pass.
const tone=()=>{const rate=8000,n=rate,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);return b;};
const seg=(o:object={})=>({id:'s1',text:'Câu số một.',normalized_text:'Câu số một.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[{id:'t1',asset_id:'a1',path:'/t1.wav',duration_ms:4000,sample_rate:8000,created_at:'2026-11-29T00:00:00Z'}],selected_take_id:'t1',trim_start_ms:500,trim_end_ms:3500,fade_in_ms:0,fade_out_ms:0,gain_db:0,...o});
const job=(o:object)=>({id:'j1',kind:'tts',project_id:'p1',payload:{text:'Câu một.'},status:'running',...o});
type Cfg={segments:object[];jobs?:object[]};
const mock=(cfg:{segments:object[];jobs:object[]})=>{
 const w=window as any,now='2026-11-29T00:00:00Z',ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));w.isTauri=true;w.__calls=[];w.__polls=0;
 w.__jobs=cfg.jobs.map(j=>({progress:0.4,error:null,result:null,created_at:now,updated_at:now,...j}));
 let project:any={id:'p1',name:'Dự án đầu tiên',updated_at:now,revision:1,transcript:[],dictionary:{},source_asset_id:null,segments:cfg.segments};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{if(cmd!=='list_jobs')w.__calls.push({cmd,args:ipc(args)});switch(cmd){
   case 'list_jobs':w.__polls++;return ipc(w.__jobs);
   case 'list_projects':return [{id:project.id,name:project.name,updated_at:project.updated_at,revision:project.revision}];case 'load_project':return ipc(project);
   case 'save_project':{for(const s of args.project.segments){for(const k of ['gap_ms','trim_start_ms','fade_in_ms','fade_out_ms'])if(!(s[k]>=0&&s[k]<=3600000))throw `INVALID_SEGMENT: ${k}`;if(!(s.gain_db>=-60&&s.gain_db<=24))throw 'INVALID_SEGMENT: gain_db';if(s.trim_end_ms!=null&&s.trim_end_ms<=s.trim_start_ms)throw 'INVALID_SEGMENT: trim range';}project={...ipc(args.project),revision:args.project.revision+1};return ipc(project);}
   case 'cancel_job':w.__jobs[0].status='succeeded';throw 'INVALID_JOB_STATE';
   case 'list_voices':return [];case 'get_settings':return {dictionary:{}};
   case 'list_models':return [{id:'vieneu-v3',name:'Giọng đọc tiếng Việt',engine:'tts',kind:'model',installed:false,revision:'r1abcdef0123456',license:'Apache-2.0',description:''}];
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,total_memory_mb:null,message:''};
   default:return null;}}};
};
const start=async(page:Page,cfg:Cfg)=>{await page.route(/\.wav$/,r=>r.fulfill({body:tone(),contentType:'audio/wav'}));await page.addInitScript(mock,{jobs:[],...cfg});await page.goto('/');};
const nav=(page:Page,name:string|RegExp)=>page.locator('.topbar').getByRole('button',{name});
const open=async(page:Page,cfg:Cfg)=>{await start(page,cfg);await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();};
const calls=(page:Page)=>page.evaluate(()=>(window as any).__calls as {cmd:string;args:any}[]);
const polls=(page:Page)=>page.evaluate(()=>(window as any).__polls as number);

// R1
for(const [label,value,message,patch] of [
 ['Âm lượng (dB)','30','Từ 24 trở xuống.',{}],
 ['Nghỉ sau (ms)','3600001','Từ 3.600.000 trở xuống.',{}],
 ['Cắt đầu (ms)','3500','Phải nhỏ hơn Cắt cuối.',{}],
 ['Cắt cuối (ms)','400','Phải lớn hơn Cắt đầu.',{}]] as [string,string,string,object][]){
 test(`${label} ${value}: the field is invalid with its reason and nothing is saved`,async({page})=>{
  await open(page,{segments:[seg(patch)]});await page.getByText('Chỉnh âm',{exact:true}).click();
  const field=page.getByRole('spinbutton',{name:label,exact:true});await field.fill(value);await field.press('Enter');
  await expect(field).toHaveAttribute('aria-invalid','true');
  await expect(page.locator('label.field',{hasText:label}).locator('.field-error')).toHaveText(message);
  await page.waitForTimeout(1500); // longer than the 900 ms autosave
  const saved=(await calls(page)).filter(c=>c.cmd==='save_project').map(c=>c.args.project.segments[0]);
  expect(saved.every(s=>s.gain_db===0&&s.gap_ms===300&&s.trim_start_ms===500&&s.trim_end_ms===3500),'the stored segment is unchanged').toBe(true);
  await expect(page.getByRole('alert')).toHaveCount(0);
 });
}
test('a save the store rejects with INVALID_SEGMENT shows the plain sentence, not the code or Error:',async({page})=>{
 await open(page,{segments:[seg({gain_db:30,takes:[],selected_take_id:null})]});
 await page.locator('textarea[aria-label="Nội dung đoạn 1"]').fill('Câu mới.');
 await expect(page.getByRole('alert').locator('p')).toHaveText(/^Lưu dự án: Có giá trị chỉnh âm ngoài giới hạn nên chưa lưu được\. Hãy kiểm tra lại mục Chỉnh âm\. Sao chép chữ đang sửa, rồi bấm “Tải lại” /,{timeout:3000});
});

// R3
test('Thêm đoạn leaves the focus in the new segment text',async({page})=>{
 await open(page,{segments:[seg()]});
 const add=page.getByRole('button',{name:'Thêm đoạn',exact:true});await add.focus();await page.keyboard.press('Enter');
 await expect(page.locator('textarea[aria-label="Nội dung đoạn 2"]')).toBeFocused();
});

// R5
test('a project with a running job has its delete button blocked with the reason, and Enter does nothing',async({page})=>{
 let dialogs=0;page.on('dialog',d=>{dialogs++;void d.dismiss();});
 await start(page,{segments:[seg()],jobs:[job({})]});await page.getByRole('button',{name:'Thư viện',exact:true}).click();
 const del=page.getByRole('button',{name:'Xóa dự án Dự án đầu tiên'});
 await expect(del).toHaveAttribute('aria-disabled','true');
 await expect(del).toHaveAccessibleDescription('Dự án đang có việc chạy hoặc chờ. Chờ xong, hoặc mở Hàng đợi và hủy các việc đang chờ, rồi xóa.');
 await del.focus();await page.keyboard.press('Enter');
 await expect(del).toBeFocused();expect(dialogs,'no confirm opened').toBe(0);
 expect((await calls(page)).filter(c=>c.cmd==='delete_project'),'delete_project not called').toHaveLength(0);
});
test('a project whose job has finished keeps its delete button',async({page})=>{
 await start(page,{segments:[seg()],jobs:[job({status:'succeeded'})]});await page.getByRole('button',{name:'Thư viện',exact:true}).click();
 const del=page.getByRole('button',{name:'Xóa dự án Dự án đầu tiên'});await expect(del).toBeVisible();
 await expect(del).not.toHaveAttribute('aria-disabled','true');
});

// R7
test('Hủy on a job that just finished says so, not "no need to retry", and refreshes the list',async({page})=>{
 await start(page,{segments:[seg()],jobs:[job({})]});await nav(page,/^Hàng đợi/).click();
 const cancel=page.getByRole('complementary',{name:'Hàng đợi'}).getByRole('button',{name:'Hủy',exact:true});await expect(cancel).toBeVisible();
 const n=await polls(page);await page.waitForFunction(k=>(window as any).__polls>k,n);const before=await polls(page);
 await cancel.click();
 const alert=page.getByRole('alert').locator('p');
 await expect(alert).toHaveText('Việc này vừa xong nên không hủy được nữa. Danh sách đã được làm mới.',{timeout:1500});await expect(alert).not.toContainText('thử lại');
 await expect.poll(()=>polls(page),{timeout:1500}).toBeGreaterThan(before);
 await expect(page.locator('.job-row .status')).toHaveText('Xong',{timeout:1500});
});

// R10
test('a failed model download shows the worker message without its code prefix',async({page})=>{
 await start(page,{segments:[],jobs:[job({kind:'model_download',payload:{model_id:'vieneu-v3'}})]});
 await page.waitForFunction(()=>(window as any).__polls>=2); // the first poll set the baseline: running
 await page.evaluate(()=>{const j=(window as any).__jobs[0];j.status='failed';j.error='DISK_FULL: Không đủ dung lượng ổ đĩa';});
 await expect(page.getByRole('alert').locator('p')).toHaveText('Tải Giọng đọc tiếng Việt không thành công: Không đủ dung lượng ổ đĩa',{timeout:6000});
});
