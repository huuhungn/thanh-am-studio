import {test,expect} from '@playwright/test';
// Tauri is mocked: every command is answered (and recorded in window.__calls) here; the render job succeeds at once.
const mock=(segments?:any[])=>{
 const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const take=(id:string)=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:3000,sample_rate:48000,created_at:new Date().toISOString()});
 const seg=(id:string)=>({id,text:'Câu '+id+'.',normalized_text:'Câu '+id+'.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[take('t'+id)],selected_take_id:'t'+id,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,chapter:null});
 const project={id:'p1',name:'Xuất',updated_at:new Date().toISOString(),revision:1,segments:segments?.map((s,i)=>({...seg(String(i+1)),...s}))??[seg('1')],transcript:[],dictionary:{},source_asset_id:null};
 const jobs:any[]=[];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':return [project];case 'load_project':return project;case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'list_jobs':return [...jobs].reverse();
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':return {...args.project,revision:args.project.revision+1};
   case 'enqueue_job':{const job={id:'j'+(jobs.length+1),kind:args.kind,project_id:args.projectId,payload:args.payload,status:'succeeded',progress:1,error:null,result:{asset_id:'r'+(jobs.length+1)},created_at:new Date().toISOString(),updated_at:new Date().toISOString()};jobs.push(job);return job;}
   case 'plugin:dialog|save':return 'C:\\Xuất\\x';
   default:return null;}}};
};
// The formats are in the save options, which close when the save button is pressed.
const formats=async(page:any)=>{await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();return page.getByRole('combobox',{name:'Định dạng âm thanh'});};
const calls=(page:any,cmd:string)=>page.evaluate((c:string)=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);

