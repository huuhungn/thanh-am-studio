import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// The second hearing: a small pack that is offered where files are transcribed, asked for by every new job once it is there, and
// whose doubtful words stay marked on their row until they are corrected. Tauri is mocked; the jobs sent are in window.__sent.
type O={installed:string[];result?:object};
const mock=(o:O)=>{
 const w=window as any,now='2027-01-02T00:00:00Z',have=new Set(o.installed),sent:any[]=[],jobs:any[]=[];w.isTauri=true;w.__sent=sent;
 const project={id:'p1',name:'Dự án một',updated_at:now,revision:1,segments:[],transcript:[],dictionary:{},source_asset_id:null};
 if(o.result)jobs.push({id:'s1',kind:'stt',project_id:'p1',payload:{asset_id:'A1',name:'cuoc-hop',model_id:'whisper-small'},status:'succeeded',progress:1,error:null,result:o.result,created_at:now,updated_at:now});
 const engine=(id:string)=>id==='vieneu-v3'?'tts':'stt';
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return [{id:'p1',name:project.name,updated_at:now,revision:1}];case 'load_project':return JSON.parse(JSON.stringify(project));
   case 'save_project':return {...args.project,revision:args.project.revision+1};case 'create_project':return {...project,id:'p2',name:args.name,revision:0};
   case 'list_voices':return [];case 'get_settings':return {dictionary:{}};case 'list_jobs':return JSON.parse(JSON.stringify(jobs));
   case 'list_models':return ['vieneu-v3','whisper-small','zipformer-vi'].map(id=>({id,name:id,engine:engine(id),installed:have.has(id),revision:'r',license:'',description:''}));
   case 'import_asset':return {id:'A1',path:args.path,name:'a.wav',duration_ms:5000,sample_rate:16000};
   case 'get_asset':return {id:args.id,path:'a.wav',name:'a.wav',duration_ms:5000,sample_rate:16000};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,total_memory_mb:7910,message:''};
   case 'plugin:dialog|open':return ['C:\\media\\a.wav'];
   case 'download_model':sent.push({download:args.id});return null;
   case 'enqueue_job':sent.push(args.payload);return {id:'j1',kind:args.kind,project_id:'p1',payload:args.payload,status:'queued',progress:0,error:null,result:null,created_at:now,updated_at:now};
   default:return null;}}};
};
const open=async(page:Page,o:O)=>{await page.addInitScript(mock,o);await page.goto('/');await page.getByRole('button',{name:'Chép lời',exact:true}).click();};
const offer=(page:Page)=>page.getByRole('region',{name:'Nghe kỹ tiếng Việt để chép đúng hơn'}),go=(page:Page)=>page.getByRole('button',{name:'Chọn tệp để chép lời'});
const sent=(page:Page)=>page.evaluate(()=>(window as any).__sent as any[]);
const apply=async(page:Page)=>{await page.locator('.topbar').getByRole('button',{name:/^Hàng đợi/}).click();await page.locator('.job-row',{hasText:'cuoc-hop'}).getByRole('button',{name:'Dùng bản chép lời'}).click();};

test('without the pack it is offered with its size, and transcribing still works',async({page})=>{
 await open(page,{installed:['vieneu-v3','whisper-small']});
 await expect(offer(page)).toContainText('77 MB');
 await expect(go(page)).not.toHaveAttribute('aria-disabled','true');
 await go(page).click();await expect.poll(()=>sent(page)).toHaveLength(1);
 const [job]=await sent(page);expect(job).toMatchObject({model_id:'whisper-small',language:'vi'});expect(job).not.toHaveProperty('hear'); // the request of 2.7.0
});
test('with the pack nothing is offered and the job asks for both hearings',async({page})=>{
 await open(page,{installed:['vieneu-v3','whisper-small','zipformer-vi']});
 await go(page).click();await expect.poll(()=>sent(page)).toHaveLength(1);
 expect((await sent(page))[0]).toMatchObject({model_id:'whisper-small',hear:true});
 await expect(offer(page)).toHaveCount(0);
});
test('a doubtful word is named on its row until it is corrected',async({page})=>{
 await open(page,{installed:['whisper-small','zipformer-vi'],result:{transcript:[{start_ms:0,end_ms:2000,text:'Sau khi cấy quê tránh thai',doubt:['quê']},{start_ms:2000,end_ms:3000,text:'Dạ vâng'}]}});
 await apply(page);
 const rows=page.locator('.transcript-row'),chip=rows.first().locator('.suspect-chip'),text=rows.first().getByRole('textbox',{name:/^Lời nói tại/});
 await expect(chip).toContainText('Chưa chắc:quê');await expect(rows.nth(1).locator('.suspect-chip')).toHaveCount(0);
 await expect(text).toHaveAccessibleDescription(/Nghe lại để kiểm/);
 await expect(page.getByRole('button',{name:'1 dòng đáng ngờ'})).toBeVisible();
 await text.fill('Sau khi cấy que tránh thai');await expect(chip).toHaveCount(0);
});
test('a marked word that is right is confirmed on its row, from the keyboard, and the mark can come back',async({page})=>{
 await open(page,{installed:['whisper-small','zipformer-vi'],result:{transcript:[{start_ms:0,end_ms:2000,text:'Bác Lan trả ba triệu',doubt:['Lan','ba','triệu']}]}});
 await apply(page);
 const row=page.locator('.transcript-row').first(),chip=row.locator('.suspect-chip'),word=(w:string)=>chip.getByRole('button',{name:`“${w}” đúng rồi`}),text=row.getByRole('textbox',{name:/^Lời nói tại/});
 await word('Lan').focus();await page.keyboard.press('Enter');
 await expect(word('Lan')).toHaveCount(0);await expect(word('ba')).toBeFocused();
 await expect(page.locator('.toast').getByText('Đã bỏ dấu chưa chắc ở “Lan”.')).toBeVisible();await page.getByRole('button',{name:'Hoàn tác',exact:true}).last().click();
 await expect(word('Lan')).toBeVisible();
 await chip.getByRole('button',{name:'Đúng hết'}).click();
 await expect(chip).toHaveCount(0);await expect(text).toBeFocused();await expect(text).toHaveValue('Bác Lan trả ba triệu');
 await expect(page.getByRole('button',{name:/dòng đáng ngờ/})).toHaveCount(0);
});
test('a second hearing that did not run is said',async({page})=>{
 await open(page,{installed:['whisper-small','zipformer-vi'],result:{transcript:[{start_ms:0,end_ms:2000,text:'Xin chào'}],hear_error:'Second hearing process failed with exit code 3'}});
 await apply(page);
 const notice=page.locator('.alert.notice');await expect(notice).toContainText('lần nghe kỹ thứ hai không chạy được');await expect(notice).not.toContainText('exit code');
});
test('when the speakers and the second hearing both fail, one notice says both',async({page})=>{
 await open(page,{installed:['whisper-small','zipformer-vi'],result:{transcript:[{start_ms:0,end_ms:2000,text:'Xin chào'}],diarize_error:'out of memory',hear_error:'out of memory'}});
 await apply(page);
 const notice=page.locator('.alert.notice');await expect(notice).toContainText('chưa phân biệt được người nói. Lần nghe kỹ thứ hai cũng không chạy được');
});
