import {test,expect,type Page} from '@playwright/test';
// The author and the cover of an audiobook (M4B): both optional, asked only for that format, remembered with the project and filled in by a book that brings them.
// Tauri is mocked by a store of one project that outlives a reload. Assets are small SVG pictures of one colour, so the page shows which cover is in use.
type Options={project?:Record<string,unknown>;segments?:string[];file?:string;read?:unknown;bad?:string;hold?:boolean};
const mock=({project={},segments=['Câu một.'],file='C:/sách/Bến sông.epub',read,bad,hold}:Options)=>{
 const w=window as any,calls:any[]=[];w.isTauri=true;w.__calls=calls;
 const now=()=>new Date().toISOString(),copy=(v:any)=>JSON.parse(JSON.stringify(v)),picture=(c:string)=>`data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='30' height='45'><rect width='30' height='45' fill='${c}'/></svg>`;
 const seg=(text:string,i:number)=>({id:`s${i}`,text,normalized_text:text,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:text?[{id:`t${i}`,asset_id:`a${i}`,path:`${i}.wav`,duration_ms:3000,sample_rate:48000,created_at:now()}]:[],selected_take_id:text?`t${i}`:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,chapter:null});
 let saved=JSON.parse(sessionStorage.getItem('project')??'null')??{id:'p1',name:'Sách',updated_at:now(),revision:1,segments:segments.map(seg),transcript:[],dictionary:{},source_asset_id:null,...project};
 const keep=(p:any)=>{saved=p;sessionStorage.setItem('project',JSON.stringify(p));return copy(p);},jobs:any[]=[],other={...copy(saved),id:'p2',name:'Sách khác',cover_asset_id:'blue',author:null};w.pick=null;
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_projects':return [copy(saved),...(hold?[other]:[])];case 'load_project':return copy(hold&&args.id===other.id?other:saved);case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'create_project':return keep({...saved,name:args.name,segments:[],author:undefined,cover_asset_id:undefined});
   case 'save_project':if(args.project.id===other.id)return {...args.project,revision:args.project.revision+1};return keep({...args.project,revision:args.project.revision+1});
   case 'list_jobs':return [...jobs].reverse();
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return w.pick??[file];case 'plugin:dialog|save':return 'C:\\Sách\\x.m4b';
   case 'read_text_file':if(hold)await new Promise(r=>{w.release=r;});return read;
   case 'import_cover':if(hold)await new Promise(r=>{w.release=r;});if(args.path===bad)throw 'INVALID_COVER';return {id:args.path.replace(/^.*\/|\.\w+$/g,''),kind:'cover',path:'',name:'x'};
   case 'get_asset':return {id:args.id,path:picture(args.id),name:'x'};
   case 'enqueue_job':{const job={id:'j'+(jobs.length+1),kind:args.kind,project_id:args.projectId,payload:args.payload,status:'succeeded',progress:1,error:null,result:{asset_id:'r'},created_at:now(),updated_at:now()};jobs.push(job);return job;}
   default:return null;}}};
};
const start=async(page:Page,o:Options={})=>{await page.addInitScript(mock,o);await page.goto('/');};
const show=async(page:Page)=>{await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();};
const format=async(page:Page,value:string)=>{const menu=page.getByRole('combobox',{name:'Định dạng âm thanh'});if(!await menu.isVisible())await page.getByRole('button',{name:'Tùy chọn lưu',exact:true}).click();await menu.selectOption(value);};
const calls=(page:Page,cmd:string):Promise<any[]>=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const pick=(page:Page,path:string)=>page.evaluate(p=>{(window as any).pick=[p];},path);
const save=async(page:Page,n:number)=>{await page.getByRole('button',{name:'Lưu âm thanh',exact:true}).click();await expect.poll(async()=>(await calls(page,'enqueue_job')).length).toBe(n);return (await calls(page,'enqueue_job')).at(-1).payload;};
const author=(page:Page)=>page.getByRole('textbox',{name:'Tác giả',exact:true}),cover=(page:Page)=>page.getByRole('img',{name:'Ảnh bìa đang dùng'});
const choose=(page:Page)=>page.getByRole('button',{name:'Chọn ảnh bìa',exact:true}),change=(page:Page)=>page.getByRole('button',{name:'Đổi ảnh bìa',exact:true}),remove=(page:Page)=>page.getByRole('button',{name:'Bỏ ảnh bìa',exact:true});