for(const [value,label] of [['wav','WAV'],['mp3','MP3'],['m4a','M4A'],['flac','FLAC'],['opus','Opus'],['m4b','M4B (sách nói, có chương)'],['mp4','MP4 (video có chữ)']]){
 test(`${value} is offered, sent as payload.format and saved with a ${value} file name and filter`,async({page})=>{
  await page.addInitScript(mock);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
  const menu=await formats(page);await expect(menu).toHaveValue('mp3');
  await expect(menu.locator('option')).toHaveText(['MP3','WAV','M4A','FLAC','Opus','M4B (sách nói, có chương)','MP4 (video có chữ)']);
  await menu.selectOption(value);await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
  await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(1);
  expect((await calls(page,'enqueue_job'))[0].payload.format).toBe(value);
  // The export asks for the file when it starts (the render saves itself when it finishes); the queue's "Lưu tệp" asks again, with the same name and filter.
  await expect.poll(async()=>(await calls(page,'plugin:dialog|save')).length).toBe(1);
  let options=(await calls(page,'plugin:dialog|save'))[0].options;
  expect(options.defaultPath).toBe(`Xuất.${value}`);expect(options.filters[0].extensions).toEqual([value]);
  await page.locator('.topbar').getByRole('button',{name:/^Hàng đợi/}).click();
  await page.getByRole('button',{name:'Lưu tệp'}).click();
  await expect.poll(async()=>(await calls(page,'plugin:dialog|save')).length).toBe(2);
  options=(await calls(page,'plugin:dialog|save'))[1].options;
  expect(options.defaultPath).toBe(`Xuất.${value}`);expect(options.filters[0].extensions).toEqual([value]);
 });
}
const open=async(page:any,segments:any[])=>{await page.addInitScript(mock,segments);await page.goto('/');await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();};
test('M4B sends the project name and the chapters with their first segment, long titles cut to 512 bytes',async({page})=>{
 await open(page,[{},{chapter:' Chương 1: Mở đầu '},{},{chapter:'ạ'.repeat(200)}]);
 await (await formats(page)).selectOption('m4b');await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(1);
 const {payload}=(await calls(page,'enqueue_job'))[0];
 expect({title:payload.title,chapters:payload.chapters,segments:payload.segments.length,timeline:payload.timeline}).toEqual({title:'Xuất',chapters:[{index:0,title:'P0'},{index:1,title:'Chương 1: Mở đầu'},{index:3,title:'ạ'.repeat(170)}],segments:4,timeline:undefined});
});
test('M4B without chapters is a plain file with a title, and other formats send neither',async({page})=>{
 await open(page,[{}]);
 for(const f of ['m4b','m4a']){await (await formats(page)).selectOption(f);await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(async()=>(await calls(page,'enqueue_job')).at(-1)?.payload.format).toBe(f);}
 const [m4b,m4a]=(await calls(page,'enqueue_job')).map((c:any)=>c.payload);
 expect([m4b.title,m4b.chapters]).toEqual(['Xuất',[]]);expect('title' in m4a||'chapters' in m4a).toBe(false);
});
test('MP4 asks for the shape, keeps the choice and sends it with the titles; no other format has the control',async({page})=>{
 await open(page,[{},{chapter:'Mở đầu'}]);
 const menu=await formats(page),shape=page.getByRole('combobox',{name:'Khung hình'});await expect(shape).toHaveCount(0);
 await menu.selectOption('mp4');await expect(shape).toHaveValue('9:16');await expect(shape.locator('option')).toHaveText(['Dọc 9:16','Ngang 16:9','Vuông 1:1']);
 await menu.focus();await page.keyboard.press('Tab');await expect(shape).toBeFocused();await shape.selectOption('1:1');
 await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(1);
 const {payload}=(await calls(page,'enqueue_job'))[0];expect([payload.format,payload.video,payload.title,payload.chapters]).toEqual(['mp4','1:1','Xuất',[{index:1,title:'Mở đầu'}]]);
 expect((await calls(page,'plugin:dialog|save'))[0].options.filters[0].name).toBe('Video');
 await page.reload();await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(await formats(page)).toHaveValue('mp4');await expect(shape).toHaveValue('1:1');
 await page.getByRole('combobox',{name:'Định dạng âm thanh'}).selectOption('mp3');await expect(shape).toHaveCount(0);
});
test('MP4 follows the subtitle timeline and can be one file per chapter',async({page})=>{
 await open(page,[{chapter:'P1',cue_start_ms:0,cue_end_ms:4000},{chapter:'P2',cue_start_ms:5000,cue_end_ms:9000}]);
 const save=async(box:string,jobs:number)=>{await page.getByRole('checkbox',{name:box}).check();await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(jobs);};
 await (await formats(page)).selectOption('mp4');await save('Theo mốc phụ đề',1);
 await formats(page);await page.getByRole('checkbox',{name:'Theo mốc phụ đề'}).uncheck();await save('Mỗi chương một tệp',3);
 const [dub,one,two]=(await calls(page,'enqueue_job')).map((c:any)=>c.payload);
 expect([dub.video,dub.timeline,dub.segments[1].dub_at_ms,dub.chapters.length]).toEqual(['9:16',true,5000,2]);
 expect([one,two].map(p=>[p.video,p.name,p.title,p.chapters])).toEqual([['9:16','001-P1',undefined,[{index:0,title:'P1'}]],['9:16','002-P2',undefined,[{index:0,title:'P2'}]]]);
});
test('M4B holds at most 1,000 chapters: more is refused before the save dialog',async({page})=>{
 await open(page,Array.from({length:1001},(_,i)=>({chapter:'P'+i})));
 await (await formats(page)).selectOption('m4b');await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();
 await expect(page.getByText('M4B chứa tối đa 1.000 chương',{exact:false}).first()).toBeVisible();
 expect(await calls(page,'plugin:dialog|save')).toEqual([]);expect(await calls(page,'enqueue_job')).toEqual([]);
});
test('M4B excludes one file per chapter and the subtitle timeline, both ways',async({page})=>{
 await open(page,[{chapter:'P1',cue_start_ms:0,cue_end_ms:4000},{chapter:'P2',cue_start_ms:5000,cue_end_ms:9000}]);
 const menu=await formats(page),book=menu.locator('option[value="m4b"]');
 const dub=page.getByRole('checkbox',{name:'Theo mốc phụ đề'}),chap=page.getByRole('checkbox',{name:'Mỗi chương một tệp'});
 for(const box of [dub,chap]){await box.check();await expect(book).toBeDisabled();await box.uncheck();await expect(book).toBeEnabled();}
 await menu.selectOption('m4b');
 for(const box of [dub,chap]){await expect(box).toBeDisabled();await expect(box).not.toBeChecked();}
 await menu.selectOption('m4a');for(const box of [dub,chap])await expect(box).toBeEnabled();
});