test('only M4B asks for an author and a cover, and neither is needed',async({page})=>{
 await start(page);await show(page);
 for(const f of ['mp3','wav','m4a','flac','opus','mp4']){await format(page,f);await expect(author(page)).toHaveCount(0);await expect(choose(page)).toHaveCount(0);}
 await format(page,'m4b');await expect(author(page)).toHaveValue('');await expect(choose(page)).toBeVisible();await expect(remove(page)).toHaveCount(0);await expect(cover(page)).toHaveCount(0);
 const payload=await save(page,1);expect('author' in payload||'cover_asset_id' in payload).toBe(false);
});
test('the author and the cover are sent with an M4B, remembered with the project and left out of every other format',async({page})=>{
 await start(page);await show(page);await format(page,'m4b');
 await author(page).fill('  Nguyễn Ngọc Tư; "Út" = #1 ');
 await pick(page,'D:/ảnh/red.png');await choose(page).click();await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
 expect((await calls(page,'import_cover'))).toEqual([{path:'D:/ảnh/red.png'}]);
 expect((await calls(page,'plugin:dialog|open')).at(-1).options.filters[0].extensions).toEqual(['jpg','jpeg','png']);
 const m4b=await save(page,1);expect([m4b.author,m4b.cover_asset_id,m4b.title]).toEqual(['Nguyễn Ngọc Tư; "Út" = #1','red','Sách']);
 await format(page,'m4a');const m4a=await save(page,2);expect('author' in m4a||'cover_asset_id' in m4a).toBe(false);
 await page.reload();await show(page);await format(page,'m4b');await expect(author(page)).toHaveValue(/Nguyễn Ngọc Tư/);await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
});
test('the cover can be changed, removed from the keyboard and brought back by undo',async({page})=>{
 await start(page,{project:{cover_asset_id:'red'}});await show(page);await format(page,'m4b');await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
 await pick(page,'D:/blue.jpg');await change(page).click();await expect(cover(page)).toHaveAttribute('src',/fill='blue'/);
 await change(page).focus();await page.keyboard.press('Tab');await expect(remove(page)).toBeFocused();await page.keyboard.press('Enter');
 await expect(cover(page)).toHaveCount(0);await expect(choose(page)).toBeFocused();
 await page.keyboard.press('Control+z');await expect(cover(page)).toHaveAttribute('src',/fill='blue'/);
 await page.keyboard.press('Control+z');await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
});
test('a picture that cannot be read says so and keeps the cover there was',async({page})=>{
 await start(page,{project:{cover_asset_id:'red'},bad:'D:/text.jpg'});await show(page);await format(page,'m4b');
 await pick(page,'D:/text.jpg');await change(page).click();
 await expect(page.getByRole('alert')).toContainText('Không đọc được ảnh bìa này. Hãy chọn một ảnh JPEG hoặc PNG khác.');await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
});
test('a cover or a book that comes back after another project was opened stays out of it',async({page})=>{
 await start(page,{project:{name:'Bến sông'},hold:true,read:{text:'Chữ của sách.',author:'Đoàn Giỏi'}});
 const open=async(name:string)=>{await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').filter({hasText:name}).click();};
 const leave=async()=>{await expect.poll(()=>page.evaluate(()=>!!(window as any).release)).toBe(true);await open('Sách khác');await page.evaluate(()=>{const w=window as any,go=w.release;w.release=null;go();});};
 await open('Bến sông');await format(page,'m4b');await pick(page,'D:/red.jpg');await choose(page).click();await leave();
 await format(page,'m4b');await expect(cover(page)).toHaveAttribute('src',/fill='blue'/);await page.keyboard.press('Escape');
 await open('Bến sông');await pick(page,'D:/a.epub');await page.getByRole('button',{name:'Mở tệp chữ'}).click();await leave();
 await expect(page.getByRole('alert')).toContainText('Bạn vừa mở dự án khác nên Vang chưa thêm tệp này.');await expect(page.getByText('Chữ của sách.')).toHaveCount(0);
});
const book={text:'# Chương 1\nMột.\n# Chương 2\nHai.',author:'Đoàn Giỏi',cover_asset_id:'green'};
test('opening a book fills in its author and cover',async({page})=>{
 await start(page,{segments:[],read:book});await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await format(page,'m4b');await expect(author(page)).toHaveValue('Đoàn Giỏi');await expect(cover(page)).toHaveAttribute('src',/fill='green'/);
 await expect.poll(()=>page.evaluate(()=>{const p=JSON.parse(sessionStorage.getItem('project')??'{}');return [p.author,p.cover_asset_id];})).toEqual(['Đoàn Giỏi','green']);
});
test('a project made from a book is called what the book calls itself',async({page})=>{
 await start(page,{segments:[],read:{...book,title:'Đất rừng: phương Nam'}});await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect.poll(()=>page.evaluate(()=>JSON.parse(sessionStorage.getItem('project')??'{}').name)).toBe('Đất rừng: phương Nam');
});
test('a book added to a project with words leaves its author and cover alone',async({page})=>{
 await start(page,{project:{author:'Tô Hoài',cover_asset_id:'red'},read:book});await show(page);await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(page.getByText('Đã mở sách, 2 chương.',{exact:false}).first()).toBeVisible();
 await format(page,'m4b');await expect(author(page)).toHaveValue('Tô Hoài');await expect(cover(page)).toHaveAttribute('src',/fill='red'/);
});
for(const [name,size,scheme] of [['light',[1440,1000],'light'],['dark',[1440,1000],'dark'],['narrow',[420,900],'light']] as const)test(`the controls fit the save options: ${name}`,async({page},info)=>{
 await page.setViewportSize({width:size[0],height:size[1]});await page.emulateMedia({colorScheme:scheme});
 await start(page,{project:{author:'Nguyễn Ngọc Tư',cover_asset_id:'teal'}});await show(page);await format(page,'m4b');await expect(cover(page)).toBeVisible();
 for(const box of [author(page),change(page),remove(page)]){const b=(await box.boundingBox())!;expect(b.x).toBeGreaterThanOrEqual(0);expect(b.x+b.width).toBeLessThanOrEqual(size[0]);}
 expect(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);
 await page.screenshot({path:info.outputPath(`book-${name}.png`)});
});
